//! A schematic sheet. **All it holds is where the symbols are placed.**
//!
//! # Why it holds no wires
//!
//! In this tool the single source of truth for the circuit is the
//! [`Netlist`](crate::Netlist). The AI builds the circuit, and the person
//! **looks at it as a schematic and verifies it**.
//!
//! If the sheet held wires of its own, it could disagree with the netlist.
//! The moment "connected in the drawing but not connected in the circuit" happens,
//! the person trusts the drawing and misses it. **The connections are derived from
//! the netlist every time** (`schematic::derive` in `copperweft-circuit`), so the
//! drawing cannot disagree with the circuit.
//!
//! So all that is saved is "which symbol was placed where, in which orientation".
//! That is not the meaning of the circuit but its **readability**, and it is also
//! what a person wants to adjust.
//!
//! # Coordinates
//!
//! As in [`Symbol`], **up is positive**, and the unit is the same ([`Nm`](copperweft_units::Nm)).
//! Placing applies "mirror about the Y axis → rotate → translate", in that order ([`SymbolInstance::transform`]).

use serde::{Deserialize, Serialize};

use crate::symbol::{Symbol, SymbolPin};
use copperweft_geom::{Aabb, Point};
use copperweft_units::{Angle, Nm};

/// Who placed it there.
///
/// **Auto-placement does not move [`Placed::Human`].** If the next auto-placement
/// silently put back a position the person had adjusted for readability, the person
/// would stop adjusting (the same idea as [`Provenance`](crate::Provenance). On a
/// schematic it is enough to know "who", so this has two values).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum Placed {
    /// Auto-placement placed it. It may be redone.
    #[default]
    Auto,
    /// A person placed or moved it.
    Human,
}

/// One symbol placed on a sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolInstance {
    /// The reference designator. `U1`. **This is what it is matched on against
    /// [`PinRef::reference`](crate::PinRef) and the components on the board.**
    pub reference: String,
    /// [`Symbol::name`]. It does not hold the symbol itself (the same position as a footprint reference).
    pub symbol: String,
    /// The position where the symbol's origin is placed.
    pub at: Point,
    /// The rotation. **A multiple of 90 degrees.** Counter-clockwise (because up is positive).
    #[serde(default, skip_serializing_if = "is_zero_angle")]
    pub rotation: Angle,
    /// Mirrors about the symbol's Y axis (swaps left and right). **Before the rotation.**
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirrored: bool,
    /// The functional group ("power", "RF"). Auto-placement places a group together, and it becomes the title of the frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<String>,
    #[serde(default)]
    pub placed_by: Placed,
}

