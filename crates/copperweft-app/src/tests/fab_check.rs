//! What the fabrication files connect, read back from the files themselves.
//!
//! The router and DRC read the same model, so one agreeing with the other does not
//! show that a board is right. [`fab_connectivity`] writes the fabrication files,
//! reads the copper Gerbers and the drill files back as plain geometry, works out
//! which copper touches which, and compares the result with the netlist: every pin
//! of a net on one piece of copper (no opens), and no piece of copper holding pins
//! of two nets (no shorts). That is the board a fabricator would make.
//!
//! It is used by the routing tests of both examples, and can be pointed at any
//! project by hand ([`a_project_reads_back_as_its_netlist`]).

use super::*;
use copperweft_geom::Point;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

// ── What the fabrication files connect ──────────────────

/// The fabrication files read back and compared with the netlist.
#[derive(Debug, Default)]
pub(crate) struct FabConnectivity {
    /// Nets whose pins sit on more than one piece of copper: "NET: U2.3 | J1.4".
    pub opens: Vec<String>,
    /// Pieces of copper that hold pins of more than one net: "NET_A + NET_B".
    pub shorts: Vec<String>,
    /// Where each short is made, as far as it can be told: a piece of copper on one
    /// layer that holds pins of two nets, or a plated hole that joins two.
    pub short_places: Vec<String>,
    /// Pads the netlist names that have no copper in the files: "U2.3 on L1".
    pub missing: Vec<String>,
    /// How many (pad, layer) places were looked at.
    pub looked_at: usize,
}

impl FabConnectivity {
    pub(crate) fn is_clean(&self) -> bool {
        self.opens.is_empty() && self.shorts.is_empty() && self.missing.is_empty()
    }
}

