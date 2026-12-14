//! Converts a [`Board`] into the input of DRC.
//!
//! # Why it is gathered in one place
//!
//! This conversion is the very definition of "what counts as copper". When it is
//! written in more than one place, mismatches such as **only one of them forgetting the
//! vias** occur, and the same board appears to have violations in one place and none in another.
//!
//! What a second copy of the conversion gets wrong:
//!
//! - Without the vias, tracks connected across layers are "unconnected"
//! - Without the zones, pads connected through a zone are "unconnected"
//! - With pads entered as bounding boxes, round pads give false violations at their corners
//!
//! Going through here, every caller sees the same copper.

use copperweft_geom::{CapStyle, Polygon, stroke_open};
use copperweft_model::{
    Board, ConnectivityOwnership, CopperLayer, NetRole, Netlist, circle_contour,
};
use copperweft_rules::ItemKind;
use copperweft_units::Nm;

use crate::item::{DrcItem, ItemRef};

/// The detailed settings of the conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardItems {
    /// The tolerance for turning arcs into polylines.
    pub arc_tolerance: Nm,
    /// With a net's name here, only that net's copper is gathered (no keepouts, and no
    /// copper of other nets or of none).
    ///
    /// **For asking about one net many times over** (does it stay in one piece without
    /// this track?). Turning every track of the board into its outline only to throw
    /// away all but one net's costs far more than the question itself. The names of the
    /// items are the same as in the whole list.
    pub only_net: Option<String>,
    /// With [`Self::only_net`]: the copper of other nets (and the keepouts) that reaches
    /// into this box is gathered as well. Zones of other nets are not.
    ///
    /// **For asking what moving one track changes.** A track can only come too close to
    /// what is beside it, and can only break the connection of its own net; the rest of
    /// the board is the same before and after.
    pub or_within: Option<copperweft_geom::Aabb>,
}

impl Default for BoardItems {
    fn default() -> Self {
        Self {
            arc_tolerance: Nm::new(2_000),
            only_net: None,
            or_within: None,
        }
    }
}

impl BoardItems {
    /// Gathers the copper of one net only ([`Self::only_net`]).
    pub fn of_net(mut self, net: impl Into<String>) -> Self {
        self.only_net = Some(net.into());
        self
    }

    /// With [`Self::of_net`]: gathers what reaches into `area` as well ([`Self::or_within`]).
    pub fn and_within(mut self, area: copperweft_geom::Aabb) -> Self {
        self.or_within = Some(area);
        self
    }
}

/// Builds the table that tells which net a pad belongs to.
///
/// [`Netlist`] holds "net → pins", so this makes the reverse lookup possible.
/// The role is carried along too. **If it is dropped here, the condition expressions can no longer read the role.**
/// So is the connectivity ownership that applies to the pin: a pin a person has
/// connected by hand is not one the unconnected check asks for.
fn net_of_pin(
    netlist: &Netlist,
) -> std::collections::BTreeMap<(String, String), (String, NetRole, ConnectivityOwnership)> {
    let mut map = std::collections::BTreeMap::new();
    for (_, net) in netlist.iter() {
        for pin in &net.pins {
            map.insert(
                (pin.pin.reference.clone(), pin.pin.pad.clone()),
                (net.name.clone(), net.role, net.connectivity_of(pin)),
            );
        }
    }
    map
}

