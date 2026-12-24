//! Design rule checking (DESIGN.md, "Design rules" and "Zones").
//!
//! # What is checked
//!
//! | Check | What it looks at |
//! |------|------|
//! | Clearance | Whether copper of different nets is too close |
//! | Board edge | Whether copper is too close to the board outline |
//! | Hole spacing | Whether holes are too close to each other |
//! | Annular ring | Whether the land is large enough for its drill |
//! | Dimensions | Whether track width and drill diameter meet the net class minimum |
//! | Forbidden areas | Whether copper has entered a keepout |
//! | **Unconnected** | Whether the pins that must be routed are connected |
//!
//! # The unconnected check and connectivity ownership
//!
//! The unconnected check respects [`ConnectivityOwnership`].
//! An item marked `Manual` is assumed to have been "connected with copper by a
//! person", so it is **not reported as unconnected** even when it is not connected.
//!
//! Without this, a hand-drawn antenna (where `J1.FEED` is merged into the
//! GND net) would keep producing a false unconnected error that never goes away
//! (DESIGN.md, "The antenna that is not in the netlist").

mod from_board;
mod item;
mod jlc;

use std::collections::{BTreeMap, BTreeSet};

use copperweft_geom::{Aabb, Contour, Point};
use copperweft_i18n::tr;
use copperweft_model::CopperLayer;
use copperweft_rules::{ItemKind, RuleSet, Severity};
use copperweft_units::Nm;

pub use copperweft_model::ConnectivityOwnership;
pub use from_board::{BoardItems, items};
pub use item::{DrcItem, Hole, ItemRef, SpatialIndex, shapes_touch, violates_clearance};

/// One violation.
#[derive(Debug, Clone, PartialEq)]
pub struct Violation {
    /// The kind of constraint (`clearance` and so on).
    pub constraint: &'static str,
    /// Where the value came from (a rule name or a net class name).
    pub source: String,
    pub severity: Severity,
    pub message: String,
    pub location: Point,
    pub layer: Option<CopperLayer>,
    /// The items involved.
    pub items: Vec<ItemRef>,
}

impl core::fmt::Display for Violation {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let items: Vec<String> = self.items.iter().map(ToString::to_string).collect();
        write!(
            f,
            "[{:?}] {}: {} ({}) @ {}",
            self.severity,
            self.constraint,
            self.message,
            items.join(" / "),
            self.location
        )
    }
}

/// The result of a check.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrcReport {
    pub violations: Vec<Violation>,
    /// The number of items checked.
    pub checked_items: usize,
    /// The number of pairs the clearance test ran on. Used to see how well the index works.
    pub checked_pairs: usize,
}

impl DrcReport {
    pub fn is_clean(&self) -> bool {
        self.violations.is_empty()
    }

    /// Whether there is a violation that should stop the output.
    pub fn has_errors(&self) -> bool {
        self.violations.iter().any(|v| v.severity.blocks_output())
    }

    pub fn errors(&self) -> impl Iterator<Item = &Violation> {
        self.violations
            .iter()
            .filter(|v| v.severity == Severity::Error)
    }

    pub fn warnings(&self) -> impl Iterator<Item = &Violation> {
        self.violations
            .iter()
            .filter(|v| v.severity == Severity::Warning)
    }

    fn push(&mut self, violation: Violation) {
        if violation.severity.is_reported() {
            self.violations.push(violation);
        }
    }
}

/// The board edge. The distance from copper to it is checked.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BoardOutline {
    pub contours: Vec<Contour>,
}

impl BoardOutline {
    pub fn new(contours: Vec<Contour>) -> Self {
        Self { contours }
    }

    fn extents(&self) -> Aabb {
        self.contours
            .iter()
            .fold(Aabb::EMPTY, |bb, c| bb.union(c.aabb()))
    }
}

/// The input of a check.
#[derive(Debug, Clone)]
pub struct DrcInput<'a> {
    pub items: &'a [DrcItem],
    pub rules: &'a RuleSet,
    pub layer_count: u8,
    pub outline: Option<&'a BoardOutline>,
    /// The minimum distance from the board edge. `None` means the fabrication profile's value.
    pub edge_clearance: Option<Nm>,
}

impl<'a> DrcInput<'a> {
    pub fn new(items: &'a [DrcItem], rules: &'a RuleSet, layer_count: u8) -> Self {
        Self {
            items,
            rules,
            layer_count,
            outline: None,
            edge_clearance: None,
        }
    }

    pub fn with_outline(mut self, outline: &'a BoardOutline) -> Self {
        self.outline = Some(outline);
        self
    }

    fn edge_clearance(&self) -> Nm {
        self.edge_clearance
            .unwrap_or(self.rules.fab.min_edge_clearance)
    }
}

/// Runs every check.
pub fn check(input: &DrcInput<'_>) -> DrcReport {
    let mut report = DrcReport {
        checked_items: input.items.len(),
        ..DrcReport::default()
    };
    let index = SpatialIndex::build(input.items);

    if input.rules.fab.jlc_density.is_some() {
        jlc::check(input, &index, &mut report);
    }
    check_clearance(input, &index, &mut report, None);
    check_dimensions(input, &mut report);
    check_holes(input, &index, &mut report);
    check_edge_clearance(input, &mut report);
    check_disallowed(input, &mut report);
    check_keepouts(input, &index, &mut report);
    check_connectivity(input.items, &mut report);

    // Keep the report order stable. CI needs this to follow differences.
    report.violations.sort_by(|a, b| {
        a.constraint
            .cmp(b.constraint)
            .then(a.location.x.cmp(&b.location.x))
            .then(a.location.y.cmp(&b.location.y))
            .then(a.message.cmp(&b.message))
    });
    report
}

/// Re-evaluate only the dimensional constraints used for import comparisons.
/// This deliberately returns counts, never a report usable for fabrication.
pub fn comparison_error_counts(
    input: &DrcInput<'_>,
    constraints: &[&str],
    clearance: Option<ClearanceComparison>,
) -> std::collections::BTreeMap<&'static str, usize> {
    let mut report = DrcReport::default();
    if clearance.is_some() {
        check_clearance(
            input,
            &SpatialIndex::build(input.items),
            &mut report,
            clearance,
        );
    }
    if constraints.contains(&"annular_width") {
        check_dimensions(input, &mut report);
    }
    if constraints.contains(&"hole_to_hole") || constraints.contains(&"hole_size") {
        check_holes(input, &SpatialIndex::build(input.items), &mut report);
    }
    if constraints.contains(&"edge_clearance") {
        check_edge_clearance(input, &mut report);
    }
    let mut counts = std::collections::BTreeMap::new();
    for v in report
        .errors()
        .filter(|v| constraints.contains(&v.constraint))
    {
        *counts.entry(v.constraint).or_default() += 1;
    }
    counts
}

/// The connectivity check alone: the "unconnected" errors of `items`.
///
/// **For asking the same question many times.** Whether a track may be removed depends
/// only on whether its net stays in one piece, and that reads nothing but the copper of
/// that net; running every check for it measures every pair of items on the board each
/// time. Pass the items of the nets in question.
pub fn unconnected(items: &[DrcItem]) -> Vec<Violation> {
    let mut report = DrcReport::default();
    check_connectivity(items, &mut report);
    report.violations
}

/// The overlap that is let through at the edge of a keepout (the error of approximating
/// circles and round ends with polygons).
const KEEPOUT_SLACK: Nm = Nm::new(10_000);

/// Whether anything forbidden is inside a keepout.
fn check_keepouts(input: &DrcInput<'_>, index: &SpatialIndex, report: &mut DrcReport) {
    for (i, keepout) in input.items.iter().enumerate() {
        if keepout.kind != ItemKind::Keepout || keepout.forbids.is_empty() {
            continue;
        }
        for j in index.neighbours(input.items, i, Nm::ZERO) {
            let item = &input.items[j];
            let Some(layer) = keepout.shares_layer(item) else {
                continue;
            };
            if !keepout.forbids.contains(&item.kind) {
                continue;
            }
            // The excepted classes. **If the item has no class, use the class the rules
            // assign to its net** -- an item built from the board carries only a net name,
            // so looking at the item alone, "only the GND antenna copper may be placed
            // here" has no effect and the antenna itself becomes a violation.
            let class = item.net_class.clone().or_else(|| {
                item.net
                    .as_deref()
                    .and_then(|net| input.rules.net_classes.assigned_class(net))
                    .map(str::to_owned)
            });
            if class.is_some_and(|class| keepout.except_classes.contains(&class)) {
                continue;
            }
            // **Only when it enters with some area.** Merely touching the edge
            // (a zone filled right up to the keepout) is not inside.
            //
            // **The error of the polygon approximation is let through.** Cutting a zone
            // with a rounded board outline leaves a thin overlap of a few µm along the
            // edge. Compare against a slightly shrunk keepout.
            let inner = copperweft_geom::offset(
                &keepout.shape,
                Nm::ZERO - KEEPOUT_SLACK,
                copperweft_geom::JoinStyle::CLEARANCE,
            );
            if copperweft_geom::intersection(&inner, &item.shape).is_empty() {
                continue;
            }
            report.push(Violation {
                constraint: "keepout",
                source: keepout.reference.to_string(),
                severity: Severity::Error,
                message: tr!(
                    "{item} is inside {keepout}",
                    item = item.reference,
                    keepout = keepout.reference
                ),
                location: item.location(),
                layer: Some(layer),
                items: vec![keepout.reference.clone(), item.reference.clone()],
            });
        }
    }
}

/// Recheck copper gaps with a source editor's tolerance and separate mechanical
/// hole clearance. This never changes the production DRC or export gates.
#[derive(Debug, Clone, Copy)]
pub struct ClearanceComparison {
    pub tolerance: Nm,
    pub hole_gap: Option<Nm>,
    pub board_minimum: Nm,
}

impl ClearanceComparison {
    fn limit(self, a: &DrcItem, b: &DrcItem, copper: Nm) -> Nm {
        let bare = |item: &DrcItem| {
            item.hole.is_some_and(|h| {
                !h.plated
                    && h.axis.is_none()
                    && item.shape.len() == 1
                    && item.shape[0]
                        .outer()
                        .points()
                        .iter()
                        .all(|p| p.distance(h.at) <= h.diameter / 2 + Nm::new(1))
            })
        };
        let gap = if bare(a) || bare(b) {
            self.hole_gap.unwrap_or(copper)
        } else {
            copper
        };
        // Preserve contact/overlap even when no positive clearance is required.
        (gap - self.tolerance).max(Nm::new(1))
    }
}