fn is_zero_angle(angle: &Angle) -> bool {
    angle.as_mdeg() == 0
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// Turns an angle into one of four directions (0=+x, 1=+y, 2=-x, 3=-y).
///
/// **An odd angle is snapped to the nearest 90 degrees.** A schematic has no diagonal pins.
fn quadrant(angle: Angle) -> u8 {
    let mdeg = angle.normalized().as_mdeg();
    u8::try_from(((mdeg + 45_000) / 90_000) % 4).unwrap_or(0)
}

/// Rotates by a multiple of 90 degrees. **Stays in integers** — going through trigonometric functions would move points off the grid.
fn rotated(x: i64, y: i64, quarter_turns: u8) -> (i64, i64) {
    match quarter_turns % 4 {
        0 => (x, y),
        1 => (-y, x),
        2 => (-x, -y),
        _ => (y, -x),
    }
}

impl SymbolInstance {
    pub fn new(reference: impl Into<String>, symbol: impl Into<String>, at: Point) -> Self {
        Self {
            reference: reference.into(),
            symbol: symbol.into(),
            at,
            rotation: Angle::ZERO,
            mirrored: false,
            block: None,
            placed_by: Placed::Auto,
        }
    }

    pub fn rotated(mut self, rotation: Angle) -> Self {
        self.rotation = rotation;
        self
    }

    pub fn in_block(mut self, block: impl Into<String>) -> Self {
        self.block = Some(block.into());
        self
    }

    pub fn placed_by(mut self, placed_by: Placed) -> Self {
        self.placed_by = placed_by;
        self
    }

    /// Applies the orientation only (no translation).
    fn turn(&self, x: i64, y: i64) -> (i64, i64) {
        let x = if self.mirrored { -x } else { x };
        rotated(x, y, quadrant(self.rotation))
    }

    /// Maps a point inside the symbol to sheet coordinates. Mirror → rotate → translate.
    pub fn transform(&self, point_in_symbol: Point) -> Point {
        let (x, y) = self.turn(point_in_symbol.x.as_nm(), point_in_symbol.y.as_nm());
        Point::new(self.at.x + Nm::new(x), self.at.y + Nm::new(y))
    }

    /// The end of the pin on **the side a wire connects to**.
    pub fn pin_position(&self, pin: &SymbolPin) -> Point {
        self.transform(pin.at)
    }

    /// The end of the pin on the side that touches the body.
    pub fn pin_body_end(&self, pin: &SymbolPin) -> Point {
        self.transform(pin.body_end())
    }

    /// The direction from the pin **away from the body**. One of four directions.
    ///
    /// A wire leaves in this direction. **If it left towards the body, the wire would dive into the body.**
    pub fn pin_direction(&self, pin: &SymbolPin) -> (i8, i8) {
        // A pin extends in the direction of its rotation and touches the body. It leaves the opposite way.
        let (x, y) = rotated(-1, 0, quadrant(pin.rotation));
        let (x, y) = self.turn(x, y);
        (
            i8::try_from(x.signum()).unwrap_or(0),
            i8::try_from(y.signum()).unwrap_or(0),
        )
    }

    /// The box that encloses the graphics and pins. Used for the overlap check and for hit testing.
    ///
    /// **Not empty even for a symbol with nothing in it** (it becomes the single point where it was placed).
    /// An empty box would mean "nowhere", and there would be a component that cannot be grabbed.
    pub fn bounds(&self, symbol: &Symbol) -> Aabb {
        self.moved(symbol.bounds())
    }

    /// The box of the body alone (not including the pin tips). **This is what wires avoid.**
    pub fn body_bounds(&self, symbol: &Symbol) -> Aabb {
        let mut body = Aabb::EMPTY;
        for contour in &symbol.graphics {
            body = body.union(contour.aabb());
        }
        for pin in &symbol.pins {
            body = body.extended(pin.body_end());
        }
        self.moved(body)
    }

    fn moved(&self, bounds: Aabb) -> Aabb {
        if bounds.is_empty() {
            return Aabb::from_point(self.at);
        }
        Aabb::from_corners(self.transform(bounds.min()), self.transform(bounds.max()))
    }
}

/// One schematic sheet.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Schematic {
    #[serde(default)]
    pub symbols: Vec<SymbolInstance>,
}

