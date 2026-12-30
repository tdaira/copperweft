//! The hole checks at the edge of what a fab accepts, through the public interface.
//!
//! The dimensions sit right at the limits: a land sized from the fab's minimum annular
//! ring, and a drill a micron or two off the size that land was meant for.

use copperweft_drc::{DrcInput, DrcItem, Hole, ItemRef, check};
use copperweft_geom::{Aabb, Contour, Point, Polygon};
use copperweft_model::CopperLayer;
use copperweft_rules::{
    Bounds, Constraint, DEFAULT_CLASS, FabProfile, ItemKind, NetClass, Rule, RuleSet, Severity,
};
use copperweft_units::{Nm, mm};

fn mmv(s: &str) -> Nm {
    mm(s).expect("literal")
}

fn rules() -> RuleSet {
    let mut set = RuleSet::new().with_fab(FabProfile::jlcpcb());
    set.net_classes.add(
        NetClass::new(DEFAULT_CLASS)
            .with_clearance(mmv("0.13"))
            .with_track_width(mmv("0.05"))
            .with_via(mmv("0.45"), mmv("0.2")),
    );
    set
}

/// Makes one via. Each gets its own net, so that unconnected findings do not get mixed into this check.
fn via_at(id: u64, x: &str, y: &str, land: Nm, drill: Nm) -> DrcItem {
    let centre = Point::new(mmv(x), mmv(y));
    let half = land / 2;
    DrcItem::new(ItemRef::Via(id), ItemKind::Via, vec![CopperLayer(0)])
        .with_shape(vec![Polygon::new(Contour::from_aabb(Aabb::from_corners(
            Point::new(centre.x - half, centre.y - half),
            Point::new(centre.x + half, centre.y + half),
        )))])
        .with_net(format!("NET{id}"), DEFAULT_CLASS)
        .with_width(land)
        .with_hole(Hole {
            axis: None,
            at: centre,
            diameter: drill,
            plated: true,
        })
}

/// Vias with a land that exactly meets the fab minimum pass.
#[test]
fn vias_sized_for_the_fab_pass_the_hole_checks() {
    let rules = rules();
    let drill = mmv("0.25");
    // Land = drill + twice the annular ring minimum
    let land = drill + rules.fab.min_annular_ring * 2;

    // Far enough apart from each other.
    let items = vec![
        via_at(1, "0", "0", land, drill),
        via_at(2, "5", "0", land, drill),
        via_at(3, "0", "5", land, drill),
    ];
    let report = check(&DrcInput::new(&items, &rules, 4));
    assert!(
        report.is_clean(),
        "a via exactly at the fab minimum is rejected: {:?}",
        report.violations
    );
}

/// An annular ring that is only 1µm short is still detected.
///
/// Putting the 0.45mm land of a "standard via" on a 0.202mm drill gives an
/// annular ring of 0.124mm, slightly below the JLCPCB minimum of 0.125mm.
/// The difference cannot be noticed by eye, and is a typical case DRC should catch.
#[test]
fn an_annular_ring_short_by_a_micron_is_caught() {
    let rules = rules();
    let items = vec![via_at(1, "0", "0", mmv("0.45"), mmv("0.202"))];
    let report = check(&DrcInput::new(&items, &rules, 4));

    let annular: Vec<_> = report
        .violations
        .iter()
        .filter(|v| v.constraint == "annular_width")
        .collect();
    assert_eq!(annular.len(), 1, "{:?}", report.violations);
    assert!(
        annular[0].message.contains("0.124mm"),
        "{}",
        annular[0].message
    );

    // With a 0.2mm drill it just passes
    let items = vec![via_at(1, "0", "0", mmv("0.45"), mmv("0.2"))];
    assert!(check(&DrcInput::new(&items, &rules, 4)).is_clean());
}

