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