/// Writes the fabrication files of `board`, reads the copper and the holes back
/// **as geometry alone**, and says where the copper disagrees with the netlist.
///
/// `ties` are pairs of nets that are joined by copper on purpose (the antenna's
/// shorting stub joins its feed net to GND); each pair counts as one net.
///
/// The nets come from `board.netlist`; nothing else of the model is consulted
/// after the files are written. Zone fills are taken as they are stored, so
/// refill the zones first if the copper changed.
pub(crate) fn fab_connectivity(board: &Board, ties: &[(String, String)]) -> FabConnectivity {
    use copperweft_fab::export::{ExportOptions, copper_files, package};

    let files = package(board, &ExportOptions::default()).expect("the fabrication files");
    let sheets: Vec<(CopperLayer, copperweft_fab::gerber::GerberLayer)> =
        copper_files(&board.stackup)
            .iter()
            .map(|(layer, name)| {
                let sheet = copperweft_fab::gerber::read_layer(&files[name])
                    .unwrap_or_else(|why| panic!("{name}: {why}"));
                (*layer, sheet)
            })
            .collect();
    // Every drill file: the through one, and one per span of blind or buried vias
    let drills: Vec<copperweft_fab::excellon::DrillFile> = files
        .iter()
        .filter(|(name, _)| name.starts_with("drill_") && name.ends_with(".xln"))
        .map(|(name, text)| {
            copperweft_fab::excellon::read_drill(text).unwrap_or_else(|why| panic!("{name}: {why}"))
        })
        .collect();
    let seen = Copper::read(&sheets, &drills);

    // Tied nets answer to one name
    let mut alias: BTreeMap<&str, &str> = BTreeMap::new();
    for (a, b) in ties {
        let (keep, drop) = if a <= b { (a, b) } else { (b, a) };
        alias.insert(drop.as_str(), keep.as_str());
    }
    let named = |name: &str| -> String { (*alias.get(name).unwrap_or(&name)).to_owned() };

    // Pin → net name. A pin in no net is its own "net": it must not touch anything.
    let mut net_of: BTreeMap<(String, String), String> = BTreeMap::new();
    for (_, net) in board.netlist.iter() {
        for pin in &net.pins {
            net_of.insert(
                (pin.pin.reference.clone(), pin.pin.pad.clone()),
                named(&net.name),
            );
        }
    }

    let mut out = FabConnectivity::default();
    // Net → the pieces of copper its pins are on (piece → one pin found there)
    let mut pieces_of: BTreeMap<String, BTreeMap<usize, String>> = BTreeMap::new();
    // Piece of copper → the nets found on it
    let mut nets_on: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    // The same before the holes join the layers: (piece on one layer) → net → a pin
    let mut on_one_layer: BTreeMap<usize, BTreeMap<String, String>> = BTreeMap::new();
    for (_, component) in board.components.iter() {
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        for pad in &footprint.pads {
            if matches!(pad.kind, copperweft_model::PadKind::NonPlated { .. }) {
                continue;
            }
            let pin = format!("{}.{}", component.reference, pad.name);
            let net = net_of
                .get(&(component.reference.clone(), pad.name.clone()))
                .cloned()
                .unwrap_or_else(|| format!("(no net) {pin}"));
            // **Where the pad is in the files**, which are written in the board's output
            // frame (measured from the board's origin), not in board coordinates.
            let at: Point =
                copperweft_fab::frame::OutputFrame::of(board).point(placement.apply(pad.at));
            for layer in pad.copper_layers(&board.stackup, component.side) {
                out.looked_at += 1;
                if let Some(piece) = seen.index_at(at, layer) {
                    on_one_layer
                        .entry(piece)
                        .or_default()
                        .entry(net.clone())
                        .or_insert_with(|| pin.clone());
                }
                match seen.piece_at(at, layer) {
                    Some(piece) => {
                        pieces_of
                            .entry(net.clone())
                            .or_default()
                            .entry(piece)
                            .or_insert_with(|| pin.clone());
                        nets_on.entry(piece).or_default().insert(net.clone());
                    }
                    None => out
                        .missing
                        .push(format!("{pin} on L{}", u16::from(layer.0) + 1)),
                }
            }
        }
    }
    for (net, pieces) in &pieces_of {
        if pieces.len() > 1 && !net.starts_with("(no net)") {
            let pins: Vec<&str> = pieces.values().map(String::as_str).collect();
            out.opens.push(format!("{net}: {}", pins.join(" | ")));
        }
    }
    for nets in nets_on.values() {
        if nets.len() > 1 {
            let names: Vec<&str> = nets.iter().map(String::as_str).collect();
            out.shorts.push(names.join(" + "));
        }
    }
    out.shorts.sort();
    out.shorts.dedup();
    if !out.shorts.is_empty() {
        let pins = |nets: &BTreeMap<String, String>| -> String {
            nets.iter()
                .map(|(net, pin)| format!("{net} ({pin})"))
                .collect::<Vec<_>>()
                .join(" + ")
        };
        for (piece, nets) in &on_one_layer {
            if nets.len() > 1 {
                let (layer, bounds, _) = &seen.pieces[*piece];
                out.short_places.push(format!(
                    "one piece of copper on L{} within {:?}..{:?} holds {}",
                    u16::from(layer.0) + 1,
                    bounds.min(),
                    bounds.max(),
                    pins(nets)
                ));
            }
        }
        for (hole, span) in &seen.holes {
            let mut nets: BTreeMap<String, String> = BTreeMap::new();
            for (layer, _) in &sheets {
                if !in_span(*span, *layer) {
                    continue;
                }
                if let Some(found) = seen
                    .index_at(*hole, *layer)
                    .and_then(|piece| on_one_layer.get(&piece))
                {
                    nets.extend(found.iter().map(|(net, pin)| (net.clone(), pin.clone())));
                }
            }
            if nets.len() > 1 {
                out.short_places
                    .push(format!("the hole at {hole:?} joins {}", pins(&nets)));
            }
        }
    }
    out
}

/// The copper of a set of Gerber files, as pieces: **what touches what, from the
/// drawn shapes alone**.
///
/// On each layer every dark shape (a region, a stroke with its round ends, a flash)
/// is merged with what it overlaps, and clear shapes are cut out in the order they
/// are drawn; each polygon left is one piece of copper. A plated hole joins the
/// pieces that surround its centre on every layer its drill file spans.
struct Copper {
    pieces: Vec<(CopperLayer, copperweft_geom::Aabb, copperweft_geom::Polygon)>,
    /// Piece → the piece that stands for everything joined to it.
    joined: Vec<usize>,
    /// The centres of the plated holes, and the layers each is drilled between
    /// (numbered from 1, as the drill file says them; `None` is every layer).
    holes: Vec<(Point, Option<(u8, u8)>)>,
}

/// Whether a hole drilled over `span` passes this layer.
fn in_span(span: Option<(u8, u8)>, layer: CopperLayer) -> bool {
    span.is_none_or(|(from, to)| (from..=to).contains(&(layer.0 + 1)))
}