fn check_clearance(
    input: &DrcInput<'_>,
    index: &SpatialIndex,
    report: &mut DrcReport,
    comparison: Option<ClearanceComparison>,
) {
    // The margin used to narrow the index search. Estimates the largest clearance the rules can return.
    let margin = max_clearance(input).max(comparison.and_then(|c| c.hole_gap).unwrap_or(Nm::ZERO));

    for (i, a) in input.items.iter().enumerate() {
        if !a.kind.is_copper() {
            continue;
        }
        for j in index.neighbours(input.items, i, margin) {
            // Look at each pair only once
            if j <= i {
                continue;
            }
            let b = &input.items[j];
            if !b.kind.is_copper() || a.same_net_as(b) || same_pin(a, b) || joined_without_net(a, b)
            {
                continue;
            }
            // **A pair that may be joined (a net tie) is not checked for clearance against each other.**
            // **A pair tied in one place is exempt there and nowhere else**: what
            // each has inside the circle is left out, and the rest is held to the
            // clearance like any two nets.
            let places = match (&a.net, &b.net) {
                (Some(na), Some(nb)) => input.rules.tie_places(na, nb),
                _ => None,
            };
            if places.as_ref().is_some_and(Vec::is_empty) {
                continue;
            }
            // (Only a pair tied in a place pays for this: every other pair is
            // measured as it is, without a copy)
            let outside = |shape: &[copperweft_geom::Polygon]| {
                places.as_ref().map(|places| {
                    let circles: Vec<copperweft_geom::Polygon> = places
                        .iter()
                        .map(|place| {
                            copperweft_geom::Polygon::new(copperweft_model::circle_contour(
                                Point::new(place.x, place.y),
                                place.radius,
                                Nm::new(2_000),
                            ))
                        })
                        .collect();
                    copperweft_geom::difference(shape, &circles)
                })
            };
            let (cut_a, cut_b) = (outside(&a.shape), outside(&b.shape));
            let (shape_a, shape_b): (&[copperweft_geom::Polygon], &[copperweft_geom::Polygon]) = (
                cut_a.as_deref().unwrap_or(&a.shape),
                cut_b.as_deref().unwrap_or(&b.shape),
            );
            let Some(layer) = a.shares_layer(b) else {
                continue;
            };

            report.checked_pairs += 1;
            let mut required = input.rules.clearance_between(
                &a.context(),
                &b.context(),
                Some(layer),
                input.layer_count,
            );
            // **Between pads of the same component, the component's shape decides the gap.**
            // The person routing cannot change it, so measure against the fabrication
            // minimum, not the net class clearance.
            let same_part = comparison.is_none()
                && a.kind == ItemKind::Pad
                && b.kind == ItemKind::Pad
                && a.component.is_some()
                && a.component == b.component;
            if same_part {
                required.value = required.value.min(input.rules.fab.min_clearance);
            }
            let local = if same_part {
                Nm::ZERO
            } else {
                a.local_clearance.max(b.local_clearance).unwrap_or(Nm::ZERO)
            };
            if local >= required.value && local > Nm::ZERO {
                required.source = "pad clearance".into();
                required.value = local;
                required.severity = Severity::Error;
            }
            // **A recommendation does not replace the requirement.** When the rule that
            // matched only warns (a role's recommended clearance), the pair is still held
            // to what the net classes require, as an error. Without this, copper of two
            // nets that overlaps — a short — would be reported as "closer than recommended".
            if required.severity != Severity::Error {
                let mut floor = input
                    .rules
                    .class_clearance_between(&a.context(), &b.context());
                if same_part {
                    floor.value = floor.value.min(input.rules.fab.min_clearance);
                }
                if local > floor.value {
                    floor.value = local;
                    floor.source = "pad clearance".into();
                }
                if floor.value < required.value && violates_clearance(shape_a, shape_b, floor.value)
                {
                    required = floor;
                }
            }
            if let Some(c) = comparison {
                // Local KiCad clearances replace that item's class value,
                // with the board minimum still binding both sides of the gap.
                if a.local_clearance.is_some() || b.local_clearance.is_some() {
                    let gap = |item: &DrcItem| {
                        item.local_clearance.unwrap_or_else(|| {
                            let ctx = item.context();
                            input.rules.class_clearance_between(&ctx, &ctx).value
                        })
                    };
                    required.value = gap(a).max(gap(b)).max(c.board_minimum);
                }
                required.value = c.limit(a, b, required.value);
            }
            if violates_clearance(shape_a, shape_b, required.value) {
                report.push(Violation {
                    constraint: "clearance",
                    source: required.source.clone(),
                    severity: required.severity,
                    message: tr!(
                        "{a} and {b} are closer than {clearance}",
                        a = a.reference,
                        b = b.reference,
                        clearance = required.value
                    ),
                    location: a.location(),
                    layer: Some(layer),
                    items: vec![a.reference.clone(), b.reference.clone()],
                });
                if required.severity == Severity::Error {
                    continue;
                }
            }
            // **What the fab cannot make is an error whatever the rules allow.** A net
            // class or a rule may ask for less than the fabrication minimum (nothing
            // rewrites what a person set), so the minimum is checked by itself, under
            // its own name. A pair already reported as an error above is not said twice.
            if comparison.is_some() {
                continue;
            }
            let limit = input.rules.fab.min_clearance;
            if (required.value < limit || required.severity != Severity::Error)
                && violates_clearance(shape_a, shape_b, limit)
            {
                report.push(Violation {
                    constraint: "fab_clearance",
                    source: format!("fab '{}'", input.rules.fab.name),
                    severity: Severity::Error,
                    message: tr!(
                        "{a} and {b} are closer than the fabrication minimum {limit}",
                        a = a.reference,
                        b = b.reference,
                        limit = limit
                    ),
                    location: a.location(),
                    layer: Some(layer),
                    items: vec![a.reference.clone(), b.reference.clone()],
                });
            }
        }
    }
}

/// Whether both are pads of one pin: the same pad number on the same component.
///
/// A footprint may give a pin several pads (the two faces of an edge-clip contact,
/// the halves of a split land). **They are one conductor**, whether or not the pin
/// is on a net, so they are never measured against each other.
fn same_pin(a: &DrcItem, b: &DrcItem) -> bool {
    matches!(a.reference, ItemRef::Pad { .. }) && a.reference == b.reference
}

/// Whether both are drawn copper with no net that touches: a track begun on bare
/// board and the via dropped on it, two such tracks meeting at a point.
///
/// **Copper that is on no net and joined is one conductor**: there are no two nets
/// for it to short. Apart but too close, it is still reported, and so is anything
/// it touches that has a net.
fn joined_without_net(a: &DrcItem, b: &DrcItem) -> bool {
    let drawn = |item: &DrcItem| {
        item.net.is_none() && matches!(item.reference, ItemRef::Track(_) | ItemRef::Via(_))
    };
    drawn(a) && drawn(b) && violates_clearance(&a.shape, &b.shape, Nm::new(1))
}

/// The largest clearance the rules and net classes can require. Used as the search radius of the index.
pub fn max_clearance(input: &DrcInput<'_>) -> Nm {
    let from_classes = input
        .rules
        .net_classes
        .names()
        .filter_map(|name| input.rules.net_classes.resolve(name).ok())
        .map(|class| class.clearance)
        .max()
        .unwrap_or(Nm::ZERO);
    let from_rules = input
        .rules
        .rules
        .iter()
        .filter_map(|rule| rule.constraint.bounds().and_then(|b| b.min))
        .max()
        .unwrap_or(Nm::ZERO);
    let local = input
        .items
        .iter()
        .filter_map(|item| item.local_clearance)
        .max()
        .unwrap_or(Nm::ZERO);
    from_classes
        .max(local)
        .max(from_rules)
        .max(input.edge_clearance())
        .max(input.rules.fab.min_clearance)
}

fn microvia_drill(input: &DrcInput<'_>, item: &DrcItem) -> Option<Nm> {
    let [first, last] = item.layers.as_slice() else {
        return None;
    };
    if item.kind != ItemKind::Via {
        return None;
    }
    let hole = item.hole?;
    input
        .rules
        .fab
        .allowed_microvia_drill(
            [first.0.min(last.0) + 1, first.0.max(last.0) + 1],
            input.layer_count,
        )
        .filter(|&d| d == hole.diameter)
}

/// Whether track width, via diameter and drill diameter meet the net class minimum.
fn check_dimensions(input: &DrcInput<'_>, report: &mut DrcReport) {
    for item in input.items {
        let layer = item.layers.first().copied();
        let context = item.context();

        let fab = &input.rules.fab;
        if let Some((diameter, finish)) = item.round_smd
            && diameter <= fab.enig_up_to
            && finish != copperweft_model::SurfaceFinish::Enig
        {
            report.push(Violation {
                constraint: "fab_finish",
                source: fab.name.clone(),
                severity: Severity::Error,
                message: format!("{}: round SMD pad {diameter} requires ENIG", item.reference),
                location: item.location(),
                layer,
                items: vec![item.reference.clone()],
            });
        }
        let constraint = match item.kind {
            ItemKind::Track => "track_width",
            ItemKind::Via => "via_diameter",
            _ => continue,
        };

        // **A track the fab cannot make is an error whatever its net class allows**,
        // under its own name. It is said once: the class minimum is not reported on
        // top of it. (A neck-down never reaches below this either: `is_neck_down`.)
        let limit = input.rules.fab.min_track_width;
        let below_fab = item.kind == ItemKind::Track && item.width.is_some_and(|w| w < limit);
        if let (true, Some(width)) = (below_fab, item.width) {
            report.push(Violation {
                constraint: "fab_track_width",
                source: format!("fab '{}'", input.rules.fab.name),
                severity: Severity::Error,
                message: tr!(
                    "{item}: track width {width} is below the fabrication minimum {limit}",
                    item = item.reference,
                    width = width,
                    limit = limit
                ),
                location: item.location(),
                layer,
                items: vec![item.reference.clone()],
            });
        }

        if !below_fab
            && item.kind == ItemKind::Track
            && let Some(width) = item.width
            && let Some(limit) = item
                .net
                .as_ref()
                .and_then(|n| input.rules.load_widths.get(n))
            && width < *limit
        {
            report.push(Violation {
                constraint: "track_width",
                source: "current".into(),
                severity: Severity::Error,
                message: format!(
                    "{}: width {width} below current requirement {limit}",
                    item.reference
                ),
                location: item.location(),
                layer,
                items: vec![item.reference.clone()],
            });
            continue;
        }
        if !below_fab
            && let Some(width) = item.width
            && let Some(resolved) = (match microvia_drill(input, item) {
                Some(drill) => Some(input.rules.microvia_land_bounds(
                    &context,
                    layer,
                    input.layer_count,
                    drill,
                )),
                None => input
                    .rules
                    .bounds_for(constraint, &context, layer, input.layer_count),
            })
            && let Some(problem) = resolved.value.violation(width)
            && !(item.kind == ItemKind::Track && is_neck_down(input, item, width))
        {
            report.push(Violation {
                constraint: if constraint == "track_width" {
                    "track_width"
                } else {
                    "via_diameter"
                },
                source: resolved.source.clone(),
                severity: resolved.severity,
                message: format!("{}: {problem}", item.reference),
                location: item.location(),
                layer,
                items: vec![item.reference.clone()],
            });
        }

        // For a via, also look at the annular ring
        if item.kind == ItemKind::Via
            && let (Some(hole), Some(diameter)) = (item.hole, item.width)
        {
            let annular = (diameter - hole.diameter) / 2;
            let limit = input.rules.fab.min_annular_ring;
            if annular < limit {
                report.push(Violation {
                    constraint: "annular_width",
                    source: format!("fab '{}'", input.rules.fab.name),
                    severity: Severity::Error,
                    message: tr!(
                        "{item}: annular ring {annular} is below the minimum {limit}",
                        item = item.reference,
                        annular = annular,
                        limit = limit
                    ),
                    location: item.location(),
                    layer,
                    items: vec![item.reference.clone()],
                });
            }
        }
    }
}

