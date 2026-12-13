//! The example project (`examples/nrf54l15-flash-ifa`: nRF54L15 + MX25R512F + SWD
//! pads + an inverted-F antenna) as the subject of tests.
//!
//! What the tests of the example share: a working copy per test, **the same tools
//! the AI uses** to build it up, a stand-in for the AI's command, and where a
//! part is on the screen.

use super::*;
use copperweft_model::PinRef;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(crate) fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/nrf54l15-flash-ifa")
}

pub(crate) fn file(name: &str) -> String {
    example().join(name).display().to_string()
}

/// A working place (a project) for each test. What the previous run left is removed.
pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("copperweft-example-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a working place");
    dir.join("board.cwft")
}

/// Runs a tool once. A failure is returned with its reasons.
pub(crate) fn try_tool(project: &Path, words: &[&str]) -> Result<Value, Vec<String>> {
    let mut args = vec![
        "do".to_owned(),
        project.display().to_string(),
        "--library".to_owned(),
        file("library"),
    ];
    args.extend(words.iter().map(|word| (*word).to_owned()));
    crate::cli::call(args)
}

pub(crate) fn tool(project: &Path, words: &[&str]) -> Value {
    try_tool(project, words).unwrap_or_else(|why| panic!("{words:?}: {why:?}"))
}

/// Up to where the circuit has been applied.
pub(crate) fn with_circuit(name: &str) -> PathBuf {
    let project = scratch(name);
    tool(&project, &["circuit", "apply", &file("circuit.json")]);
    project
}

/// Builds the board up to just before routing (in the same order as `build.sh`).
pub(crate) fn with_board(name: &str) -> PathBuf {
    let project = with_circuit(name);
    tool(&project, &["page", "go", "layout"]);
    tool(&project, &["board", "outline", "30", "30"]);
    tool(&project, &["board", "rules", &file("rules.json")]);
    tool(&project, &["board", "place", &file("placement.json")]);
    tool(&project, &["board", "spread", "1.3", "0.5"]);
    tool(&project, &["board", "antenna", &file("antenna.json")]);
    tool(&project, &["board", "zone", "GND", "2"]);
    tool(&project, &["board", "zone", "VDD", "3"]);
    tool(&project, &["board", "zone", "GND", "1,4"]);
    for (from, to) in [
        ("U1.31", "L2.1"),
        ("L2.2", "L3.1"),
        ("L3.2", "L4.1"),
        ("U1.32", "U1.49"),
        ("C12.2", "C1.2"),
    ] {
        tool(&project, &["board", "connect", from, to, "0.15"]);
    }
    // U1.32 (VSS_PA) → C6.2, point by point: drawn straight from pin to pin, the track
    // passes 0.08 mm from C6's other pad, which is the RF line
    tool(
        &project,
        &[
            "board", "track", "GND", "1", "0.15", "2.175", "-4.4", "-0.2", "-4.4", "-0.9", "-5.1",
            "-1.125", "-5.1",
        ],
    );
    project
}

pub(crate) fn count(value: &Value, key: &str) -> u64 {
    value[key]
        .as_u64()
        .unwrap_or_else(|| panic!("{key} is not a number: {value}"))
}

/// A fake AI. Reads the request and throws it away, then runs `script`.
pub(crate) fn fake_ai(script: &str) -> Vec<String> {
    vec![
        "sh".to_owned(),
        "-c".to_owned(),
        format!("cat >/dev/null; {script}"),
    ]
}

pub(crate) fn sheet_at(app: &App, reference: &str) -> copperweft_geom::Point {
    app.schematic
        .get(reference)
        .expect("it is on the schematic")
        .at
}

/// Where a schematic symbol is on the screen.
pub(crate) fn on_screen(app: &App, reference: &str) -> egui::Pos2 {
    let at = sheet_at(app, reference);
    let view = copperweft_view::Viewport::new(
        f64::from(app.canvas_rect.width()),
        f64::from(app.canvas_rect.height()),
    );
    let screen = app.sheet.camera.to_screen(at, view);
    #[allow(clippy::cast_possible_truncation, reason = "screen coordinates")]
    egui::pos2(
        app.canvas_rect.min.x + screen.x as f32,
        app.canvas_rect.min.y + screen.y as f32,
    )
}

pub(crate) fn pin(text: &str) -> PinRef {
    let (reference, pad) = text.split_once('.').expect("the form U1.3");
    PinRef::new(reference, pad)
}

/// The pins that are connected to nothing.
pub(crate) fn free_pins(app: &App) -> Vec<PinRef> {
    let mut free = Vec::new();
    for instance in &app.schematic.symbols {
        let Some(symbol) = app.symbol_named(&instance.symbol) else {
            continue;
        };
        for have in &symbol.pins {
            let pin = PinRef::new(instance.reference.clone(), have.number.clone());
            if app.net_of_pin(&pin).is_none() {
                free.push(pin);
            }
        }
    }
    free
}

pub(crate) fn net_name(app: &App, pin: &PinRef) -> Option<String> {
    app.net_of_pin(pin).map(|(_, name)| name)
}