impl Copper {
    fn read(
        sheets: &[(CopperLayer, copperweft_fab::gerber::GerberLayer)],
        drills: &[copperweft_fab::excellon::DrillFile],
    ) -> Self {
        use copperweft_fab::gerber::{Polarity, Primitive};
        use copperweft_geom::{CapStyle, Polygon, difference, stroke_open, union_all};

        let tolerance = Nm::new(1_000);
        let mut pieces = Vec::new();
        for (layer, sheet) in sheets {
            let mut copper: Vec<Polygon> = Vec::new();
            let mut waiting: Vec<Polygon> = Vec::new();
            for primitive in &sheet.primitives {
                let shapes: Vec<Polygon> = match primitive {
                    // The holes are cut out here, whichever way their outlines wind
                    Primitive::Region { polygon, .. } => {
                        let holes: Vec<Polygon> =
                            polygon.holes().iter().cloned().map(Polygon::new).collect();
                        difference(&[Polygon::new(polygon.outer().clone())], &holes)
                    }
                    Primitive::Flash { aperture, at, .. } => {
                        vec![aperture.shape_at(*at, tolerance)]
                    }
                    Primitive::Draw {
                        aperture, points, ..
                    } => stroke_open(points, aperture.diameter, CapStyle::Round),
                };
                match primitive.polarity() {
                    Polarity::Dark => waiting.extend(shapes),
                    Polarity::Clear => {
                        copper.append(&mut waiting);
                        copper = difference(&union_all(&copper), &shapes);
                    }
                }
            }
            copper.append(&mut waiting);
            for polygon in union_all(&copper) {
                pieces.push((*layer, polygon.aabb(), polygon));
            }
        }
        let mut read = Self {
            joined: (0..pieces.len()).collect(),
            pieces,
            holes: drills
                .iter()
                .filter(|file| file.plated)
                .flat_map(|file| file.holes.iter().map(|hole| (hole.at, file.layer_span)))
                .collect(),
        };
        // A hole joins the layers its file says it is drilled between, and no others
        for (at, span) in read.holes.clone() {
            let around: Vec<usize> = sheets
                .iter()
                .filter(|(layer, _)| in_span(span, *layer))
                .filter_map(|(layer, _)| read.index_at(at, *layer))
                .collect();
            for pair in around.windows(2) {
                let (a, b) = (read.root(pair[0]), read.root(pair[1]));
                read.joined[a.max(b)] = a.min(b);
            }
        }
        read
    }

    fn index_at(&self, at: Point, layer: CopperLayer) -> Option<usize> {
        self.pieces.iter().position(|(on, bounds, polygon)| {
            *on == layer
                && bounds.contains(at)
                && polygon.contains_point(at).is_inside_or_boundary()
        })
    }

    fn root(&self, mut piece: usize) -> usize {
        while self.joined[piece] != piece {
            piece = self.joined[piece];
        }
        piece
    }

    /// The copper at this place on this layer, named by everything it is joined to.
    fn piece_at(&self, at: Point, layer: CopperLayer) -> Option<usize> {
        self.index_at(at, layer).map(|piece| self.root(piece))
    }
}

/// The nets the design rules say are joined on purpose.
pub(crate) fn ties(app: &App) -> Vec<(String, String)> {
    app.rules
        .net_ties
        .iter()
        .map(|tie| (tie.a.clone(), tie.b.clone()))
        .collect()
}

// ── The check checks ────────────────────────────────────

mod the_fab_check {
    use super::*;
    use copperweft_geom::{Aabb, Contour};
    use copperweft_model::{
        Component, Footprint, Net, NetPin, Pad, PadShape, PinRef, Stackup, Track, Via, Zone,
    };