/// Whether this is a short narrow stretch coming out of a pad (a neck-down).
///
/// Only one whose end sits on a pad of the same net, whose length is at most
/// [`RuleSet::neckdown_length`], and which does not go below the fabrication minimum.
fn is_neck_down(input: &DrcInput<'_>, track: &DrcItem, width: Nm) -> bool {
    if width < input.rules.fab.min_track_width || track.path.len() < 2 || track.net.is_none() {
        return false;
    }
    let length = track
        .path
        .windows(2)
        .map(|pair| copperweft_geom::Segment::new(pair[0], pair[1]).length())
        .fold(Nm::ZERO, |sum, piece| sum + piece);
    if length > input.rules.neckdown_length {
        return false;
    }
    let ends = [track.path[0], track.path[track.path.len() - 1]];
    input.items.iter().any(|pad| {
        pad.kind == ItemKind::Pad
            && pad.net == track.net
            && pad.layers.iter().any(|layer| track.layers.contains(layer))
            && ends.iter().any(|end| {
                pad.shape.iter().any(|shape| {
                    shape.contains_point(*end) != copperweft_geom::Containment::Outside
                })
            })
    })
}

/// Drill centre against a pad outline. Exact contact at the specified limit is allowed.
pub fn within_pad_margin(
    shape: &copperweft_geom::Polygon,
    at: copperweft_geom::Point,
    margin: Nm,
) -> bool {
    shape.contains_point(at).is_inside_or_boundary()
        || shape
            .outer()
            .edges()
            .any(|edge| edge.distance_cmp(at, margin).is_lt())
}

/// Whether holes are too close to each other, and whether the drill diameter meets the minimum.
fn check_holes(input: &DrcInput<'_>, index: &SpatialIndex, report: &mut DrcReport) {
    let fab = &input.rules.fab;
    let mask_reach = input
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Pad)
        .map(|item| fab.via_pad_margin(Nm::ZERO, item.mask_expansion))
        .max()
        .unwrap_or_default();
    let min_hole_to_hole = input.rules.fab.min_hole_to_hole;
    let min_drill = input.rules.fab.min_drill;

    for (i, a) in input.items.iter().enumerate() {
        let Some(hole_a) = a.hole else { continue };

        if hole_a.diameter < min_drill && microvia_drill(input, a).is_none() {
            report.push(Violation {
                constraint: "hole_size",
                source: format!("fab '{}'", input.rules.fab.name),
                severity: Severity::Error,
                message: tr!(
                    "{item}: drill diameter {drill} is below the minimum {limit}",
                    item = a.reference,
                    drill = hole_a.diameter,
                    limit = min_drill
                ),
                location: hole_a.at,
                layer: None,
                items: vec![a.reference.clone()],
            });
        }

        let limit = input.rules.fab.min_via_to_track;
        for j in index.neighbours(input.items, i, min_hole_to_hole.max(limit).max(mask_reach)) {
            let b = &input.items[j];
            let Some(layer) = a.shares_layer(b) else {
                continue;
            };
            // A same-net electrical connection still exposes an open drill to solder.
            // Surface pads share a layer only with drills reaching that face.
            if a.kind == ItemKind::Via
                && b.kind == ItemKind::Pad
                && !fab.filled_capped_vias
                && let Some(layer) = a
                    .layers
                    .iter()
                    .copied()
                    .find(|&l| (l.0 == 0 || l.0 + 1 == input.layer_count) && b.on_layer(l))
            {
                let near = |distance: Nm| {
                    if let Some((diameter, _)) = b.round_smd {
                        hole_a.at.distance(b.location()) < diameter / 2 + distance
                    } else {
                        b.shape
                            .iter()
                            .any(|p| within_pad_margin(p, hole_a.at, distance))
                    }
                };
                let issue = if b.hole.is_none() && near(hole_a.diameter / 2) {
                    Some(("via_in_pad", "drill overlaps SMD copper".to_string()))
                } else if b.mask_expansion.is_some()
                    && near(fab.via_pad_margin(hole_a.diameter, b.mask_expansion))
                {
                    Some((
                        "via_to_mask",
                        format!(
                            "drill intersects mask opening or gap below {}",
                            fab.min_via_to_mask
                        ),
                    ))
                } else {
                    None
                };
                if let Some((constraint, why)) = issue {
                    report.push(Violation {
                        constraint,
                        source: fab.name.clone(),
                        severity: Severity::Error,
                        message: format!("{} / {}: {why}", a.reference, b.reference),
                        location: hole_a.at,
                        layer: Some(layer),
                        items: vec![a.reference.clone(), b.reference.clone()],
                    });
                }
            }
            if a.kind == ItemKind::Via
                && b.kind == ItemKind::Track
                && limit > Nm::ZERO
                && !a.same_net_as(b)
                && let Some(width) = b.width
                && b.path.windows(2).any(|p| {
                    // An explicit vertex at an unassigned drill joins its
                    // incident segments. Check all other segments, including
                    // any that turn back towards this same via.
                    if a.net.is_none() && b.net.is_none() && p.contains(&hole_a.at) {
                        return false;
                    }
                    copperweft_geom::Segment::new(p[0], p[1])
                        .distance_cmp(hole_a.at, limit + (hole_a.diameter + width) / 2)
                        .is_lt()
                })
            {
                report.push(Violation {
                    constraint: "via_to_track",
                    source: input.rules.fab.name.clone(),
                    severity: Severity::Error,
                    message: format!(
                        "{} drill edge to {} below {limit}",
                        a.reference, b.reference
                    ),
                    location: hole_a.at,
                    layer: Some(layer),
                    items: vec![a.reference.clone(), b.reference.clone()],
                });
            }
            if j <= i {
                continue;
            }
            let Some(hole_b) = b.hole else { continue };

            // The distance between the edges of the holes
            let radii = (hole_a.diameter + hole_b.diameter) / 2;
            if hole_a
                .tool_path()
                .violates_clearance(hole_b.tool_path(), radii + min_hole_to_hole)
            {
                let edge_distance = hole_a.path_distance(hole_b) - radii;
                report.push(Violation {
                    constraint: "hole_to_hole",
                    source: format!("fab '{}'", input.rules.fab.name),
                    severity: Severity::Error,
                    message: tr!(
                        "The holes of {a} and {b} are {distance} apart, less than the minimum {limit}",
                        a = a.reference,
                        b = b.reference,
                        distance = edge_distance,
                        limit = min_hole_to_hole
                    ),
                    location: hole_a.at,
                    layer: None,
                    items: vec![a.reference.clone(), b.reference.clone()],
                });
            }
        }
    }
}

/// Whether copper is too close to the board edge.
fn check_edge_clearance(input: &DrcInput<'_>, report: &mut DrcReport) {
    let Some(outline) = input.outline else {
        return;
    };
    let required = input.edge_clearance();
    if outline.contours.is_empty() {
        return;
    }
    let extents = outline.extents();

    for item in input.items {
        if !item.kind.is_copper() {
            continue;
        }
        let bounds = item.aabb();
        if bounds.is_empty() || !extents.inflated(required).intersects(bounds) {
            continue;
        }

        let too_close = outline.contours.iter().enumerate().any(|(i, contour)| {
            item.shape.iter().any(|poly| {
                // Neither loop necessarily crosses the other. A trace can
                // be wholly in a cutout, or a pour can cover a whole cutout.
                if i > 0
                    && (poly.outer().points().first().is_some_and(|p| {
                        contour.contains_point(*p) == copperweft_geom::Containment::Inside
                    }) || contour.points().first().is_some_and(|p| {
                        poly.contains_point(*p) == copperweft_geom::Containment::Inside
                    }))
                {
                    return true;
                }
                std::iter::once(poly.outer())
                    .chain(poly.holes())
                    .any(|ring| {
                        if !ring.aabb().inflated(required).intersects(contour.aabb()) {
                            return false;
                        }
                        ring.edges().any(|copper| {
                            contour.edges().any(|edge| {
                                copper.violates_clearance(edge, required)
                                    || (i > 0 && required.is_zero() && copper.intersects(edge))
                            })
                        })
                    })
            })
        });

        if too_close {
            report.push(Violation {
                constraint: "edge_clearance",
                source: format!("fab '{}'", input.rules.fab.name),
                severity: Severity::Error,
                message: tr!(
                    "{item} is within {clearance} of the board edge",
                    item = item.reference,
                    clearance = required
                ),
                location: item.location(),
                layer: item.layers.first().copied(),
                items: vec![item.reference.clone(), ItemRef::BoardEdge],
            });
        }
    }
}

/// Whether an item has entered a forbidden area.
fn check_disallowed(input: &DrcInput<'_>, report: &mut DrcReport) {
    for item in input.items {
        let layer = item.layers.first().copied();
        if let Some(rule) = input
            .rules
            .disallowed(&item.context(), layer, input.layer_count)
        {
            report.push(Violation {
                constraint: "disallow",
                source: format!("rule '{}'", rule.name),
                severity: rule.severity,
                message: tr!(
                    "{item} cannot be placed here (rule '{rule}')",
                    item = item.reference,
                    rule = rule.name
                ),
                location: item.location(),
                layer,
                items: vec![item.reference.clone()],
            });
        }
    }
}