/// Makes all the copper into DRC items.
pub fn items(board: &Board, netlist: &Netlist, options: &BoardItems) -> Vec<DrcItem> {
    let by_pin = net_of_pin(netlist);
    // Tracks, vias and zones have no pin, so they take the ownership of their net.
    let net_of =
        |id: Option<copperweft_model::NetId>| -> Option<(String, NetRole, ConnectivityOwnership)> {
            id.and_then(|id| netlist.get(id))
                .map(|net| (net.name.clone(), net.role, net.connectivity))
        };
    // Stick "which net", "what that net is" and "who connects it" onto the copper.
    // The class is not stuck on -- it is left to the rule set to decide from the
    // per-net assignment or the role.
    let tag =
        |item: DrcItem, net: &str, role: NetRole, connectivity: ConnectivityOwnership| -> DrcItem {
            item.on_net(net)
                .with_role(role)
                .with_connectivity(connectivity)
        };
    let mut items: Vec<DrcItem> = Vec::new();
    // Whether copper of this net is wanted ([`BoardItems::only_net`])
    let only = options.only_net.as_deref();
    let wanted = |id: Option<copperweft_model::NetId>| -> bool {
        only.is_none_or(|only| {
            id.and_then(|id| netlist.get(id))
                .is_some_and(|net| net.name == only)
        })
    };
    let reaches = |bounds: copperweft_geom::Aabb| -> bool {
        options
            .or_within
            .is_some_and(|area| area.intersects(bounds))
    };

    for (_, component) in board.components.iter() {
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        for pad in &footprint.pads {
            if let Some(only) = only
                && by_pin
                    .get(&(component.reference.clone(), pad.name.clone()))
                    .is_none_or(|(net, _, _)| net != only)
                && !reaches(pad.bounds_in_board(placement))
            {
                continue;
            }
            // **The actual shape of the copper.** A bounding box gives false violations at the corners of round pads.
            let outline = pad.outline_in_board(placement, options.arc_tolerance);
            let mut item = DrcItem::new(
                ItemRef::Pad {
                    component: component.reference.clone(),
                    pad: pad.name.clone(),
                },
                ItemKind::Pad,
                // **SMD is on one side, through-hole is on every layer.** With only the
                // component's side, the connection through the hole to an inner plane or to
                // a zone on the back is not seen, and GND splits into islands.
                pad_layers(pad, component.side, &board.stackup),
            )
            .with_shape(vec![Polygon::new(outline)])
            .with_component(component.reference.clone());
            // **The hole goes with the pad.** Without it the checks of drill size and
            // of the distance between holes have nothing to measure.
            if let Some(drill) = pad.kind.drill() {
                item = item.with_hole(crate::Hole {
                    at: placement.apply(pad.at),
                    diameter: drill,
                    plated: matches!(pad.kind, copperweft_model::PadKind::ThroughHole { .. }),
                });
            }
            if let Some((net, role, connectivity)) =
                by_pin.get(&(component.reference.clone(), pad.name.clone()))
            {
                item = tag(item, net, *role, *connectivity);
            }
            items.push(item);
        }
    }

    // Keepouts. **The item carries what it forbids, and copper that overlaps it is a violation.**
    // If DRC did not look at the forbidden areas the board holds, copper under the antenna would pass.
    for (number, (_, keepout)) in board.keepouts.iter().enumerate() {
        if only.is_some() && options.or_within.is_none() {
            break;
        }
        let layers: Vec<CopperLayer> = board
            .stackup
            .copper_layers()
            .filter(|layer| keepout.scope.applies_to(*layer))
            .collect();
        let rules = keepout.rules;
        let mut forbids = Vec::new();
        if rules.forbids_tracks() {
            forbids.push(ItemKind::Track);
        }
        if rules.forbids_vias() {
            forbids.push(ItemKind::Via);
        }
        if rules.forbids_zones() {
            forbids.push(ItemKind::Zone);
        }
        if rules.no_copper || rules.forbids_components() {
            forbids.push(ItemKind::Pad);
        }
        let name = keepout
            .name
            .clone()
            .unwrap_or_else(|| format!("keepout#{}", number + 1));
        let mut item = DrcItem::new(ItemRef::Keepout(name), ItemKind::Keepout, layers)
            .with_shape(vec![Polygon::new(keepout.outline.clone())]);
        item.forbids = forbids;
        item.except_classes.clone_from(&keepout.except_net_classes);
        items.push(item);
    }

    // **Tracks and vias are called by their board ID.** Called by a serial number, the
    // `track#12` a violation names cannot be matched to a track of the board, and the
    // tool that removes by name (`board remove`) removes a different track
    for (id, track) in board.tracks.iter() {
        if !wanted(track.net)
            && !reaches(
                track
                    .points
                    .iter()
                    .fold(copperweft_geom::Aabb::EMPTY, |bounds, at| {
                        bounds.union(copperweft_geom::Aabb::from_corners(*at, *at))
                    })
                    .inflated(track.width / 2),
            )
        {
            continue;
        }
        let mut item = DrcItem::new(ItemRef::Track(id.raw()), ItemKind::Track, vec![track.layer])
            .with_shape(stroke_open(&track.points, track.width, CapStyle::Round))
            .with_path(track.points.clone())
            .with_width(track.width);
        if let Some((net, role, connectivity)) = net_of(track.net) {
            item = tag(item, &net, role, connectivity);
        }
        items.push(item);
    }

    for (id, via) in board.vias.iter() {
        if !wanted(via.net)
            && !reaches(
                copperweft_geom::Aabb::from_corners(via.at, via.at).inflated(via.diameter / 2),
            )
        {
            continue;
        }
        let span: Vec<CopperLayer> = board
            .stackup
            .copper_layers()
            .filter(|layer| *layer >= via.from.min(via.to) && *layer <= via.from.max(via.to))
            .collect();
        let mut item = DrcItem::new(ItemRef::Via(id.raw()), ItemKind::Via, span)
            .with_shape(vec![Polygon::new(circle_contour(
                via.at,
                via.diameter / 2,
                options.arc_tolerance,
            ))])
            // **The land and the hole go with the via**: the checks of via diameter,
            // annular ring, drill size and distance between holes measure these.
            .with_width(via.diameter)
            .with_hole(crate::Hole {
                at: via.at,
                diameter: via.drill,
                plated: true,
            });
        if let Some((net, role, connectivity)) = net_of(via.net) {
            item = tag(item, &net, role, connectivity);
        }
        items.push(item);
    }

    // A zone gives one item per island of fill (one zone becomes several islands).
    // **Every island is called by the zone's board ID**, as tracks and vias are: it
    // is the name `board zones` lists and `board zone remove` takes
    for (id, zone) in board.zones.iter() {
        // **If there is a fill, use it.** Entered as the outline, the places that were
        // cut out as antipads are treated as copper and give false shorts.
        let shapes: Vec<Polygon> = match &zone.filled {
            Some(polygons) => polygons.clone(),
            None => vec![Polygon::new(zone.outline.clone())],
        };
        for shape in shapes {
            if !wanted(zone.net) {
                continue;
            }
            let mut item =
                DrcItem::new(ItemRef::Zone(id.raw()), ItemKind::Zone, zone.layers.clone())
                    .with_shape(vec![shape]);
            if let Some((net, role, connectivity)) = net_of(zone.net) {
                item = tag(item, &net, role, connectivity);
            }
            items.push(item);
        }
    }

    items
}