    /// Six layers. A and B are joined by a track on the top; C and D are each dropped
    /// with a via to a plane on L4. E is alone on another net.
    fn six_layers() -> Board {
        let mut board = Board::new();
        board.stackup = Stackup::standard(6);
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            pt("-10", "-10"),
            pt("10", "10"),
        )));
        let mut footprint = Footprint::new("PAD");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("0.8"),
                height: mmv("0.8"),
            },
            pt("0", "0"),
        ));
        let fp = board.footprints.insert(footprint);
        for (name, x, y) in [
            ("A", "-6", "5"),
            ("B", "6", "5"),
            ("C", "-6", "-5"),
            ("D", "6", "-5"),
            ("E", "0", "0"),
        ] {
            board.components.insert(Component::new(name, fp, pt(x, y)));
        }
        let pin = |name: &str| NetPin::new(PinRef::new(name, "1"));
        let mut netlist = copperweft_model::Netlist::new();
        let top = netlist.add(Net::new("TOP").with_pins([pin("A"), pin("B")]));
        let rail = netlist.add(Net::new("RAIL").with_pins([pin("C"), pin("D")]));
        netlist.add(Net::new("ALONE").with_pins([pin("E")]));
        board.netlist = netlist;

        board.tracks.insert(
            Track::segment(pt("-6", "5"), pt("6", "5"), mmv("0.2"), CopperLayer(0)).with_net(top),
        );
        for x in ["-6", "6"] {
            board.vias.insert(
                Via::through(pt(x, "-5"), mmv("0.45"), mmv("0.2"), &board.stackup).with_net(rail),
            );
        }
        let mut plane = Zone::new(
            Contour::from_aabb(Aabb::from_corners(pt("-9", "-9"), pt("9", "9"))),
            vec![CopperLayer(3)],
            mmv("0.2"),
            mmv("0.2"),
        );
        plane.net = Some(rail);
        board.zones.insert(plane);
        let mut app = App::with(board, None, String::new());
        app.refill_zones();
        app.board
    }

    /// A board that is connected as its netlist says reads back clean, **through a
    /// plane on an inner layer of a six-layer board**.
    #[test]
    fn a_board_wired_as_its_netlist_says_reads_back_clean() {
        let board = six_layers();
        let read = fab_connectivity(&board, &[]);
        assert!(read.is_clean(), "{read:?}");
        assert_eq!(read.looked_at, 5);
    }

    #[test]
    fn a_missing_connection_is_found() {
        let mut board = six_layers();
        let track = board.tracks.iter().next().map(|(id, _)| *id).expect("it");
        board.tracks.remove(track);
        let read = fab_connectivity(&board, &[]);
        assert_eq!(read.opens.len(), 1, "{read:?}");
        assert!(read.opens[0].starts_with("TOP:"), "{read:?}");
        assert!(read.shorts.is_empty(), "{read:?}");
    }

    /// A via that does not reach its plane leaves the rail open. The via is taken out
    /// and the fill made again, so the plane closes over where it was.
    #[test]
    fn a_pin_that_does_not_reach_its_plane_is_found() {
        let mut board = six_layers();
        let via = board.vias.iter().next().map(|(id, _)| *id).expect("it");
        board.vias.remove(via);
        let mut app = App::with(board, None, String::new());
        app.refill_zones();
        let read = fab_connectivity(&app.board, &[]);
        assert_eq!(read.opens.len(), 1, "{read:?}");
        assert!(read.opens[0].starts_with("RAIL:"), "{read:?}");
    }

    /// ★ A blind via joins only the layers it spans. C reaches the plane on L4 through
    /// a through via; D's via is made to stop at L2, so the rail is open at D — and
    /// stopping at L4 it reaches the plane without touching L5 and L6.
    #[test]
    fn a_via_joins_only_the_layers_it_spans() {
        let mut board = six_layers();
        let at_d = board
            .vias
            .iter()
            .find(|(_, via)| via.at == pt("6", "-5"))
            .map(|(id, _)| *id)
            .expect("the via under D");
        board.vias.get_mut(at_d).expect("it").to = CopperLayer(1);
        let mut app = App::with(board, None, String::new());
        app.refill_zones();
        let read = fab_connectivity(&app.board, &[]);
        assert_eq!(read.opens.len(), 1, "{read:?}");
        assert!(read.opens[0].starts_with("RAIL:"), "{read:?}");

        app.board.vias.get_mut(at_d).expect("it").to = CopperLayer(3);
        app.refill_zones();
        let read = fab_connectivity(&app.board, &[]);
        assert!(read.is_clean(), "{read:?}");
        // A track of another net passing under the blind via on the bottom is not
        // joined to it: nothing is drilled there
        let other = app
            .board
            .netlist
            .iter()
            .find(|(_, net)| net.name == "ALONE")
            .map(|(id, _)| id)
            .expect("the net");
        app.board.tracks.insert(
            Track::segment(pt("0", "0"), pt("0", "-5"), mmv("0.2"), CopperLayer(0)).with_net(other),
        );
        app.board.tracks.insert(
            Track::segment(pt("0", "-5"), pt("6", "-5"), mmv("0.2"), CopperLayer(5))
                .with_net(other),
        );
        app.board.vias.insert(
            Via::through(pt("0", "-5"), mmv("0.45"), mmv("0.2"), &app.board.stackup)
                .with_net(other),
        );
        app.refill_zones();
        let read = fab_connectivity(&app.board, &[]);
        assert!(read.is_clean(), "{read:?}");
    }

    #[test]
    fn copper_that_joins_two_nets_is_found() {
        let mut board = six_layers();
        // From A (net TOP) across E (net ALONE)
        board.tracks.insert(Track::segment(
            pt("-6", "5"),
            pt("0", "0"),
            mmv("0.2"),
            CopperLayer(0),
        ));
        let read = fab_connectivity(&board, &[]);
        assert_eq!(read.shorts, ["ALONE + TOP"], "{read:?}");
        // Declared as joined on purpose, it is one net
        let tied = fab_connectivity(&board, &[("TOP".into(), "ALONE".into())]);
        assert!(tied.is_clean(), "{tied:?}");
    }

    /// ★ A net that starts on a round through-hole pad is routed.
    ///
    /// Which nets are unfinished was told by comparing where each ratsnest line starts
    /// with the positions of the pads. A round pad is held as a polygon, and the point
    /// that stands for it is a micrometre off its centre: the net of every screw
    /// terminal whose line started on the terminal was taken for finished, and the
    /// router said "nothing to route" (three nets of `examples/loop-logger`).
    #[test]
    fn a_net_that_starts_on_a_round_through_hole_pad_is_routed() {
        let mut board = Board::new();
        board.stackup = Stackup::standard(2);
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            pt("-10", "-5"),
            pt("10", "5"),
        )));
        let mut terminal = Footprint::new("TERMINAL");
        terminal.pads.push(Pad::through_hole(
            "1",
            PadShape::Circle {
                diameter: mmv("2.6"),
            },
            pt("0", "0"),
            mmv("1.3"),
        ));
        let terminal = board.footprints.insert(terminal);
        let mut chip = Footprint::new("PAD");
        chip.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("0.7"),
                height: mmv("1.7"),
            },
            pt("0", "0"),
        ));
        let chip = board.footprints.insert(chip);
        // An odd position, as a 5.08 mm pitch gives
        board
            .components
            .insert(Component::new("J1", terminal, pt("-6.46", "1.46")));
        board
            .components
            .insert(Component::new("F1", chip, pt("5", "-1")));
        let pin = |name: &str| NetPin::new(PinRef::new(name, "1"));
        let mut netlist = copperweft_model::Netlist::new();
        netlist.add(Net::new("VIN").with_pins([pin("J1"), pin("F1")]));
        board.netlist = netlist;

        let mut app = App::with(board, None, String::new());
        let report = app.route_all(4, false);
        assert_eq!(report["unrouted"], 0, "{report}");
        assert_eq!(report["drc_errors"], 0, "{report}");
        assert!(!app.board.tracks.is_empty(), "{report}");
        let read = fab_connectivity(&app.board, &[]);
        assert!(read.is_clean(), "{read:?}");
    }

    /// ★ Tidying does not trim a connection down to a via that only reaches the edge
    /// of a pad.
    ///
    /// The router leaves a pad by a short track to a via whose rim is exactly on the
    /// pad's edge. Every point of that track is on the pad or on the via, so it looks
    /// like copper lying on copper, and the checks — for which copper that touches is
    /// connected — still see one net without it. Trimming it away would report a board
    /// finished with a net that is open in its fabrication files (the two-layer build
    /// of `examples/loop-logger` has this shape).
    #[test]
    fn tidying_keeps_the_track_between_a_pad_and_a_via_at_its_edge() {
        use copperweft_model::{Author, Provenance};
        let mut board = Board::new();
        board.stackup = Stackup::standard(2);
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            pt("-5", "-5"),
            pt("10", "5"),
        )));
        let mut footprint = Footprint::new("PAD");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("1.7"),
                height: mmv("0.7"),
            },
            pt("0", "0"),
        ));
        let fp = board.footprints.insert(footprint);
        board
            .components
            .insert(Component::new("A", fp, pt("0", "0")));
        board
            .components
            .insert(Component::new("B", fp, pt("6", "0")));
        let pin = |name: &str| NetPin::new(PinRef::new(name, "1"));
        let mut netlist = copperweft_model::Netlist::new();
        let net = netlist.add(Net::new("N").with_pins([pin("A"), pin("B")]));
        board.netlist = netlist;

        let machine = Provenance::generated(Author::AutoRoute);
        // The pad's edge is at x = 0.85; the via's rim reaches it and no further
        let beside = pt("1.15", "0");
        let stub = board.tracks.insert(
            Track::segment(pt("0", "0"), beside, mmv("0.2"), CopperLayer(0))
                .with_net(net)
                .with_provenance(machine.clone()),
        );
        board.tracks.insert(
            Track::segment(beside, pt("6", "0"), mmv("0.2"), CopperLayer(1))
                .with_net(net)
                .with_provenance(machine.clone()),
        );
        for at in [beside, pt("6", "0")] {
            let mut via = Via::through(at, mmv("0.6"), mmv("0.3"), &board.stackup).with_net(net);
            via.provenance = machine.clone();
            board.vias.insert(via);
        }
        assert!(fab_connectivity(&board, &[]).is_clean());

        let mut app = App::with(board, None, String::new());
        let report = app.tidy_routing();
        assert!(
            app.board.tracks.get(stub).is_some(),
            "the track from the pad to the via is gone: {report}"
        );
        let read = fab_connectivity(&app.board, &[]);
        assert!(read.is_clean(), "{read:?}\n{report}");
    }
}