/// For each net, whether everything that must be routed is connected.
///
/// Items with [`ConnectivityOwnership::Manual`] are left out, because they are assumed
/// to have been connected with copper by a person.
fn check_connectivity(items: &[DrcItem], report: &mut DrcReport) {
    let mut by_net: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(net) = &item.net
            && item.kind.is_copper()
        {
            by_net.entry(net.as_str()).or_default().push(index);
        }
    }

    for (net, members) in by_net {
        // Only items whose connectivity ownership is Auto are ones that "should be connected"
        let required: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| items[i].connectivity.report_unconnected_as_error())
            .collect();
        if required.len() < 2 {
            continue;
        }

        let groups = connected_components(items, &members);
        // How many groups the required items are spread over
        let mut seen: BTreeMap<usize, usize> = BTreeMap::new();
        for &index in &required {
            *seen.entry(groups[&index]).or_default() += 1;
        }
        if seen.len() <= 1 {
            continue;
        }

        // Report everything outside the largest group as unconnected
        let biggest = seen
            .iter()
            .max_by_key(|&(_, count)| *count)
            .map(|(group, _)| *group)
            .unwrap_or_default();
        for &index in &required {
            if groups[&index] == biggest {
                continue;
            }
            let item = &items[index];
            report.push(Violation {
                constraint: "unconnected",
                source: format!("net '{net}'"),
                severity: Severity::Error,
                message: tr!(
                    "{item} is not connected to the other copper of net '{net}'",
                    item = item.reference,
                    net = net
                ),
                location: item.location(),
                layer: item.layers.first().copied(),
                items: vec![item.reference.clone()],
            });
        }
    }
}

/// Groups copper that overlaps into one cluster (union-find).
fn connected_components(items: &[DrcItem], members: &[usize]) -> BTreeMap<usize, usize> {
    let mut parent: BTreeMap<usize, usize> = members.iter().map(|&i| (i, i)).collect();

    fn find(parent: &mut BTreeMap<usize, usize>, node: usize) -> usize {
        let mut root = node;
        while parent[&root] != root {
            root = parent[&root];
        }
        // Path compression
        let mut current = node;
        while parent[&current] != root {
            let next = parent[&current];
            parent.insert(current, root);
            current = next;
        }
        root
    }

    // A plane may contain thousands of vertices. Scan it once per pass.
    let bounds: Vec<_> = members.iter().map(|&i| items[i].aabb()).collect();
    for (a_pos, &a) in members.iter().enumerate() {
        for (b_pos, &b) in members.iter().enumerate().skip(a_pos + 1) {
            if items[a].shares_layer(&items[b]).is_none() {
                continue;
            }
            // Copper that touches is considered connected.
            // The clearance test is "distance < required value", so it cannot be used with 0 (see the documentation of shapes_touch).
            if !bounds[a_pos].intersects(bounds[b_pos]) {
                continue;
            }
            if shapes_touch(&items[a].shape, &items[b].shape) {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                if ra != rb {
                    parent.insert(ra, rb);
                }
            }
        }
    }

    members.iter().map(|&i| (i, find(&mut parent, i))).collect()
}

/// Copper islands. **Item index → the index of the representative of its island**
/// (per net, copper that touches is grouped together).
///
/// This is how autorouting knows "what is already connected". Joining pads one by one
/// adds tracks even where a zone or an existing track already connects them, and blocks
/// the way for other signals.
pub fn islands(items: &[DrcItem]) -> BTreeMap<usize, usize> {
    let mut by_net: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(net) = &item.net
            && item.kind.is_copper()
        {
            by_net.entry(net.as_str()).or_default().push(index);
        }
    }
    by_net
        .values()
        .flat_map(|members| connected_components(items, members))
        .collect()
}

/// Counts (missing joins including manual copper, unconnected automatic items).
/// Uses the same islands as the ratsnest and connectivity check, without constructing
/// a spanning tree or formatting diagnostics for every trial edit.
pub fn connectivity_counts(items: &[DrcItem]) -> (usize, usize) {
    let mut nets = BTreeMap::<&str, BTreeMap<usize, usize>>::new();
    for (i, root) in islands(items) {
        if let Some(net) = items[i].net.as_deref() {
            *nets.entry(net).or_default().entry(root).or_default() +=
                usize::from(items[i].connectivity.report_unconnected_as_error());
        }
    }
    nets.values().fold((0, 0), |(joins, errors), groups| {
        (
            joins + groups.len().saturating_sub(1),
            errors + groups.values().sum::<usize>() - groups.values().max().copied().unwrap_or(0),
        )
    })
}

/// **Ratsnest** -- the thin lines that join what is not yet connected by copper.
///
/// # Why it is needed
///
/// DRC reports unconnected items as a count, but **a count does not say where they are**.
/// A person cannot get to work without seeing "how many more, and from where to where".
///
/// # What it joins
///
/// Per net, the copper is split into islands and **a tree that joins the islands by the
/// shortest lines** is built. Joining every pin to every other would draw lines even
/// where copper already connects them, and the result would be unreadable.
/// Once the islands become one, the lines of that net disappear -- **progress is visible as it is**.
///
/// **What the connectivity check would not report gets no line.** Items with
/// [`ConnectivityOwnership::Manual`] are left out as in `check_connectivity`: an island
/// counts only if it holds an item that must be connected. Otherwise the count of
/// unrouted connections would stay above zero on a board the check calls connected.
pub fn ratsnest(items: &[DrcItem]) -> Vec<(Point, Point)> {
    named_ratsnest(items)
        .into_iter()
        .map(|(_, a, b)| (a, b))
        .collect()
}

pub fn named_ratsnest(items: &[DrcItem]) -> Vec<(&str, Point, Point)> {
    lines_between_islands(items, false)
}

/// [`ratsnest`] over every island of copper, those a person connects by hand included.
///
/// **For judging whether copper may be removed or reshaped**: copper that reaches a
/// `Manual` item does connect it, and taking it away breaks something although no
/// check asks for that connection. What is shown and counted as unrouted is [`ratsnest`].
pub fn ratsnest_of_all_copper(items: &[DrcItem]) -> Vec<(Point, Point)> {
    lines_between_islands(items, true)
        .into_iter()
        .map(|(_, a, b)| (a, b))
        .collect()
}