/// The layers a pad's copper is on. SMD is the one layer of its side (allowing for a
/// flipped component), through-hole is every layer.
/// A non-plated hole has no copper, but is put on the component's side for the hole checks.
fn pad_layers(
    pad: &copperweft_model::Pad,
    side: copperweft_model::Side,
    stackup: &copperweft_model::Stackup,
) -> Vec<CopperLayer> {
    match pad.kind {
        copperweft_model::PadKind::ThroughHole { .. } | copperweft_model::PadKind::Smd => {
            pad.copper_layers(stackup, side)
        }
        copperweft_model::PadKind::NonPlated { .. } => vec![stackup.copper_for_side(side)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::{Aabb, Contour, Point};
    use copperweft_model::{
        Component, Footprint, Net, NetPin, Pad, PadShape, PinRef, Track, Via, Zone,
    };
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    const L1: CopperLayer = CopperLayer(0);
    const L4: CopperLayer = CopperLayer(3);

    fn a_board() -> (Board, Netlist) {
        let mut board = Board::new();
        let mut netlist = Netlist::new();
        let net = netlist.add(Net::new("N1").with_pins([NetPin::new(PinRef::new("R1", "1"))]));

        let mut footprint = Footprint::new("R");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mm("0.8").unwrap(),
                height: mm("0.9").unwrap(),
            },
            p("0", "0"),
        ));
        let fp = board.footprints.insert(footprint);
        board
            .components
            .insert(Component::new("R1", fp, p("0", "0")));

        let mut track = Track::segment(p("0", "0"), p("5", "0"), mm("0.2").unwrap(), L1);
        track.net = Some(net);
        board.tracks.insert(track);

        let mut via = Via::new(p("5", "0"), mm("0.6").unwrap(), mm("0.3").unwrap(), L1, L4);
        via.net = Some(net);
        board.vias.insert(via);

        (board, netlist)
    }

    /// **A through-hole is on every layer.** Put only on the component's side, the
    /// zones on the front and the back that the GND pin of a header connects would
    /// look like separate islands.
    #[test]
    fn a_through_hole_pad_joins_copper_on_every_layer() {
        let mut board = Board::new();
        let mut header = Footprint::new("H");
        header.pads.push(Pad::through_hole(
            "1",
            PadShape::Circle {
                diameter: mm("1.4").unwrap(),
            },
            p("0", "0"),
            mm("0.8").unwrap(),
        ));
        let mut chip = Footprint::new("C");
        chip.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mm("0.6").unwrap(),
                height: mm("0.6").unwrap(),
            },
            p("0", "0"),
        ));
        let header = board.footprints.insert(header);
        let chip = board.footprints.insert(chip);
        board
            .components
            .insert(Component::new("J1", header, p("0", "0")));
        board
            .components
            .insert(Component::new("C1", chip, p("6", "0")));
        let mut netlist = Netlist::new();
        let gnd = netlist.add(Net::new("GND").with_pins([
            NetPin::new(PinRef::new("J1", "1")),
            NetPin::new(PinRef::new("C1", "1")),
        ]));
        // Connect J1 and the via under C1 with a track on the back (L4) only. C1 and the via are connected on the front
        let mut back = Track::segment(p("0", "0"), p("6", "1"), mm("0.3").unwrap(), CopperLayer(3));
        back.net = Some(gnd);
        board.tracks.insert(back);
        let mut via = Via::new(
            p("6", "1"),
            mm("0.6").unwrap(),
            mm("0.3").unwrap(),
            CopperLayer(0),
            CopperLayer(3),
        );
        via.net = Some(gnd);
        board.vias.insert(via);
        let mut front =
            Track::segment(p("6", "0"), p("6", "1"), mm("0.3").unwrap(), CopperLayer(0));
        front.net = Some(gnd);
        board.tracks.insert(front);

        let items = items(&board, &netlist, &BoardItems::default());
        let pad = items
            .iter()
            .find(|item| matches!(&item.reference, ItemRef::Pad { component, .. } if component == "J1"))
            .expect("J1");
        assert_eq!(
            pad.layers.len(),
            4,
            "the through-hole is not on every layer: {:?}",
            pad.layers
        );
        assert!(
            crate::ratsnest(&items).is_empty(),
            "unrouted although connected by the track on the back"
        );
    }

    #[test]
    fn every_piece_of_copper_becomes_an_item() {
        let (board, netlist) = a_board();
        let items = items(&board, &netlist, &BoardItems::default());
        assert_eq!(items.len(), 3, "three: the pad, the track and the via");
    }

    /// ★ The role of a net reaches all the copper of that net.
    ///
    /// **If it is dropped here, the condition expressions cannot read `A.NetRole`.**
    /// Every role rule silently stops working, and DRC quietly passes.
    #[test]
    fn the_role_of_a_net_reaches_every_piece_of_its_copper() {
        use copperweft_model::NetRole;

        let (board, mut netlist) = a_board();
        netlist.find_by_name_mut("N1").expect("N1").role = NetRole::Rf;

        let items = items(&board, &netlist, &BoardItems::default());
        assert_eq!(items.len(), 3, "the pad, the track and the via");
        for item in &items {
            assert_eq!(
                item.net_role,
                Some(NetRole::Rf),
                "{:?} has no role",
                item.reference
            );
            assert_eq!(item.net.as_deref(), Some("N1"));
        }
    }

    /// No class is stuck on. **Sticking one on would push aside the rule set's resolution.**
    #[test]
    fn the_class_is_left_to_the_rule_set() {
        let (board, netlist) = a_board();
        let plain = items(&board, &netlist, &BoardItems::default());
        assert!(plain.iter().all(|item| item.net_class.is_none()));
    }

    /// **A pin a person has connected by hand is not reported as unconnected.**
    /// The same pin left to the machine is.
    #[test]
    fn a_pin_marked_manual_is_not_reported_as_unconnected() {
        let board_with = |feed: NetPin| {
            let mut board = Board::new();
            let mut footprint = Footprint::new("P");
            footprint.pads.push(Pad::smd(
                "1",
                PadShape::Rect {
                    width: mm("0.8").unwrap(),
                    height: mm("0.8").unwrap(),
                },
                p("0", "0"),
            ));
            let fp = board.footprints.insert(footprint);
            for (reference, x) in [("R1", "0"), ("R2", "5"), ("J1", "10")] {
                board
                    .components
                    .insert(Component::new(reference, fp, p(x, "0")));
            }
            let mut netlist = Netlist::new();
            let gnd = netlist.add(Net::new("GND").with_pins([
                NetPin::new(PinRef::new("R1", "1")),
                NetPin::new(PinRef::new("R2", "1")),
                feed,
            ]));
            // R1 and R2 are joined; nothing reaches J1.
            let mut track = Track::segment(p("0", "0"), p("5", "0"), mm("0.2").unwrap(), L1);
            track.net = Some(gnd);
            board.tracks.insert(track);
            (board, netlist)
        };
        let unconnected = |board: &Board, netlist: &Netlist| -> Vec<String> {
            crate::unconnected(&items(board, netlist, &BoardItems::default()))
                .into_iter()
                .map(|violation| violation.message)
                .collect()
        };

        let (board, netlist) = board_with(NetPin::new(PinRef::new("J1", "1")));
        assert_eq!(
            unconnected(&board, &netlist).len(),
            1,
            "a pin left to the machine and not reached is unconnected"
        );

        let (board, netlist) = board_with(NetPin::new(PinRef::new("J1", "1")).manually_connected());
        let pad = items(&board, &netlist, &BoardItems::default())
            .into_iter()
            .find(|item| matches!(&item.reference, ItemRef::Pad { component, .. } if component == "J1"))
            .expect("J1");
        assert_eq!(pad.connectivity, ConnectivityOwnership::Manual);
        assert_eq!(unconnected(&board, &netlist), Vec::<String>::new());
    }

    /// **The net of a pad can be looked up.** If this is empty, the connectivity check does not hold.
    #[test]
    fn a_pad_carries_the_net_its_pin_belongs_to() {
        let (board, netlist) = a_board();
        let items = items(&board, &netlist, &BoardItems::default());
        let pad = items
            .iter()
            .find(|item| matches!(item.reference, ItemRef::Pad { .. }))
            .expect("pad");
        assert_eq!(pad.net.as_deref(), Some("N1"));
    }

    /// **A via is on every layer it passes through.** On one layer only, the connection across layers breaks.
    #[test]
    fn a_via_spans_every_layer_it_crosses() {
        let (board, netlist) = a_board();
        let items = items(&board, &netlist, &BoardItems::default());
        let via = items
            .iter()
            .find(|item| matches!(item.reference, ItemRef::Via(_)))
            .expect("via");
        assert_eq!(via.layers.len(), 4, "{:?}", via.layers);
    }

    /// **A via carries its land and its hole.** Without them the checks of annular
    /// ring, drill size and distance between holes pass every board.
    #[test]
    fn a_via_carries_its_land_and_its_hole() {
        let (board, netlist) = a_board();
        let on_board = board.vias.values().next().expect("a via on the board");
        let items = items(&board, &netlist, &BoardItems::default());
        let via = items
            .iter()
            .find(|item| matches!(item.reference, ItemRef::Via(_)))
            .expect("via");
        assert_eq!(via.width, Some(on_board.diameter));
        let hole = via.hole.expect("the via has no hole");
        assert_eq!((hole.at, hole.diameter), (on_board.at, on_board.drill));
    }

    /// **Use the fill.** Entered as the outline, the antipads become copper and give false shorts.
    #[test]
    fn a_filled_zone_contributes_its_fill_not_its_outline() {
        let (mut board, netlist) = a_board();
        let mut zone = Zone::new(
            Contour::from_aabb(Aabb::from_corners(p("-10", "-10"), p("10", "10"))),
            vec![L1],
            mm("0.2").unwrap(),
            mm("0.2").unwrap(),
        );
        // Suppose the fill came out split into two islands
        zone.filled = Some(vec![
            Polygon::new(Contour::from_aabb(Aabb::from_corners(
                p("-10", "-10"),
                p("-1", "10"),
            ))),
            Polygon::new(Contour::from_aabb(Aabb::from_corners(
                p("1", "-10"),
                p("10", "10"),
            ))),
        ]);
        board.zones.insert(zone);
        let items = items(&board, &netlist, &BoardItems::default());
        let zones: Vec<_> = items
            .iter()
            .filter(|item| matches!(item.reference, ItemRef::Zone(_)))
            .collect();
        assert_eq!(zones.len(), 2, "not one item per island");
    }

    /// ★ A zone in a violation is called by its board ID — the name the zone
    /// commands list and remove it by — and so is every island of its fill.
    #[test]
    fn a_zone_is_called_by_its_board_id() {
        let (mut board, netlist) = a_board();
        let square =
            |from: &str, to: &str| Contour::from_aabb(Aabb::from_corners(p(from, from), p(to, to)));
        let zone = |outline| Zone::new(outline, vec![L1], mm("0.2").unwrap(), mm("0.2").unwrap());
        // Three zones, the first of them removed: the IDs no longer count from 1
        let gone = board.zones.insert(zone(square("-10", "10")));
        let mut split = zone(square("-10", "10"));
        split.filled = Some(vec![
            Polygon::new(square("-10", "-1")),
            Polygon::new(square("1", "10")),
        ]);
        let split = board.zones.insert(split);
        let whole = board.zones.insert(zone(square("-10", "10")));
        board.zones.remove(gone);

        let names: Vec<String> = items(&board, &netlist, &BoardItems::default())
            .iter()
            .filter(|item| matches!(item.reference, ItemRef::Zone(_)))
            .map(|item| item.reference.to_string())
            .collect();
        assert_eq!(
            names,
            [
                format!("zone#{split}"),
                format!("zone#{split}"),
                format!("zone#{whole}")
            ]
        );
    }

    #[test]
    fn an_unfilled_zone_falls_back_to_its_outline() {
        let (mut board, netlist) = a_board();
        board.zones.insert(Zone::new(
            Contour::from_aabb(Aabb::from_corners(p("-10", "-10"), p("10", "10"))),
            vec![L1],
            mm("0.2").unwrap(),
            mm("0.2").unwrap(),
        ));
        let items = items(&board, &netlist, &BoardItems::default());
        assert_eq!(
            items
                .iter()
                .filter(|item| matches!(item.reference, ItemRef::Zone(_)))
                .count(),
            1
        );
    }

    /// The pad of a component on the bottom side is on the bottom layer.
    #[test]
    fn a_pad_on_the_bottom_lands_on_the_bottom_layer() {
        let (mut board, netlist) = a_board();
        for (_, component) in board.components.iter_mut() {
            component.side = copperweft_model::Side::Bottom;
        }
        let items = items(&board, &netlist, &BoardItems::default());
        let pad = items
            .iter()
            .find(|item| matches!(item.reference, ItemRef::Pad { .. }))
            .expect("pad");
        assert_eq!(pad.layers, vec![L4]);
    }

    /// Copper without a net is also an item. **If it is thrown away, that copper alone is not checked.**
    #[test]
    fn copper_without_a_net_is_still_checked() {
        let mut board = Board::new();
        board.tracks.insert(Track::segment(
            p("0", "0"),
            p("5", "0"),
            mm("0.2").unwrap(),
            L1,
        ));
        let items = items(&board, &Netlist::new(), &BoardItems::default());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].net, None);
    }

    #[test]
    fn an_empty_board_produces_no_items() {
        assert!(items(&Board::new(), &Netlist::new(), &BoardItems::default()).is_empty());
    }
}