/// Reads back the fabrication files of **any project**, and says where its copper
/// disagrees with its netlist. For looking into a board by hand:
///
/// ```sh
/// CW_FAB_CHECK=path/to/board.cwft \
///   cargo test -p copperweft-app --release fab_check::a_project_reads_back_as_its_netlist \
///   -- --ignored --nocapture
/// ```
#[test]
#[ignore = "checks the project named by CW_FAB_CHECK. Run by hand"]
fn a_project_reads_back_as_its_netlist() {
    let Ok(project) = std::env::var("CW_FAB_CHECK") else {
        println!("set CW_FAB_CHECK to a project (.cwft)");
        return;
    };
    let app = App::open(Some(PathBuf::from(&project)), false);
    // With CW_FAB_DUMP set to a directory, the files that were read are left there
    if let Ok(dump) = std::env::var("CW_FAB_DUMP") {
        copperweft_fab::export::write_package(
            &app.board,
            &copperweft_fab::export::ExportOptions::default(),
            Path::new(&dump),
        )
        .expect("the fabrication files");
    }
    let read = fab_connectivity(&app.board, &ties(&app));
    println!(
        "{project}: {} layers, {} places looked at\n  opens: {:#?}\n  shorts: {:#?}\n  where: {:#?}\n  missing: {:#?}",
        app.board.stackup.copper_count(),
        read.looked_at,
        read.opens,
        read.shorts,
        read.short_places,
        read.missing
    );
    assert!(read.is_clean());
}