fn lines_between_islands(items: &[DrcItem], by_hand_too: bool) -> Vec<(&str, Point, Point)> {
    let mut by_net: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(net) = &item.net
            && item.kind.is_copper()
        {
            by_net.entry(net.as_str()).or_default().push(index);
        }
    }

    let mut lines = Vec::new();
    for (name, members) in by_net {
        // Only items whose connectivity ownership is Auto are ones that "should be connected"
        let required: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| by_hand_too || items[i].connectivity.report_unconnected_as_error())
            .collect();
        if required.len() < 2 {
            continue;
        }
        let groups = connected_components(items, &members);
        // The representative point of each island. Any point in the island will do, but pick **the same point from the same input**.
        let wanted: BTreeSet<usize> = required.iter().map(|index| groups[index]).collect();
        let mut islands: BTreeMap<usize, Point> = BTreeMap::new();
        for &index in &members {
            let root = groups[&index];
            if wanted.contains(&root) {
                islands
                    .entry(root)
                    .or_insert_with(|| items[index].location());
            }
        }
        if islands.len() < 2 {
            continue;
        }

        // Minimum spanning tree (Prim's algorithm). A net has a few to a few dozen islands, so the naive form is enough.
        let points: Vec<Point> = islands.values().copied().collect();
        let mut joined = vec![false; points.len()];
        joined[0] = true;
        for _ in 1..points.len() {
            let mut best: Option<(Nm, usize, usize)> = None;
            for (from, inside) in joined.iter().enumerate() {
                if !inside {
                    continue;
                }
                for (to, outside) in joined.iter().enumerate() {
                    if *outside {
                        continue;
                    }
                    let distance = points[from].distance(points[to]);
                    if best.is_none_or(|(shortest, _, _)| distance < shortest) {
                        best = Some((distance, from, to));
                    }
                }
            }
            let Some((_, from, to)) = best else { break };
            joined[to] = true;
            lines.push((name, points[from], points[to]));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::{Contour, Polygon};
    use copperweft_rules::{
        Bounds, Constraint, DEFAULT_CLASS, FabProfile, ItemKind, NetClass, Rule, parse_condition,
    };
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn square(x0: &str, y0: &str, x1: &str, y1: &str) -> Polygon {
        Polygon::new(Contour::from_aabb(Aabb::from_corners(p(x0, y0), p(x1, y1))))
    }

    fn rules() -> RuleSet {
        let mut set = RuleSet::new().with_fab(FabProfile::jlcpcb());
        set.net_classes.add(
            NetClass::new(DEFAULT_CLASS)
                .with_clearance(mm("0.13").unwrap())
                .with_track_width(mm("0.15").unwrap())
                .with_via(mm("0.45").unwrap(), mm("0.2").unwrap()),
        );
        set.net_classes.add(
            NetClass::new("RF_50R")
                .with_clearance(mm("0.3").unwrap())
                .with_track_width(mm("0.3").unwrap()),
        );
        set
    }

    fn track(id: u64, shape: Polygon, net: &str) -> DrcItem {
        DrcItem::new(ItemRef::Track(id), ItemKind::Track, vec![CopperLayer(0)])
            .with_shape(vec![shape])
            .with_net(net, DEFAULT_CLASS)
            .with_width(mm("0.15").unwrap())
    }

    #[test]
    fn project_gap_comparison_preserves_strict_checks_and_shorts() {
        let rules = rules();
        for (start, expected) in [("1.1295", 0), ("1.129499", 1), ("1", 1)] {
            let items = [
                track(1, square("0", "0", "1", "1"), "A"),
                track(2, square(start, "0", "2", "1"), "B"),
            ];
            let input = DrcInput::new(&items, &rules, 2);
            let counts = comparison_error_counts(
                &input,
                &["clearance"],
                Some(ClearanceComparison {
                    tolerance: Nm::new(500),
                    hole_gap: None,
                    board_minimum: Nm::ZERO,
                }),
            );
            assert_eq!(
                counts.get("clearance").copied().unwrap_or_default(),
                expected
            );
            assert_eq!(check(&input).errors().count(), 1);
        }
    }

    #[test]
    fn project_local_gaps_override_classes_but_not_board_minima() {
        let rules = rules();
        let mut a = track(1, square("0", "0", "1", "1"), "A");
        let mut b = track(2, square("1.12", "0", "2", "1"), "B");
        for item in [&mut a, &mut b] {
            item.kind = ItemKind::Pad;
            item.local_clearance = Some(mm("0.1").unwrap());
        }
        let items = [a, b];
        let input = DrcInput::new(&items, &rules, 2);
        for (minimum, n) in [("0.11", 0), ("0.125", 1)] {
            let counts = comparison_error_counts(
                &input,
                &["clearance"],
                Some(ClearanceComparison {
                    tolerance: Nm::new(500),
                    hole_gap: None,
                    board_minimum: mm(minimum).unwrap(),
                }),
            );
            assert_eq!(counts.get("clearance").copied().unwrap_or_default(), n);
        }
        assert_eq!(check(&input).errors().count(), 1);
    }

    #[test]
    fn bare_hole_gap_does_not_relax_a_plated_pad() {
        let mut pad = track(1, square("-0.1", "-0.1", "0.1", "0.1"), "A");
        pad.kind = ItemKind::Pad;
        pad.hole = Some(Hole {
            axis: None,
            at: p("0", "0"),
            diameter: mm("0.3").unwrap(),
            plated: false,
        });
        let other = track(2, square("0.2", "0", "1", "1"), "B");
        let compare = ClearanceComparison {
            tolerance: Nm::new(500),
            hole_gap: Some(mm("0.02").unwrap()),
            board_minimum: Nm::ZERO,
        };
        assert_eq!(
            compare.limit(&pad, &other, mm("0.2").unwrap()).as_nm(),
            19500
        );
        pad.hole.as_mut().unwrap().plated = true;
        assert_eq!(
            compare.limit(&pad, &other, mm("0.2").unwrap()).as_nm(),
            199500
        );
    }

    #[test]
    fn a_clean_board_reports_nothing() {
        let items = vec![
            track(1, square("0", "0", "1", "1"), "A"),
            track(2, square("2", "0", "3", "1"), "B"),
        ];
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4));
        assert!(report.is_clean(), "{:?}", report.violations);
        assert_eq!(report.checked_items, 2);
    }

    #[test]
    fn copper_that_is_too_close_is_reported() {
        let items = vec![
            track(1, square("0", "0", "1", "1"), "A"),
            // Gap 0.1mm < 0.13mm
            track(2, square("1.1", "0", "2", "1"), "B"),
        ];
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4));
        assert_eq!(report.violations.len(), 1);
        assert_eq!(report.violations[0].constraint, "clearance");
        assert!(report.violations[0].message.contains("track#1"));
        assert!(report.violations[0].message.contains("track#2"));
    }

    #[test]
    fn the_same_net_is_allowed_to_touch() {
        let items = vec![
            track(1, square("0", "0", "1", "1"), "GND"),
            track(2, square("0.5", "0", "2", "1"), "GND"),
        ];
        let rules = rules();
        assert!(check(&DrcInput::new(&items, &rules, 4)).is_clean());
    }

    #[test]
    fn different_layers_do_not_interact() {
        let a = track(1, square("0", "0", "1", "1"), "A");
        let mut b = track(2, square("0", "0", "1", "1"), "B");
        b.layers = vec![CopperLayer(1)];
        let items = vec![a, b];
        let rules = rules();
        assert!(check(&DrcInput::new(&items, &rules, 4)).is_clean());
    }

    /// ★ A rule built from roles becomes a DRC violation as it is.
    ///
    /// The switch node and the sense line both meet the default class (0.13mm), yet
    /// **as a pair of roles they need 0.5mm**. This rule could not be written with classes alone.
    #[test]
    fn a_role_pair_rule_turns_into_a_real_violation() {
        use copperweft_model::{Net, NetRole, Netlist};
        use copperweft_rules::RolePolicy;

        let mut netlist = Netlist::new();
        netlist.add(Net::new("LX").with_role(NetRole::PowerSwitchNode));
        netlist.add(Net::new("SENSE").with_role(NetRole::AnalogSense));

        let mut with_roles = rules();
        RolePolicy::default().apply(&mut with_roles, &netlist);

        // Gap 0.3mm. Passes with the default class, but is not enough for the pair of roles.
        let switch = DrcItem::new(ItemRef::Track(1), ItemKind::Track, vec![CopperLayer(0)])
            .with_shape(vec![square("0", "0", "1", "1")])
            .on_net("LX")
            .with_role(NetRole::PowerSwitchNode)
            .with_width(mm("0.4").unwrap());
        let sense = DrcItem::new(ItemRef::Track(2), ItemKind::Track, vec![CopperLayer(0)])
            .with_shape(vec![square("1.3", "0", "2", "1")])
            .on_net("SENSE")
            .with_role(NetRole::AnalogSense)
            .with_width(mm("0.15").unwrap());
        let items = vec![switch, sense];

        let report = check(&DrcInput::new(&items, &with_roles, 4));
        let violation = report
            .violations
            .iter()
            .find(|v| v.constraint == "clearance")
            .expect("the pair of roles should be a violation");
        assert!(
            violation.source.contains("role:sep:power_switch_node"),
            "{}",
            violation.source
        );

        // The same copper passes when seen with a rule set that "does not know the roles"
        assert!(
            check(&DrcInput::new(&items, &rules(), 4)).is_clean(),
            "without roles only 0.13mm can be required"
        );
    }

    /// ★ Copper of another role cannot enter an area reserved by a role.
    #[test]
    fn the_antenna_area_reservation_rejects_ordinary_copper() {
        use copperweft_model::{Net, NetRole, Netlist};
        use copperweft_rules::RolePolicy;

        let mut netlist = Netlist::new();
        netlist.add(Net::new("RF").with_role(NetRole::Rf));
        netlist.add(Net::new("GND").with_role(NetRole::Ground));

        let mut with_roles = rules();
        RolePolicy::default().apply(&mut with_roles, &netlist);

        // A GND zone (inner layer) that fell inside the antenna area
        let mut pour = DrcItem::new(ItemRef::Zone(1), ItemKind::Zone, vec![CopperLayer(1)])
            .with_shape(vec![square("0", "0", "1", "1")])
            .on_net("GND")
            .with_role(NetRole::Ground);
        pour.inside_areas.push("ANTENNA_KEEPOUT".into());
        pour.intersecting_areas.push("ANTENNA_KEEPOUT".into());

        let items = vec![pour];
        let report = check(&DrcInput::new(&items, &with_roles, 4));
        let violation = report
            .violations
            .iter()
            .find(|v| v.constraint == "disallow")
            .expect("copper in the antenna area should be stopped");
        assert!(
            violation.source.contains("role:area:ANTENNA_KEEPOUT"),
            "{}",
            violation.source
        );
    }

    #[test]
    fn pad_clearance_extends_the_search_margin() {
        let mut a = track(1, square("0", "0", "1", "1"), "SIG");
        a.local_clearance = Some(mm("0.8").unwrap());
        let b = track(2, square("1.7", "0", "2", "1"), "GND");
        let items = [a, b];
        let rules = rules();
        let input = DrcInput::new(&items, &rules, 2);
        assert!(max_clearance(&input) >= mm("0.8").unwrap());
        assert!(
            check(&input)
                .violations
                .iter()
                .any(|v| v.constraint == "clearance")
        );
    }

    #[test]
    fn the_stricter_net_class_sets_the_required_clearance() {
        let mut rf = track(1, square("0", "0", "1", "1"), "RF");
        rf.net_class = Some("RF_50R".into());
        rf.width = Some(mm("0.3").unwrap());
        // Gap 0.2mm. Meets Default (0.13) but not RF_50R (0.3).
        let other = track(2, square("1.2", "0", "2", "1"), "SIG");
        let items = vec![rf, other];
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4));
        assert_eq!(report.violations.len(), 1);
        assert!(
            report.violations[0].source.contains("RF_50R"),
            "{}",
            report.violations[0].source
        );
    }

    #[test]
    fn a_rule_can_relax_the_clearance_locally() {
        let mut set = rules();
        // A fab that makes such a gap: a rule relaxes the class, never the fab
        set.fab.min_clearance = mm("0.09").unwrap();
        set.rules.insert(
            0,
            Rule::new(
                "under_bga",
                Constraint::Clearance(Bounds::min(mm("0.09").unwrap())),
            )
            .when(parse_condition("A.enclosedByArea('U1_COURTYARD')").expect("condition")),
        );

        let mut a = track(1, square("0", "0", "1", "1"), "A");
        a.enclosing_areas.push("U1_COURTYARD".into());
        a.inside_areas.push("U1_COURTYARD".into());
        let b = track(2, square("1.1", "0", "2", "1"), "B");
        let items = vec![a, b];
        let report = check(&DrcInput::new(&items, &set, 4));
        assert!(report.is_clean(), "{:?}", report.violations);
    }

    #[test]
    fn a_narrow_track_is_reported() {
        // Below the class (0.15mm), above what the fab can make (0.127mm)
        let thin = track(1, square("0", "0", "1", "1"), "A").with_width(mm("0.14").unwrap());
        let items = vec![thin];
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4));
        assert_eq!(report.violations.len(), 1);
        assert_eq!(report.violations[0].constraint, "track_width");
    }

    /// **A pair that may be joined is not called a short.** The shorting stub of an
    /// inverted-F antenna makes ANT and GND touch on purpose. Every other pair is as before.
    #[test]
    fn a_net_tie_is_not_a_short() {
        let items = vec![
            track(1, square("0", "0", "1", "1"), "ANT"),
            track(2, square("0.5", "0", "2", "1"), "GND"),
            track(3, square("1.5", "0", "3", "1"), "VDD"),
        ];
        let mut set = rules();
        let shorts = |set: &RuleSet| {
            check(&DrcInput::new(&items, set, 4))
                .violations
                .iter()
                .filter(|v| v.constraint == "clearance")
                .count()
        };
        assert_eq!(
            shorts(&set),
            2,
            "without the tie both places are violations"
        );
        set.net_ties
            .push(copperweft_rules::NetTie::new("GND", "ANT"));
        assert_eq!(shorts(&set), 1, "GND and VDD are not tied");
    }

    fn part_pad(component: &str, name: &str, net: &str, shape: Polygon) -> DrcItem {
        DrcItem::new(
            ItemRef::Pad {
                component: component.into(),
                pad: name.into(),
            },
            ItemKind::Pad,
            vec![CopperLayer(0)],
        )
        .with_shape(vec![shape])
        .with_net(net, "RF_50R")
        .with_component(component)
    }

    /// **Between pads of the same component, the component's shape decides the gap.** The
    /// person routing cannot change it. Measured against the net class clearance (0.3mm
    /// for RF and the like), a 0.5mm pitch QFN would be a violation by its very shape.
    /// Only the fabrication minimum must still be kept.
    #[test]
    fn pads_of_one_part_are_held_to_the_fab_limit_only() {
        let clearance = |items: &[DrcItem]| {
            let set = rules();
            check(&DrcInput::new(items, &set, 4))
                .violations
                .iter()
                .filter(|v| v.constraint == "clearance")
                .count()
        };
        // Gap 0.15mm (RF_50R asks for 0.3mm)
        let same = vec![
            part_pad("U1", "1", "A", square("0", "0", "0.25", "1")),
            part_pad("U1", "2", "B", square("0.4", "0", "0.65", "1")),
        ];
        assert_eq!(
            clearance(&same),
            0,
            "pins of the same component became a violation"
        );
        let apart = vec![
            part_pad("U1", "1", "A", square("0", "0", "0.25", "1")),
            part_pad("U2", "1", "B", square("0.4", "0", "0.65", "1")),
        ];
        assert_eq!(clearance(&apart), 1, "different components are as before");
        // A gap of 0.05mm cannot be fabricated
        let too_close = vec![
            part_pad("U1", "1", "A", square("0", "0", "0.25", "1")),
            part_pad("U1", "2", "B", square("0.3", "0", "0.55", "1")),
        ];
        assert_eq!(
            clearance(&too_close),
            1,
            "went below the fabrication minimum"
        );
    }

    /// **Two pads with the same number on one component are one pin**: the two faces
    /// of an edge-clip contact, the halves of a split land. With no net on the pin
    /// nothing says they are the same copper, and they must still not be reported
    /// against each other. Its neighbour pin is as before.
    #[test]
    fn pads_of_one_pin_are_not_measured_against_each_other() {
        let bare = |name: &str, shape: Polygon| {
            let mut pad = part_pad("J1", name, "X", shape);
            pad.net = None;
            pad.net_class = None;
            pad
        };
        let found = |items: &[DrcItem]| -> Vec<String> {
            let set = rules();
            check(&DrcInput::new(items, &set, 4))
                .violations
                .iter()
                .map(|v| format!("{}: {}", v.constraint, v.message))
                .collect()
        };
        // The two lands of pin 2 touch
        let one_pin = vec![
            bare("2", square("0", "0", "0.5", "1")),
            bare("2", square("0.5", "0", "1", "1")),
        ];
        assert_eq!(found(&one_pin), [""; 0], "one pin against itself");
        // Pin 3 is 0.05mm from pin 2: that is still a gap the fab cannot make
        let two_pins = vec![
            bare("2", square("0", "0", "0.5", "1")),
            bare("3", square("0.55", "0", "1", "1")),
        ];
        assert_eq!(found(&two_pins).len(), 1, "{:?}", found(&two_pins));
        // The same number on another component is another pin
        let two_parts = vec![bare("2", square("0", "0", "0.5", "1")), {
            let mut other = bare("2", square("0.55", "0", "1", "1"));
            other.reference = ItemRef::Pad {
                component: "J2".into(),
                pad: "2".into(),
            };
            other.component = Some("J2".into());
            other
        }];
        assert_eq!(found(&two_parts).len(), 1, "{:?}", found(&two_parts));
    }

    /// **Copper on no net that touches is one conductor**: a track begun on bare
    /// board is not reported against the via dropped on it. Apart but too close it
    /// is still said, and so is touching copper that has a net.
    #[test]
    fn joined_copper_with_no_net_is_not_measured_against_itself() {
        let bare = |id: u64, shape: Polygon| {
            let mut item = track(id, shape, "X");
            item.net = None;
            item.net_class = None;
            item
        };
        let found = |items: &[DrcItem]| -> usize {
            let set = rules();
            check(&DrcInput::new(items, &set, 4)).violations.len()
        };
        let joined = vec![
            bare(1, square("0", "0", "1", "1")),
            bare(2, square("0.5", "0", "2", "1")),
        ];
        assert_eq!(found(&joined), 0, "one conductor against itself");
        let apart = vec![
            bare(1, square("0", "0", "1", "1")),
            bare(2, square("1.05", "0", "2", "1")),
        ];
        assert_eq!(found(&apart), 1, "a gap of 0.05mm");
        let onto_a_net = vec![
            bare(1, square("0", "0", "1", "1")),
            track(2, square("0.5", "0", "2", "1"), "A"),
        ];
        assert_eq!(found(&onto_a_net), 1, "bare copper across a net");
    }

    /// **Copper placed in a board keepout is a violation.** Outside it, nothing is said.
    /// If DRC did not look at the forbidden areas drawn in the window, copper under the
    /// antenna would pass.
    #[test]
    fn copper_inside_a_board_keepout_is_reported() {
        use copperweft_model::{Board, Keepout, Track, Zone};
        let mut board = Board::new();
        board.keepouts.insert(Keepout::antenna(
            "ANT",
            Contour::from_aabb(Aabb::from_corners(p("0", "24"), p("30", "30"))),
        ));
        let keepouts = |board: &Board| {
            let items = items(board, &board.netlist, &BoardItems::default());
            let set = rules();
            check(&DrcInput::new(&items, &set, 4))
                .violations
                .iter()
                .filter(|v| v.constraint == "keepout")
                .count()
        };
        board.tracks.insert(Track::segment(
            p("5", "10"),
            p("10", "10"),
            mm("0.2").unwrap(),
            CopperLayer(1),
        ));
        assert_eq!(
            keepouts(&board),
            0,
            "copper outside was made a violation too"
        );

        board.tracks.insert(Track::segment(
            p("5", "26"),
            p("10", "26"),
            mm("0.2").unwrap(),
            CopperLayer(2),
        ));
        assert_eq!(
            keepouts(&board),
            1,
            "missed the intrusion on an inner layer"
        );

        let mut zone = Zone::new(
            Contour::from_aabb(Aabb::from_corners(p("0", "20"), p("30", "28"))),
            vec![CopperLayer(0)],
            mm("0.2").unwrap(),
            mm("0.2").unwrap(),
        );
        zone.filled = Some(vec![square("1", "21", "29", "27")]);
        board.zones.insert(zone);
        assert_eq!(keepouts(&board), 2, "missed the intrusion of a zone");
    }

    /// ★ A keepout's "let only this class through" works on **the class the rules assign to the net**.
    ///
    /// Copper built from the board carries only a net name. Back when only the item's
    /// class was looked at, writing "only the GND antenna copper may be placed here"
    /// still made the antenna itself a violation.
    #[test]
    fn a_keepout_lets_through_the_class_assigned_to_the_net() {
        use copperweft_model::{Board, Keepout, KeepoutRules, KeepoutScope, Net, Track};
        let mut board = Board::new();
        let gnd = board.netlist.add(Net::new("GND"));
        let other = board.netlist.add(Net::new("SIG"));
        board.keepouts.insert(
            Keepout::new(
                Contour::from_aabb(Aabb::from_corners(p("0", "24"), p("30", "30"))),
                KeepoutScope::AllLayers,
                KeepoutRules::COPPER_FREE,
            )
            .allowing("Ground"),
        );
        for (net, y) in [(gnd, "26"), (other, "28")] {
            board.tracks.insert(
                Track::segment(p("5", y), p("10", y), mm("0.2").unwrap(), CopperLayer(0))
                    .with_net(net),
            );
        }
        let mut set = rules();
        set.net_classes.add(NetClass::new("Ground"));
        set.net_classes.assign("GND", "Ground");
        let items = items(&board, &board.netlist, &BoardItems::default());
        let inside: Vec<String> = check(&DrcInput::new(&items, &set, 4))
            .violations
            .iter()
            .filter(|v| v.constraint == "keepout")
            .map(|v| v.message.clone())
            .collect();
        assert_eq!(inside.len(), 1, "{inside:?}");
    }

    fn pad(net: &str, shape: Polygon) -> DrcItem {
        DrcItem::new(
            ItemRef::Pad {
                component: "U1".into(),
                pad: "1".into(),
            },
            ItemKind::Pad,
            vec![CopperLayer(0)],
        )
        .with_shape(vec![shape])
        .with_net(net, DEFAULT_CLASS)
    }

    #[test]
    fn identical_shared_land_has_one_aperture() {
        let mut a = pad("GND", square("0", "0", "1", "1")).with_component("U1");
        a.mask_expansion = Some(Nm::ZERO);
        let mut b = a.clone();
        b.reference = ItemRef::Pad {
            component: "U1".into(),
            pad: "2".into(),
        };
        let mut set = rules();
        set.fab = copperweft_rules::JlcDensity::Dense.profile();
        let bridge = |b: DrcItem| {
            check(&DrcInput::new(&[a.clone(), b], &set, 4))
                .violations
                .iter()
                .any(|v| v.constraint == "mask_bridge")
        };
        assert!(!bridge(b.clone()));
        b.shape = vec![square("1.05", "0", "2", "1")];
        assert!(bridge(b));
    }
    #[test]
    fn jlc_measures_from_slot_ends() {
        let mut set = rules();
        set.fab = copperweft_rules::JlcDensity::Dense.profile();
        let slot = pad("B", square("-0.9", "-0.5", "0.9", "0.5")).with_hole(Hole {
            at: p("0", "0"),
            axis: Some(copperweft_geom::Segment::new(p("-0.4", "0"), p("0.4", "0"))),
            diameter: mm("0.8").unwrap(),
            plated: true,
        });
        let track = narrow(&[p("1.1", "-1"), p("1.1", "1")], "0.2");
        let other = pad("C", square("1.1", "-0.3", "1.7", "0.3")).with_hole(Hole {
            at: p("1.4", "0"),
            axis: None,
            diameter: mm("0.4").unwrap(),
            plated: true,
        });
        let items = [slot, track, other];
        let report = check(&DrcInput::new(&items, &set, 4));
        for rule in ["pad_hole_track", "pad_hole_spacing"] {
            assert!(
                report.violations.iter().any(|v| v.constraint == rule),
                "{rule}"
            );
        }
    }
    #[test]
    fn jlc_distinguishes_mask_and_copper_gaps() {
        let mut a = pad("A", square("0", "0", "1", "1"));
        a.mask_expansion = Some(Nm::new(50000));
        let t = track(1, square("1.13", "0", "2", "1"), "B");
        let mut set = rules();
        let run = |a: DrcItem, r: &RuleSet| {
            check(&DrcInput::new(&[a, t.clone()], r, 4))
                .violations
                .iter()
                .any(|v| v.constraint == "mask_track")
        };
        assert!(!run(a.clone(), &set));
        set.fab = copperweft_rules::JlcDensity::Dense.profile();
        assert!(run(a.clone(), &set));
        a.mask_expansion = Some(Nm::ZERO);
        assert!(!run(a, &set));
    }
    fn narrow(path: &[Point], width: &str) -> DrcItem {
        let width = mm(width).unwrap();
        DrcItem::new(ItemRef::Track(9), ItemKind::Track, vec![CopperLayer(0)])
            .with_shape(copperweft_geom::stroke_open(
                path,
                width,
                copperweft_geom::CapStyle::Round,
            ))
            .with_path(path.to_vec())
            .with_net("A", DEFAULT_CLASS)
            .with_width(width)
    }

    fn width_violations(items: &[DrcItem]) -> usize {
        let rules = rules();
        check(&DrcInput::new(items, &rules, 4))
            .violations
            .iter()
            .filter(|v| v.constraint == "track_width")
            .count()
    }

    /// **Only the short stretch coming out of a fine-pitch pad may be narrow (a neck-down).**
    /// Routing a 0.5mm pitch QFN at 0.2mm is only possible by narrowing the escape.
    #[test]
    fn a_short_neck_down_out_of_a_pad_is_allowed() {
        let items = vec![
            pad("A", square("-0.2", "-0.1", "0.2", "0.1")),
            narrow(&[p("0", "0"), p("1", "0")], "0.13"),
        ];
        assert_eq!(width_violations(&items), 0);
    }

    /// If it is too long, it is no longer an escape.
    #[test]
    fn a_long_narrow_track_is_still_reported() {
        let items = vec![
            pad("A", square("-0.2", "-0.1", "0.2", "0.1")),
            narrow(&[p("0", "0"), p("5", "0")], "0.13"),
        ];
        assert_eq!(width_violations(&items), 1);
    }

    /// Not allowed when it comes out of a pad of another net either. Nor may it go below the fabrication minimum.
    #[test]
    fn a_neck_down_needs_its_own_pad_and_the_fab_minimum() {
        let other = vec![
            pad("B", square("-0.2", "-0.1", "0.2", "0.1")),
            narrow(&[p("0", "0"), p("1", "0")], "0.13"),
        ];
        assert_eq!(width_violations(&other), 1, "a pad of another net");
        let too_thin = vec![
            pad("A", square("-0.2", "-0.1", "0.2", "0.1")),
            narrow(&[p("0", "0"), p("1", "0")], "0.05"),
        ];
        // **Below the fabrication minimum it is the fab's finding**, said once
        let rules = rules();
        let report = check(&DrcInput::new(&too_thin, &rules, 4));
        let found: Vec<&str> = report.violations.iter().map(|v| v.constraint).collect();
        assert_eq!(found, ["fab_track_width"], "{:?}", report.violations);
        assert_eq!(report.violations[0].severity, Severity::Error);
    }

    #[test]
    fn a_thin_annular_ring_is_reported() {
        let via = DrcItem::new(ItemRef::Via(1), ItemKind::Via, vec![CopperLayer(0)])
            .with_shape(vec![square("0", "0", "0.4", "0.4")])
            .with_net("A", DEFAULT_CLASS)
            .with_width(mm("0.4").unwrap())
            .with_hole(Hole {
                axis: None,
                at: p("0.2", "0.2"),
                diameter: mm("0.3").unwrap(),
                plated: true,
            });
        let items = vec![via];
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4));
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.constraint == "annular_width"),
            "{:?}",
            report.violations
        );
    }

    #[test]
    fn microvia_land_uses_the_process_ring_only_for_approved_drills() {
        let mut rules = rules();
        rules.fab.min_annular_ring = mm("0.10").unwrap();
        rules.fab.microvia_drill = Some(mm("0.1").unwrap());
        rules.fab.auto_via_spans = vec![[1, 2]];
        let violations = |land: &str, layers: Vec<CopperLayer>| {
            let item = DrcItem::new(ItemRef::Via(1), ItemKind::Via, layers)
                .with_shape(vec![square("0", "0", land, land)])
                .with_width(mm(land).unwrap())
                .with_hole(Hole {
                    axis: None,
                    at: Point::new(mm("0.15").unwrap(), mm("0.15").unwrap()),
                    diameter: mm("0.10").unwrap(),
                    plated: true,
                });
            check(&DrcInput::new(&[item], &rules, 4))
                .violations
                .iter()
                .map(|v| v.constraint)
                .collect::<Vec<_>>()
        };
        let top = vec![CopperLayer(0), CopperLayer(1)];
        assert!(!violations("0.30", top.clone()).contains(&"via_diameter"));
        assert!(violations("0.29", top).contains(&"annular_width"));
        assert!(violations("0.30", vec![CopperLayer(2), CopperLayer(3)]).contains(&"via_diameter"));
    }

    #[test]
    fn only_approved_blind_microvias_get_the_smaller_drill() {
        let mut rules = rules();
        rules.fab.microvia_drill = Some(mm("0.1").unwrap());
        rules.fab.auto_via_spans = vec![[1, 2], [2, 3]];
        rules.fab.approved_via_spans = vec![[3, 4]];
        let undersize = |layers: &[u8], diameter: &str, count| {
            let item = DrcItem::new(
                ItemRef::Via(1),
                ItemKind::Via,
                layers.iter().copied().map(CopperLayer).collect(),
            )
            .with_shape(vec![square("0", "0", "0.4", "0.4")])
            .with_hole(Hole {
                axis: None,
                at: Point::new(mm("0.2").unwrap(), mm("0.2").unwrap()),
                diameter: mm(diameter).unwrap(),
                plated: true,
            });
            check(&DrcInput::new(&[item], &rules, count))
                .violations
                .iter()
                .any(|v| v.constraint == "hole_size")
        };
        assert!(!undersize(&[0, 1], "0.1", 4));
        assert!(!undersize(&[3, 2], "0.1", 4));
        assert!(undersize(&[0, 1], "0.1", 2));
        assert!(undersize(&[0, 1], "0.09", 4));
        assert!(undersize(&[0, 1, 2, 3], "0.1", 4));
        assert!(undersize(&[1, 2], "0.1", 4));
        assert!(undersize(&[4, 5], "0.1", 6));
    }

    #[test]
    fn holes_that_are_too_close_are_reported() {
        let hole = |id: u64, x: &str| {
            DrcItem::new(ItemRef::Via(id), ItemKind::Via, vec![CopperLayer(0)])
                .with_shape(vec![square(x, "0", "0.45", "0.45")])
                .with_net("A", DEFAULT_CLASS)
                .with_width(mm("0.45").unwrap())
                .with_hole(Hole {
                    axis: None,
                    at: Point::new(mm(x).unwrap(), mm("0.2").unwrap()),
                    diameter: mm("0.2").unwrap(),
                    plated: true,
                })
        };
        // 0.3mm centre to centre, 0.1mm edge to edge. The JLCPCB minimum is 0.5mm.
        let items = vec![hole(1, "0"), hole(2, "0.3")];
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4));
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.constraint == "hole_to_hole"),
            "{:?}",
            report.violations
        );
    }

    #[test]
    fn copper_wholly_inside_a_cutout_and_copper_covering_it_are_reported() {
        let outline = BoardOutline::new(vec![
            square("0", "0", "50", "50").outer().clone(),
            square("15", "15", "35", "35").outer().clone(),
        ]);
        for shape in [
            square("22", "22", "25", "25"),
            square("10", "10", "40", "40"),
        ] {
            let items = [track(1, shape, "A")];
            let report = check(&DrcInput::new(&items, &rules(), 4).with_outline(&outline));
            assert!(
                report
                    .violations
                    .iter()
                    .any(|v| v.constraint == "edge_clearance")
            );
        }
    }

    #[test]
    fn copper_too_close_to_the_board_edge_is_reported() {
        let outline = BoardOutline::new(vec![Contour::from_aabb(Aabb::from_corners(
            p("0", "0"),
            p("10", "10"),
        ))]);
        // 0.1mm from the edge. The JLCPCB minimum is 0.2mm.
        let items = vec![track(1, square("0.1", "5", "1", "6"), "A")];
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4).with_outline(&outline));
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.constraint == "edge_clearance"),
            "{:?}",
            report.violations
        );
    }

    #[test]
    fn copper_well_inside_the_board_is_fine() {
        let outline = BoardOutline::new(vec![Contour::from_aabb(Aabb::from_corners(
            p("0", "0"),
            p("10", "10"),
        ))]);
        let items = vec![track(1, square("5", "5", "6", "6"), "A")];
        let rules = rules();
        assert!(check(&DrcInput::new(&items, &rules, 4).with_outline(&outline)).is_clean());
    }

    /// ★ Whether the rule forbidding the antenna area works as DRC.
    #[test]
    fn copper_inside_the_antenna_keepout_is_reported() {
        let mut set = rules();
        set.add_rule(
            Rule::new(
                "no_copper_under_antenna",
                Constraint::Disallow {
                    items: vec![ItemKind::Track, ItemKind::Via, ItemKind::Zone],
                },
            )
            .when(
                parse_condition("A.insideArea('ANTENNA_KEEPOUT') && A.NetClass != 'RF_50R'")
                    .expect("condition"),
            ),
        );

        let mut intruder = track(1, square("-10", "0", "-9", "1"), "SIG");
        intruder.inside_areas.push("ANTENNA_KEEPOUT".into());
        let mut feed = track(2, square("-10", "5", "-9", "6"), "RF");
        feed.net_class = Some("RF_50R".into());
        feed.width = Some(mm("0.3").unwrap());
        feed.inside_areas.push("ANTENNA_KEEPOUT".into());

        let items = vec![intruder, feed];
        let report = check(&DrcInput::new(&items, &set, 4));
        let disallowed: Vec<_> = report
            .violations
            .iter()
            .filter(|v| v.constraint == "disallow")
            .collect();
        assert_eq!(
            disallowed.len(),
            1,
            "the RF feed line must not be reported too"
        );
        assert!(disallowed[0].message.contains("track#1"));
    }

    #[test]
    fn a_split_net_is_reported_as_unconnected() {
        let items = vec![
            track(1, square("0", "0", "1", "1"), "GND"),
            track(2, square("0.5", "0", "2", "1"), "GND"),
            // Far away
            track(3, square("50", "0", "51", "1"), "GND"),
        ];
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4));
        let unconnected: Vec<_> = report
            .violations
            .iter()
            .filter(|v| v.constraint == "unconnected")
            .collect();
        assert_eq!(unconnected.len(), 1);
        assert!(unconnected[0].message.contains("track#3"));
    }

    /// ★ The connectivity check on its own says what the whole check says about
    /// connectivity, and can be asked about one net at a time.
    #[test]
    fn the_connectivity_check_alone_agrees_with_the_whole_check() {
        let items = vec![
            track(1, square("0", "0", "1", "1"), "GND"),
            track(2, square("0.5", "0", "2", "1"), "GND"),
            track(3, square("50", "0", "51", "1"), "GND"),
            track(4, square("0", "10", "1", "11"), "VDD"),
            track(5, square("30", "10", "31", "11"), "VDD"),
        ];
        let rules = rules();
        let whole: Vec<String> = check(&DrcInput::new(&items, &rules, 4))
            .violations
            .into_iter()
            .filter(|v| v.constraint == "unconnected")
            .map(|v| v.message)
            .collect();
        let alone: Vec<String> = unconnected(&items).into_iter().map(|v| v.message).collect();
        assert_eq!(alone.len(), 2);
        assert_eq!(
            alone.iter().collect::<std::collections::BTreeSet<_>>(),
            whole.iter().collect::<std::collections::BTreeSet<_>>()
        );
        // One net at a time: the other net's break is not this net's
        let gnd: Vec<DrcItem> = items
            .iter()
            .filter(|item| item.net.as_deref() == Some("GND"))
            .cloned()
            .collect();
        let of_gnd = unconnected(&gnd);
        assert_eq!(of_gnd.len(), 1);
        assert!(of_gnd[0].message.contains("track#3"));
    }

    #[test]
    fn a_fully_connected_net_is_clean() {
        let items = vec![
            track(1, square("0", "0", "1", "1"), "GND"),
            track(2, square("0.5", "0", "2", "1"), "GND"),
            track(3, square("1.5", "0", "3", "1"), "GND"),
        ];
        let rules = rules();
        assert!(check(&DrcInput::new(&items, &rules, 4)).is_clean());
    }

    /// ★ Reproduces DESIGN.md, "The antenna that is not in the netlist". An item connected by hand is not reported as unconnected.
    #[test]
    fn manually_connected_copper_is_not_reported_as_unconnected() {
        let mut antenna = track(3, square("50", "0", "51", "1"), "GND");
        antenna.connectivity = ConnectivityOwnership::Manual;
        antenna.reference = ItemRef::Pad {
            component: "J1".into(),
            pad: "FEED".into(),
        };

        let items = vec![
            track(1, square("0", "0", "1", "1"), "GND"),
            track(2, square("0.5", "0", "2", "1"), "GND"),
            antenna,
        ];
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4));
        assert!(
            !report
                .violations
                .iter()
                .any(|v| v.constraint == "unconnected"),
            "the hand-drawn antenna produces an unconnected error that never goes away: {:?}",
            report.violations
        );
    }

    #[test]
    fn a_via_joins_copper_across_layers() {
        let mut top = track(1, square("0", "0", "1", "1"), "GND");
        top.layers = vec![CopperLayer(0)];
        let mut bottom = track(2, square("0", "0", "1", "1"), "GND");
        bottom.layers = vec![CopperLayer(3)];
        let via = DrcItem::new(
            ItemRef::Via(1),
            ItemKind::Via,
            vec![
                CopperLayer(0),
                CopperLayer(1),
                CopperLayer(2),
                CopperLayer(3),
            ],
        )
        .with_shape(vec![square("0.3", "0.3", "0.7", "0.7")])
        .with_net("GND", DEFAULT_CLASS);

        let items = vec![top, bottom, via];
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4));
        assert!(
            !report
                .violations
                .iter()
                .any(|v| v.constraint == "unconnected"),
            "a connection across layers through a via is not recognised: {:?}",
            report.violations
        );
    }

    #[test]
    fn a_single_item_net_needs_no_connection() {
        let items = vec![track(1, square("0", "0", "1", "1"), "NC")];
        let rules = rules();
        assert!(check(&DrcInput::new(&items, &rules, 4)).is_clean());
    }

    #[test]
    fn ignored_severity_suppresses_the_report() {
        let mut set = rules();
        set.rules.insert(
            0,
            Rule::new("off", Constraint::Clearance(Bounds::min(mm("5").unwrap())))
                .with_severity(Severity::Ignore),
        );
        // It is Ignore, so this rule is not applied and the default 0.13mm decides
        let items = vec![
            track(1, square("0", "0", "1", "1"), "A"),
            track(2, square("1.2", "0", "2", "1"), "B"),
        ];
        assert!(check(&DrcInput::new(&items, &set, 4)).is_clean());
    }

    #[test]
    fn severities_are_separated_in_the_report() {
        let mut set = rules();
        set.rules.insert(
            0,
            Rule::new(
                "loose_warning",
                Constraint::Clearance(Bounds::min(mm("1").unwrap())),
            )
            .with_severity(Severity::Warning),
        );
        let items = vec![
            track(1, square("0", "0", "1", "1"), "A"),
            track(2, square("1.2", "0", "2", "1"), "B"),
        ];
        let report = check(&DrcInput::new(&items, &set, 4));
        assert_eq!(report.warnings().count(), 1);
        assert_eq!(report.errors().count(), 0);
        assert!(
            !report.has_errors(),
            "warnings alone do not stop the output"
        );
    }

    /// **A recommended clearance does not hide a short.** A rule that only warns is
    /// not the only thing a pair is measured against: otherwise a track lying across
    /// a pad of another net would be reported as "closer than recommended", and the
    /// board would count as having no errors.
    #[test]
    fn a_recommendation_does_not_replace_the_requirement() {
        let mut set = rules();
        set.rules.insert(
            0,
            Rule::new(
                "recommended",
                Constraint::Clearance(Bounds::min(mm("0.3").unwrap())),
            )
            .with_severity(Severity::Warning),
        );
        let errors_and_warnings = |items: &[DrcItem]| {
            let report = check(&DrcInput::new(items, &set, 4));
            (report.errors().count(), report.warnings().count())
        };
        // Overlapping copper of two nets: an error, measured against the class (0.13mm)
        let across = vec![
            pad("A", square("0", "0", "1", "1")),
            track(2, square("0.5", "0.4", "3", "0.6"), "B"),
        ];
        assert_eq!(errors_and_warnings(&across), (1, 0));
        // 0.1mm apart: still closer than the class allows
        let close = vec![
            pad("A", square("0", "0", "1", "1")),
            track(2, square("1.1", "0", "2", "1"), "B"),
        ];
        assert_eq!(errors_and_warnings(&close), (1, 0));
        // 0.2mm apart: what the class requires is kept, what is recommended is not
        let near = vec![
            pad("A", square("0", "0", "1", "1")),
            track(2, square("1.2", "0", "2", "1"), "B"),
        ];
        assert_eq!(errors_and_warnings(&near), (0, 1));
        let report = check(&DrcInput::new(&across, &set, 4));
        let short = report.errors().next().expect("the error");
        assert!(short.source.contains("net class"), "{}", short.source);
    }

    #[test]
    fn the_report_is_deterministic() {
        let items: Vec<DrcItem> = (0..20)
            .map(|i| {
                track(
                    i,
                    Polygon::new(Contour::from_aabb(Aabb::from_corners(
                        Point::from_nm(i64::try_from(i).unwrap() * 1_100_000, 0),
                        Point::from_nm(
                            i64::try_from(i).unwrap() * 1_100_000 + 1_000_000,
                            1_000_000,
                        ),
                    ))),
                    &format!("N{i}"),
                )
            })
            .collect();
        let rules = rules();
        let a = check(&DrcInput::new(&items, &rules, 4));
        let b = check(&DrcInput::new(&items, &rules, 4));
        assert_eq!(a, b);
        assert!(
            !a.violations.is_empty(),
            "the layout is made to produce violations"
        );
    }

    #[test]
    fn the_index_keeps_the_pair_count_far_below_the_square() {
        // Line up 1000 items in a row. Brute force would be about 500,000 pairs.
        let items: Vec<DrcItem> = (0..1000)
            .map(|i| {
                track(
                    i,
                    Polygon::new(Contour::from_aabb(Aabb::from_corners(
                        Point::from_nm(i64::try_from(i).unwrap() * 2_000_000, 0),
                        Point::from_nm(
                            i64::try_from(i).unwrap() * 2_000_000 + 1_000_000,
                            1_000_000,
                        ),
                    ))),
                    &format!("N{i}"),
                )
            })
            .collect();
        let rules = rules();
        let report = check(&DrcInput::new(&items, &rules, 4));
        assert!(
            report.checked_pairs < 5_000,
            "the index is not working: {} pairs",
            report.checked_pairs
        );
    }

    /// The ratsnest joins only "what is not yet connected".
    #[test]
    fn a_ratsnest_line_appears_between_unconnected_islands() {
        let at = |x0: &str, x1: &str, id: u64| {
            DrcItem::new(ItemRef::Track(id), ItemKind::Track, vec![CopperLayer(0)])
                .with_shape(vec![square(x0, "0", x1, "0.5")])
                .with_net("N1", "Default")
        };
        let lines = ratsnest(&[at("0", "1", 1), at("5", "6", 2)]);
        assert_eq!(lines.len(), 1, "two separate islands are not joined");
    }

    /// **It disappears once connected.** Its worth is that progress is visible as it is.
    #[test]
    fn a_connected_net_has_no_ratsnest() {
        let a = DrcItem::new(ItemRef::Track(1), ItemKind::Track, vec![CopperLayer(0)])
            .with_shape(vec![square("0", "0", "1", "0.5")])
            .with_net("N1", "Default");
        let b = DrcItem::new(ItemRef::Track(2), ItemKind::Track, vec![CopperLayer(0)])
            .with_shape(vec![square("0.5", "0", "2", "0.5")])
            .with_net("N1", "Default");
        assert!(
            ratsnest(&[a, b]).is_empty(),
            "a line appears although they touch"
        );
    }

    /// Three islands take two lines. **Not all three pairs** (it would be unreadable).
    #[test]
    fn three_islands_need_two_lines() {
        let at = |x0: &str, x1: &str, id: u64| {
            DrcItem::new(ItemRef::Track(id), ItemKind::Track, vec![CopperLayer(0)])
                .with_shape(vec![square(x0, "0", x1, "0.5")])
                .with_net("N1", "Default")
        };
        let items = vec![at("0", "1", 1), at("5", "6", 2), at("10", "11", 3)];
        assert_eq!(ratsnest(&items).len(), 2);
        assert_eq!(connectivity_counts(&items), (2, unconnected(&items).len()));
    }

    /// ★ An item a person connects by hand (`Manual`) gets no line, as it gets no
    /// "unconnected" finding: the ratsnest and the check agree on what is left.
    #[test]
    fn a_manually_connected_item_gets_no_ratsnest_line() {
        let at = |x0: &str, x1: &str, id: u64| {
            DrcItem::new(ItemRef::Track(id), ItemKind::Track, vec![CopperLayer(0)])
                .with_shape(vec![square(x0, "0", x1, "0.5")])
                .with_net("N1", "Default")
        };
        let mut by_hand = at("10", "11", 3);
        by_hand.connectivity = ConnectivityOwnership::Manual;
        // One island that must be connected and one by hand: nothing is left
        let items = vec![at("0", "1", 1), by_hand.clone()];
        assert!(ratsnest(&items).is_empty());
        assert!(unconnected(&items).is_empty());
        // Two that must be connected: one line between them, none to the third
        let items = vec![at("0", "1", 1), at("5", "6", 2), by_hand];
        assert_eq!(ratsnest(&items).len(), 1);
        assert_eq!(unconnected(&items).len(), 1);
    }

    /// Copper without a net is not joined.
    #[test]
    fn copper_without_a_net_is_left_alone() {
        let a = DrcItem::new(ItemRef::Track(1), ItemKind::Track, vec![CopperLayer(0)])
            .with_shape(vec![square("0", "0", "1", "0.5")]);
        let b = DrcItem::new(ItemRef::Track(2), ItemKind::Track, vec![CopperLayer(0)])
            .with_shape(vec![square("5", "0", "6", "0.5")]);
        assert!(ratsnest(&[a, b]).is_empty());
    }

    /// The same lines from the same input. No flicker.
    #[test]
    fn the_ratsnest_is_deterministic() {
        let at = |x0: &str, x1: &str, id: u64| {
            DrcItem::new(ItemRef::Track(id), ItemKind::Track, vec![CopperLayer(0)])
                .with_shape(vec![square(x0, "0", x1, "0.5")])
                .with_net("N1", "Default")
        };
        let items = vec![
            at("0", "1", 1),
            at("5", "6", 2),
            at("10", "11", 3),
            at("2", "3", 4),
        ];
        assert_eq!(ratsnest(&items), ratsnest(&items));
    }
}