/// Vias whose holes are too close are detected.
#[test]
fn vias_drilled_too_close_together_are_caught() {
    let rules = rules();
    let drill = mmv("0.25");
    let land = drill + rules.fab.min_annular_ring * 2;
    // 0.4mm centre to centre → 0.15mm edge to edge. The JLCPCB minimum is 0.5mm.
    let items = vec![
        via_at(1, "0", "0", land, drill),
        via_at(2, "0.4", "0", land, drill),
    ];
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

/// One straight track, 2mm long, with its left end at (`x`, `y`).
fn track_at(id: u64, x: &str, y: &str, width: &str) -> DrcItem {
    let (from, width) = (Point::new(mmv(x), mmv(y)), mmv(width));
    let path = vec![from, Point::new(from.x + mmv("2"), from.y)];
    DrcItem::new(ItemRef::Track(id), ItemKind::Track, vec![CopperLayer(0)])
        .with_shape(copperweft_geom::stroke_open(
            &path,
            width,
            copperweft_geom::CapStyle::Round,
        ))
        .with_path(path)
        .with_net(format!("NET{id}"), DEFAULT_CLASS)
        .with_width(width)
}

/// **A net class may be set below what the fab can make; the track drawn to it is
/// still reported.** Nothing rewrites the class (the person set it), so the check
/// against the fab is the only thing between that setting and an order.
#[test]
fn a_track_narrower_than_the_fab_minimum_is_caught_whatever_the_class_allows() {
    // The class in `rules()` allows 0.05mm; the fab makes 0.127mm
    let rules = rules();
    let report = check(&DrcInput::new(&[track_at(1, "0", "0", "0.1")], &rules, 4));
    let found: Vec<_> = report.violations.iter().map(|v| v.constraint).collect();
    assert_eq!(found, ["fab_track_width"], "{:?}", report.violations);
    assert_eq!(report.violations[0].severity, Severity::Error);
    assert!(
        report.violations[0].message.contains("0.1mm")
            && report.violations[0].message.contains("0.127mm"),
        "{}",
        report.violations[0].message
    );

    // Exactly at the minimum it passes
    let report = check(&DrcInput::new(&[track_at(1, "0", "0", "0.127")], &rules, 4));
    assert!(report.is_clean(), "{:?}", report.violations);
}

/// **The same for the gap between copper of two nets.** A class or a rule that
/// asks for less than the fab minimum does not make the gap manufacturable.
#[test]
fn copper_closer_than_the_fab_minimum_is_caught_whatever_the_rules_allow() {
    let mut loose = rules();
    loose.net_classes.add(
        NetClass::new(DEFAULT_CLASS)
            .with_clearance(mmv("0.05"))
            .with_track_width(mmv("0.2"))
            .with_via(mmv("0.45"), mmv("0.2")),
    );
    // Two 0.2mm tracks side by side: centre lines 0.3mm apart leave a 0.1mm gap
    let close = [track_at(1, "0", "0", "0.2"), track_at(2, "0", "0.3", "0.2")];
    let report = check(&DrcInput::new(&close, &loose, 4));
    let found: Vec<_> = report.violations.iter().map(|v| v.constraint).collect();
    assert_eq!(found, ["fab_clearance"], "{:?}", report.violations);
    assert_eq!(report.violations[0].severity, Severity::Error);

    // A rule that relaxes the clearance does not relax the fab either
    let mut relaxed = rules();
    relaxed.rules.insert(
        0,
        Rule::new(
            "very_loose",
            Constraint::Clearance(Bounds::min(mmv("0.02"))),
        ),
    );
    let report = check(&DrcInput::new(&close, &relaxed, 4));
    let found: Vec<_> = report.violations.iter().map(|v| v.constraint).collect();
    assert_eq!(found, ["fab_clearance"], "{:?}", report.violations);

    // 0.13mm apart is fine for the fab and for the loose class
    let apart = [
        track_at(1, "0", "0", "0.2"),
        track_at(2, "0", "0.33", "0.2"),
    ];
    assert!(check(&DrcInput::new(&apart, &loose, 4)).is_clean());

    // A class at or above the fab minimum reports the gap once, as its own finding
    let strict = rules();
    let report = check(&DrcInput::new(&close, &strict, 4));
    let found: Vec<_> = report.violations.iter().map(|v| v.constraint).collect();
    assert_eq!(found, ["clearance"], "{:?}", report.violations);
}

#[test]
fn a_rule_can_be_switched_off_without_editing_the_design() {
    let mut set = rules();
    set.rules.insert(
        0,
        Rule::new("very_strict", Constraint::Clearance(Bounds::min(mmv("2")))),
    );
    let drill = mmv("0.2");
    let land = mmv("0.45");
    // 1.5mm apart: fine for the fab and the class, too close for the strict rule.
    let items = vec![
        via_at(1, "0", "0", land, drill),
        via_at(2, "1.5", "0", land, drill),
    ];
    let strict = check(&DrcInput::new(&items, &set, 4));
    assert!(
        !strict.is_clean(),
        "a strict rule should produce violations"
    );

    set.rules[0].severity = Severity::Ignore;
    let relaxed = check(&DrcInput::new(&items, &set, 4));
    assert!(
        relaxed.violations.len() < strict.violations.len(),
        "violations do not decrease with Ignore"
    );
}

#[test]
fn only_unassigned_segments_joined_at_the_drill_are_exempt() {
    let mut rules = rules();
    rules.fab.min_via_to_track = mmv("0.2");
    let fails = |v: DrcItem, t: DrcItem| {
        check(&DrcInput::new(&[v, t], &rules, 4))
            .violations
            .iter()
            .any(|x| x.constraint == "via_to_track")
    };
    let mut via = via_at(1, "0", "0", mmv("0.6"), mmv("0.3"));
    let mut track = track_at(2, "0", "0", "0.2");
    assert!(fails(via.clone(), track.clone()));
    via.net = None;
    assert!(fails(via.clone(), track.clone()));
    track.net = None;
    assert!(!fails(via.clone(), track.clone()));
    track.path.reverse();
    assert!(!fails(via.clone(), track));
    let point = |x, y| Point::new(mmv(x), mmv(y));
    let bent = |path: Vec<Point>| {
        let mut t = track_at(3, "0", "0", "0.2")
            .with_shape(copperweft_geom::stroke_open(
                &path,
                mmv("0.2"),
                copperweft_geom::CapStyle::Round,
            ))
            .with_path(path);
        t.net = None;
        t
    };
    let centre = point("0", "0");
    assert!(!fails(
        via.clone(),
        bent(vec![point("-1", "0"), centre, point("0", "1")])
    ));
    assert!(fails(
        via.clone(),
        bent(vec![
            centre,
            point("2", "0"),
            point("2", "0.3"),
            point("0.1", "0.3")
        ])
    ));
    for (x, y) in [("-1", "0"), ("0", "0.01"), ("0", "0.4")] {
        let mut other = track_at(2, x, y, "0.2");
        other.net = None;
        assert!(fails(via.clone(), other));
    }
}

#[test]
fn economy_via_floor_is_independent_of_ring_and_class() {
    use copperweft_rules::JlcDensity;
    let items = [
        via_at(1, "0", "0", mmv("0.40"), mmv("0.20")),
        via_at(2, "5", "0", mmv("0.449999"), mmv("0.25")),
        via_at(3, "10", "0", mmv("0.45"), mmv("0.20")),
        via_at(4, "15", "0", mmv("0.45"), mmv("0.30")),
    ];
    for (preset, expected) in [(JlcDensity::Standard, 0), (JlcDensity::Economy, 2)] {
        let mut rules = RuleSet::new().with_fab(preset.profile());
        rules.net_classes.add(
            NetClass::new(DEFAULT_CLASS)
                .with_clearance(mmv("0.10"))
                .with_track_width(mmv("0.10"))
                .with_via(mmv("0.40"), mmv("0.20")),
        );
        let report = check(&DrcInput::new(&items, &rules, 4));
        assert_eq!(
            report
                .violations
                .iter()
                .filter(|v| v.constraint == "fab_via_diameter" && v.severity == Severity::Error)
                .count(),
            expected
        );
    }
}