/// What must hold of any routed board, whatever was left unrouted: the copper the
/// router added is where the board has layers, its vias go through the whole board,
/// and **the fabrication files short nothing**.
pub(crate) fn check_routed_copper(app: &App, layers: u8) -> FabConnectivity {
    let top = CopperLayer(0);
    let bottom = CopperLayer(layers - 1);
    assert_eq!(app.board.stackup.copper_count(), layers);
    // Tracks are on the outer layers and on the inner layers left empty. A layer with a
    // zone on it is a plane: a track there would cut it
    for track in app.board.tracks.values() {
        let plane = track.layer != top
            && track.layer != bottom
            && app
                .board
                .zones
                .values()
                .any(|zone| zone.layers.contains(&track.layer));
        assert!(
            track.layer <= bottom && !plane,
            "a track is on L{}, which the router does not use",
            u16::from(track.layer.0) + 1
        );
    }
    for via in app.board.vias.values() {
        assert_eq!(
            (via.from.min(via.to), via.from.max(via.to)),
            (top, bottom),
            "a via does not go through the whole board"
        );
    }
    let read = fab_connectivity(&app.board, &ties(app));
    assert!(read.missing.is_empty(), "{:?}", read.missing);
    assert!(
        read.shorts.is_empty(),
        "the fabrication files short nets: {:?}",
        read.shorts
    );
    read
}
