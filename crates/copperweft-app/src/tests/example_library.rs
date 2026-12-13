//! The example's library (KiCad format) agrees with the dimension tables built
//! from the datasheets, and every part of it verifies.

use super::example::*;
use super::*;
use copperweft_geom::Point;

/// ★ The committed KiCad footprints are the same as those rebuilt from the
/// dimension tables.
///
/// Fixing only a dimension table (`library-src`) and forgetting to run
/// `build-library.sh` makes the evidence and the real thing drift apart.
#[test]
fn the_example_library_matches_its_dimension_tables() {
    let library = copperweft_library::Library::open(example().join("library")).expect("it opens");
    let sources = example().join("library-src/footprints");
    let mut checked = 0;
    for entry in std::fs::read_dir(&sources).expect("the dimension tables") {
        let path = entry.expect("an entry").path();
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("a name")
            .to_owned();
        let text = std::fs::read_to_string(&path).expect("it reads");
        let sheet: copperweft_library::FootprintSheet =
            serde_json::from_str(&text).unwrap_or_else(|why| panic!("{name}: {why}"));
        let built = copperweft_library::build_footprint(&name, &sheet.spec).expect("it builds");
        let held = library
            .footprint(&name)
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        let places = |footprint: &copperweft_model::Footprint| -> Vec<(String, Point)> {
            footprint
                .pads
                .iter()
                .map(|pad| (pad.name.clone(), pad.at))
                .collect()
        };
        assert_eq!(places(&built), places(&held), "the pads of {name} are off");
        checked += 1;
    }
    assert!(checked >= 12, "there are only {checked} dimension tables");
}

/// For every part, the symbol's pins and the footprint's pads match, and it has
/// a datasheet URL.
#[test]
fn every_part_of_the_example_library_verifies() {
    let library = copperweft_library::Library::open(example().join("library")).expect("it opens");
    assert!(library.parts().len() >= 20);
    for part in library.parts() {
        let mismatches = library.verify(&part.mpn).expect("it can be checked");
        assert!(
            mismatches.is_empty(),
            "{}: {:?}",
            part.mpn,
            mismatches
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        );
        assert!(!part.evidence.is_empty(), "{} has no evidence", part.mpn);
    }
}

/// ★ The nRF54L15 QFN48 built from the datasheet numbers its pads from the top left,
/// counter-clockwise: the ends of each side are where the package drawing puts them.
#[test]
fn the_authored_qfn_numbers_its_pads_counter_clockwise() {
    let library = copperweft_library::Library::open(example().join("library")).expect("it opens");
    let authored = library.footprint("QFN48_6x6_P0.4_nRF54L15").expect("QFN48");
    assert_eq!(authored.pads.len(), 49);
    // (pad, x, y) in µm: 0.4mm pitch, rows 3.025mm from the centre, the exposed pad in the middle.
    for (name, x, y) in [
        ("1", -3_025, 2_200),
        ("12", -3_025, -2_200),
        ("13", -2_200, -3_025),
        ("25", 3_025, -2_200),
        ("37", 2_200, 3_025),
        ("49", 0, 0),
    ] {
        let pad = authored
            .pads
            .iter()
            .find(|held| held.name == name)
            .unwrap_or_else(|| panic!("there is no {name}"));
        let expected = Point::new(Nm::new(x * 1_000), Nm::new(y * 1_000));
        assert!(
            pad.at.distance(expected) < Nm::new(1_000),
            "pad {name}: {:?}",
            pad.at
        );
    }
}