impl Schematic {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.symbols.is_empty()
    }

    /// Looks up by reference designator.
    pub fn get(&self, reference: &str) -> Option<&SymbolInstance> {
        self.symbols
            .iter()
            .find(|instance| instance.reference == reference)
    }

    pub fn get_mut(&mut self, reference: &str) -> Option<&mut SymbolInstance> {
        self.symbols
            .iter_mut()
            .find(|instance| instance.reference == reference)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbol::PinRole;
    use copperweft_geom::Contour;

    fn nm(x: i64, y: i64) -> Point {
        Point::from_nm(x, y)
    }

    /// A symbol with a rectangle, a pin leaving to the left and a pin leaving upwards.
    fn a_symbol() -> Symbol {
        Symbol {
            graphics: vec![Contour::from_aabb(Aabb::from_corners(
                nm(-200, -100),
                nm(200, 100),
            ))],
            pins: vec![
                // The left pin. Its tip is at x=-300, and it extends towards +x to touch the body
                SymbolPin::new("1", "IN", PinRole::Input).at(
                    nm(-300, 0),
                    Angle::from_deg(0),
                    Nm::new(100),
                ),
                // The top pin. Its tip is at y=200, and it extends towards -y
                SymbolPin::new("2", "VDD", PinRole::PowerIn).at(
                    nm(0, 200),
                    Angle::from_deg(270),
                    Nm::new(100),
                ),
            ],
            ..Symbol::new("PART")
        }
    }

    #[test]
    fn an_unrotated_instance_only_translates() {
        let instance = SymbolInstance::new("U1", "PART", nm(1000, 2000));
        assert_eq!(instance.transform(nm(10, 20)), nm(1010, 2020));
    }

    /// Up is positive, so 90 degrees is counter-clockwise. +x goes to +y.
    #[test]
    fn a_quarter_turn_is_counter_clockwise() {
        let instance = SymbolInstance::new("U1", "PART", nm(0, 0)).rotated(Angle::DEG_90);
        assert_eq!(instance.transform(nm(10, 0)), nm(0, 10));
        assert_eq!(instance.transform(nm(0, 10)), nm(-10, 0));
    }

    /// ★ Mirroring comes before rotation. **In the opposite order, flipping a rotated component would give a different orientation.**
    #[test]
    fn mirroring_happens_before_rotation() {
        let mut instance = SymbolInstance::new("U1", "PART", nm(0, 0)).rotated(Angle::DEG_90);
        instance.mirrored = true;
        // (10, 0) → mirrored to (-10, 0) → 90 degrees to (0, -10)
        assert_eq!(instance.transform(nm(10, 0)), nm(0, -10));
    }

    #[test]
    fn a_pin_points_away_from_the_body() {
        let symbol = a_symbol();
        let instance = SymbolInstance::new("U1", "PART", nm(0, 0));
        assert_eq!(
            instance.pin_direction(&symbol.pins[0]),
            (-1, 0),
            "the left pin"
        );
        assert_eq!(
            instance.pin_direction(&symbol.pins[1]),
            (0, 1),
            "the top pin"
        );
    }

    #[test]
    fn the_pin_direction_follows_rotation_and_mirroring() {
        let symbol = a_symbol();
        let turned = SymbolInstance::new("U1", "PART", nm(0, 0)).rotated(Angle::DEG_90);
        assert_eq!(turned.pin_direction(&symbol.pins[0]), (0, -1));
        assert_eq!(turned.pin_position(&symbol.pins[0]), nm(0, -300));

        let mut mirrored = SymbolInstance::new("U1", "PART", nm(0, 0));
        mirrored.mirrored = true;
        assert_eq!(mirrored.pin_direction(&symbol.pins[0]), (1, 0));
        assert_eq!(mirrored.pin_position(&symbol.pins[0]), nm(300, 0));
        assert_eq!(
            mirrored.pin_direction(&symbol.pins[1]),
            (0, 1),
            "mirroring does not change up and down"
        );
    }

    #[test]
    fn the_bounds_follow_the_instance() {
        let symbol = a_symbol();
        let instance = SymbolInstance::new("U1", "PART", nm(1000, 0)).rotated(Angle::DEG_90);
        let bounds = instance.bounds(&symbol);
        // Originally x∈[-300,200], y∈[-100,200]. At 90 degrees x∈[-200,100], y∈[-300,200]
        assert_eq!(bounds.min(), nm(800, -300));
        assert_eq!(bounds.max(), nm(1100, 200));

        let body = instance.body_bounds(&symbol);
        assert!(bounds.contains_aabb(body), "the body is inside the whole");
        assert_eq!(
            body.min().y,
            Nm::new(-200),
            "the pin tips are not part of the body"
        );
    }

    /// ★ Even a symbol with nothing in it can be grabbed.
    #[test]
    fn an_instance_of_an_empty_symbol_still_has_bounds() {
        let instance = SymbolInstance::new("X1", "EMPTY", nm(5, 6));
        assert_eq!(
            instance.bounds(&Symbol::new("EMPTY")),
            Aabb::from_point(nm(5, 6))
        );
    }

    #[test]
    fn an_instance_is_found_by_its_reference() {
        let mut sheet = Schematic::new();
        sheet
            .symbols
            .push(SymbolInstance::new("U1", "PART", nm(0, 0)));
        assert!(sheet.get("U1").is_some());
        assert!(sheet.get("U2").is_none());
        sheet.get_mut("U1").expect("U1").placed_by = Placed::Human;
        assert_eq!(sheet.get("U1").map(|i| i.placed_by), Some(Placed::Human));
    }

    #[test]
    fn a_schematic_round_trips_through_json() {
        let mut sheet = Schematic::new();
        sheet.symbols.push(
            SymbolInstance::new("U1", "PART", nm(1_270_000, -2_540_000))
                .rotated(Angle::DEG_270)
                .in_block("Power")
                .placed_by(Placed::Human),
        );
        sheet.symbols.push(SymbolInstance::new("C1", "C", nm(0, 0)));
        let json = serde_json::to_string(&sheet).expect("serialize");
        let back: Schematic = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, sheet);
        assert!(json.contains("\"human\""), "{json}");
    }
}
