//! Printed edge antennas. The original dimensions describe the inverted F.
//!
//! # Why it takes dimensions
//!
//! A printed antenna is not a component but a copper shape, and it has no part
//! number. Its source is the dimension table of an application note (TI DN007
//! and AN043, Infineon AN91445 and so on). The AI is made to read that table and
//! **pass on the numbers it read, unchanged**. Building the shape is the tool's
//! job — if the AI wrote the coordinates point by point, nobody would be left to
//! catch mistakes such as the short not reaching the zone or the arm running off
//! the board.
//!
//! # Shape
//!
//! ```text
//!   board edge
//!   ┌──────────────────────────────┐
//!   │  ●═══════════════════════   │ ← radiating element (one straight line of `length`, open end)
//!   │  ║      ║                    │    ↑ height
//!   │  ║short ║feed arm            │    ↓
//!   ├──╫──────╨────────────────────┤ ← GND edge (`strip` from the board edge)
//!   │  ◎◎      └─ feed line → matching network │
//!   ```
//!
//! **The long side is one straight line.** Looking at the inverted-F antennas on
//! 2.4 GHz boards that are widely copied, they all have the same skeleton:
//!
//! | Source | Element | Height above the GND edge | Element width | Board |
//! |---|---|---|---|---|
//! | TI DN007 (SWRU120) figure 1-1, table 1-1 | straight 25.58mm, open end | 5.70mm | 1.21mm | 1.0mm FR-4 |
//! | Infineon AN91445 figure 16 | straight 19.0mm, open end | 4.06mm | 1.65mm | 1.6mm FR-4 |
//! | NXP AN2731 figure 7 | straight 22.3mm, open end | 7.9mm | 2.5mm | — |
//!
//! The element is a straight line parallel to the GND edge, the short is at the
//! end of the element, the feed arm is just inside it, and the far end is left
//! open without a bend. To make it smaller it is folded back (a meander: TI
//! AN043), but that is a different antenna with a different dimension table.
//! **A shape that bends diagonally partway appears in no dimension table**, so it
//! is not built — not even to avoid the board's corner: nobody has verified the
//! resonance of a bent shape. If it does not fit, change the position of the
//! short or the edge it is placed on.
//!
//! - **The short** is GND. It crosses the edge into the GND zone and drops to the
//!   inner-layer GND through vias
//! - **The radiating element and the feed arm** are on the feed-side net (RF). Two
//!   nets join at the corner of the short and the element, so it is written into
//!   the rules as a **net tie** (DRC does not call it a short circuit)
//! - **No copper goes in the strip.** None at all on the inner layers and the
//!   back; on the front, nothing but the antenna
//!
//! # What is not verified
//!
//! Only the shape is built; **neither the resonant frequency nor the matching is
//! calculated.** They change with the board's thickness, its permittivity and
//! the enclosure, so on real hardware they are measured with a network analyser
//! and tuned with the matching network (which is why the pads for the matching
//! components are kept in the circuit).

use copperweft_geom::{Aabb, Point};
use copperweft_units::Nm;
use serde::{Deserialize, Serialize};

/// The edge the antenna is placed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Pattern {
    #[default]
    InvertedF,
    InvertedL,
    FoldedMonopole,
    BranchedMonopole,
    Meander,
}

/// Lengths are written like `"19mm"`. For monopoles short_at locates the feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AntennaSpec {
    #[serde(default)]
    pub(crate) pattern: Pattern,
    #[serde(default = "default_branch")]
    pub(crate) branch_length: Nm,
    /// The edge to place it on.
    pub(crate) edge: Edge,
    /// Distance from the board edge to the GND edge (the width of the strip with no copper).
    pub(crate) strip: Nm,
    /// Position of the short. A coordinate along the edge (y for the left and
    /// right edges, x for the top and bottom edges).
    pub(crate) short_at: Nm,
    /// The direction the element extends in. `true` is toward increasing coordinates.
    #[serde(default = "yes")]
    pub(crate) toward_positive: bool,
    /// From the GND edge to the centre line of the radiating element.
    pub(crate) height: Nm,
    /// Length of the radiating element (from the centre line of the short to the tip). **One straight line.**
    pub(crate) length: Nm,
    /// From the centre line of the short to the centre line of the feed arm. **This changes the matching.**
    #[serde(default)]
    pub(crate) feed_gap: Nm,
    /// Track width of the element, the short and the feed arm.
    pub(crate) width: Nm,
    /// The pin the feed line connects to (`C11.1`). The antenna side of the matching network.
    pub(crate) feed_to: String,
    /// Width of the feed line.
    pub(crate) feed_width: Nm,
    /// Number of vias that drop the short to the inner-layer GND.
    #[serde(default = "two")]
    pub(crate) ground_vias: usize,
    /// Name of the GND net.
    #[serde(default = "gnd")]
    pub(crate) ground_net: String,
    /// Where the dimensions come from (the application note's name, table and figure). **An empty value is refused.**
    pub(crate) source: String,
}

fn default_branch() -> Nm {
    Nm::new(7_000_000)
}
const fn yes() -> bool {
    true
}
const fn two() -> usize {
    2
}
fn gnd() -> String {
    "GND".into()
}

/// The shape that was built. Coordinates are board coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    /// The radiating element (feed-side net).
    pub(crate) element: Vec<Point>,
    pub(crate) branch: Vec<Point>,
    pub(crate) lowest: Nm,
    /// The feed arm (feed-side net). From the element to just short of the GND edge.
    pub(crate) feed_arm: Vec<Point>,
    /// The feed line (feed-side net, thin). From the end of the arm to the pin.
    pub(crate) feed_line: Vec<Point>,
    /// The short (GND). From the root of the element into the GND zone.
    pub(crate) short: Vec<Point>,
    /// The vias that drop the short to the inner layers.
    pub(crate) vias: Vec<Point>,
    /// The strip with no copper.
    pub(crate) strip: Aabb,
    /// The board without the strip. Used as the zone's outline.
    pub(crate) ground: Aabb,
}

/// How far short of the GND edge the feed arm stops. Beyond this it is the thin feed line.
const FEED_STOP: Nm = Nm::new(750_000);
/// How far inside the GND edge the first via of the short sits, and the via spacing.
const VIA_INSET: Nm = Nm::new(300_000);
const VIA_PITCH: Nm = Nm::new(750_000);
/// The room left between the tip of the element and the board edge or GND edge (from the track's edge).
const TIP_MARGIN: Nm = Nm::new(300_000);

/// Joins two points with "vertical or horizontal, then 45° at the end". **Never makes a track at an odd angle.**
pub(crate) fn octilinear(from: Point, to: Point) -> Vec<Point> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let run = dx.abs().min(dy.abs());
    let corner = Point::new(to.x - run * dx.signum(), to.y - run * dy.signum());
    let mut points = vec![from];
    if corner != from && corner != to {
        points.push(corner);
    }
    points.push(to);
    points
}

/// Builds the shape from the dimensions. `board` is the rectangle enclosing the
/// board outline, `feed_pad` is the centre of the pad the feed line connects to.
///
/// Dimensions that do not fit are refused with a reason. **It never shrinks them
/// silently** — the length of an antenna is its frequency, so a shrunk shape is a
/// different antenna.
pub(crate) fn plan(spec: &AntennaSpec, board: Aabb, feed_pad: Point) -> Result<Plan, Vec<String>> {
    let mut problems = Vec::new();
    let shorted = spec.pattern == Pattern::InvertedF;
    if shorted && spec.ground_vias > 128 {
        problems.push("ground_vias exceeds 128".to_owned());
    }
    if spec.source.trim().is_empty() {
        problems.push(
            "source is empty. Write where the dimensions come from (the application note's name and its table or figure)".to_owned(),
        );
    }
    for (name, value) in [
        ("strip", spec.strip),
        ("height", spec.height),
        ("length", spec.length),
        ("width", spec.width),
        ("feed_width", spec.feed_width),
    ] {
        if value <= Nm::ZERO {
            problems.push(format!("{name} must be greater than 0"));
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }

    // Call the axis along the edge u, and the axis from the GND edge toward the board edge v.
    let horizontal = matches!(spec.edge, Edge::Top | Edge::Bottom);
    let (along_min, along_max, across_min, across_max) = if horizontal {
        (board.min().x, board.max().x, board.min().y, board.max().y)
    } else {
        (board.min().y, board.max().y, board.min().x, board.max().x)
    };
    // The position of the GND edge, and the direction in which v increases (in board coordinates)
    let (edge_at, outward) = match spec.edge {
        Edge::Left | Edge::Bottom => (across_min + spec.strip, -1),
        Edge::Right | Edge::Top => (across_max - spec.strip, 1),
    };
    let to_board = |u: Nm, v: Nm| -> Point {
        let across = edge_at + v * outward;
        if horizontal {
            Point::new(u, across)
        } else {
            Point::new(across, u)
        }
    };
    let direction = if spec.toward_positive { 1 } else { -1 };
    let half = spec.width / 2;

    if spec.strip >= across_max - across_min {
        problems.push("strip is wider than the board".to_owned());
    }
    if spec.height + half + TIP_MARGIN > spec.strip {
        problems.push(format!(
            "height {} + half the track width does not fit in strip {} (the element runs off the board edge)",
            spec.height, spec.strip
        ));
    }
    if shorted && spec.feed_gap < spec.width + Nm::new(200_000) {
        problems.push(format!(
            "feed_gap {} is too narrow: the short and the feed arm overlap (track width {})",
            spec.feed_gap, spec.width
        ));
    }
    if shorted && spec.length < spec.feed_gap + half {
        problems.push(
            "length is shorter than feed_gap (the feed arm does not reach the element)".to_owned(),
        );
    }
    // Fold the open third of the horizontal run back towards the feed.
    // Keep the specified centreline length, including the transverse leg.
    let branched = spec.pattern == Pattern::BranchedMonopole;
    let turns = match spec.pattern {
        Pattern::Meander => 2,
        Pattern::FoldedMonopole => 1,
        _ => 0,
    };
    let offset = spec.height / (turns + 1);
    let lowest = if branched {
        spec.height / 2
    } else {
        spec.height - offset * turns
    };
    let available = spec.length - offset * turns;
    let back = if turns == 0 {
        Nm::ZERO
    } else {
        available / (turns + 2)
    };
    let run = available - back * turns;
    let gap = spec.width + TIP_MARGIN;
    if turns > 0 && (offset < gap || back < gap || run - back < gap) {
        problems.push("fold needs more height or length for separated legs".to_owned());
    }
    if branched && (lowest < gap || lowest <= FEED_STOP || spec.branch_length < gap || run < gap) {
        problems.push(
            "branch must fit below the main arm, above the feed line and both arms need sufficient length"
                .into(),
        );
    }
    let tip_u = spec.short_at + run * direction;
    let reach = half + TIP_MARGIN;
    if branched {
        let end = spec.short_at + spec.branch_length * direction;
        if end + reach > along_max || end - reach < along_min {
            problems.push("secondary arm extends beyond the board".into());
        }
    }
    if tip_u + reach > along_max || tip_u - reach < along_min {
        let room = if spec.toward_positive {
            along_max - spec.short_at
        } else {
            spec.short_at - along_min
        };
        problems.push(format!(
            "the tip of the element runs off the board (from short_at to the edge there is {room}, {} is needed). \
             Move short_at, shorten the element or choose a longer edge",
            run + reach
        ));
    }
    let short_low = spec.short_at - half;
    let short_high = spec.short_at + half;
    if short_low < along_min + TIP_MARGIN || short_high > along_max - TIP_MARGIN {
        problems.push("short_at is too close to the board edge".to_owned());
    }
    if !problems.is_empty() {
        return Err(problems);
    }

    let mut element = vec![
        to_board(spec.short_at, spec.height),
        to_board(tip_u, spec.height),
    ];
    if turns > 0 {
        element.push(to_board(tip_u, spec.height - offset));
        element.push(to_board(tip_u - back * direction, spec.height - offset));
    }
    if turns == 2 {
        element.push(to_board(tip_u - back * direction, lowest));
        element.push(to_board(tip_u, lowest));
    }
    let branch = if branched {
        vec![
            to_board(spec.short_at, lowest),
            to_board(spec.short_at + spec.branch_length * direction, lowest),
        ]
    } else {
        vec![]
    };
    let feed_u = if shorted {
        spec.short_at + spec.feed_gap * direction
    } else {
        spec.short_at
    };
    let feed_end = to_board(feed_u, FEED_STOP.min(spec.height / 2));
    let feed_arm = vec![to_board(feed_u, spec.height), feed_end];
    let feed_line = octilinear(feed_end, feed_pad);

    // Same-net shortcuts bypass clearance DRC and shorten the resonant path.
    if turns > 0 || branched {
        use copperweft_geom::Segment;
        let gap = (spec.width + spec.feed_width) / 2 + TIP_MARGIN;
        // The two tracks join through the feed arm. Check the free segment
        // beyond this junction even if it exceeds the main arm's length.
        let mut free = branch.clone();
        if branched {
            free[0] = to_board(feed_u + gap.min(spec.branch_length) * direction, lowest);
        }
        if feed_line.windows(2).any(|f| {
            element[1..].windows(2).chain(free.windows(2)).any(|e| {
                Segment::new(f[0], f[1])
                    .distance_cmp_segment(Segment::new(e[0], e[1]), gap)
                    .is_lt()
            })
        }) {
            return Err(vec!["feed line is too close to the folded element".into()]);
        }
    }
    let count = if shorted { spec.ground_vias.max(1) } else { 0 };
    let vias: Vec<Point> = (0..count)
        .map(|index| {
            let index = i64::try_from(index).unwrap_or(0);
            to_board(spec.short_at, Nm::ZERO - VIA_INSET - VIA_PITCH * index)
        })
        .collect();
    let short = if let Some(&end) = vias.last() {
        if !board.contains(end) {
            return Err(vec!["ground vias extend off the board".into()]);
        }
        vec![element[0], end]
    } else {
        vec![]
    };

    let (strip, ground) = {
        let (near, far) = match spec.edge {
            Edge::Left | Edge::Bottom => (across_min, across_max),
            Edge::Right | Edge::Top => (across_max, across_min),
        };
        let corner = |along: Nm, across: Nm| {
            if horizontal {
                Point::new(along, across)
            } else {
                Point::new(across, along)
            }
        };
        (
            Aabb::from_corners(corner(along_min, near), corner(along_max, edge_at)),
            Aabb::from_corners(corner(along_min, edge_at), corner(along_max, far)),
        )
    };
    Ok(Plan {
        element,
        branch,
        lowest,
        feed_arm,
        feed_line,
        short,
        vias,
        strip,
        ground,
    })
}

pub(crate) fn part<'a>(
    board: &'a copperweft_model::Board,
    name: &str,
) -> Option<&'a copperweft_model::Track> {
    board.tracks.values().find(|t| {
        t.provenance.is_made_with(crate::layout::ANTENNA_MARK)
            && t.provenance
                .rationale
                .as_deref()
                .is_some_and(|r| r.split_once(" (").is_some_and(|(label, _)| label == name))
    })
}
pub(crate) fn generated_tie(board: &copperweft_model::Board) -> Option<copperweft_rules::NetTie> {
    let element = part(board, "radiating element")?;
    let short = part(board, "short")?;
    let root = *element.points.first()?;
    if short.points.first() != Some(&root) {
        return None;
    }
    let feed = &board.netlist.get(element.net?)?.name;
    let ground = &board.netlist.get(short.net?)?.name;
    Some(
        copperweft_rules::NetTie::new(feed, ground).at(copperweft_rules::TiePlace {
            x: root.x,
            y: root.y,
            // The clearance may have changed since the antenna was drawn.
            radius: short
                .provenance
                .rationale
                .as_deref()
                .and_then(|r| r.strip_prefix("short (radius_nm="))
                .and_then(|r| r.split_once(','))
                .and_then(|(n, _)| n.parse::<i64>().ok())
                .map_or(element.width + TIP_MARGIN, Nm::new),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mm(text: &str) -> Nm {
        Nm::parse(text, copperweft_units::Unit::Mm).expect("a length")
    }

    fn board() -> Aabb {
        Aabb::from_corners(
            Point::new(mm("-15"), mm("-15")),
            Point::new(mm("15"), mm("15")),
        )
    }

    fn spec() -> AntennaSpec {
        AntennaSpec {
            pattern: Pattern::InvertedF,
            branch_length: default_branch(),
            edge: Edge::Left,
            strip: mm("7"),
            short_at: mm("-6.4"),
            toward_positive: true,
            height: mm("5"),
            length: mm("19"),
            feed_gap: mm("2.4"),
            width: mm("1.2"),
            feed_to: "C11.1".into(),
            feed_width: mm("0.3"),
            ground_vias: 2,
            ground_net: "GND".into(),
            source: "test".into(),
        }
    }

    fn path_length(points: &[Point]) -> Nm {
        points
            .windows(2)
            .map(|pair| pair[0].distance(pair[1]))
            .fold(Nm::ZERO, |sum, one| sum + one)
    }

    /// ★ The element is one straight line parallel to the GND edge, with the length that was asked for.
    ///
    /// The widely copied inverted-F antennas (TI DN007, Infineon AN91445, NXP
    /// AN2731) all have a straight long side. A shape bent partway is in no
    /// dimension table.
    #[test]
    fn the_element_is_one_straight_line_parallel_to_the_ground_edge() {
        let plan = plan(&spec(), board(), Point::new(mm("-6"), mm("-3"))).expect("fits");
        assert_eq!(plan.element.len(), 2, "has a bend: {:?}", plan.element);
        assert_eq!(
            plan.element[0].x, plan.element[1].x,
            "not parallel to the edge"
        );
        assert_eq!(path_length(&plan.element), mm("19"));
        // Exactly `height` away from the edge (x = -8)
        assert_eq!(plan.element[0].x, mm("-8") - mm("5"));
    }

    /// The short crosses the GND edge into the zone, and the element and the feed arm stay inside the strip.
    #[test]
    fn the_short_reaches_into_the_ground_and_the_rest_stays_in_the_strip() {
        let plan = plan(&spec(), board(), Point::new(mm("-6"), mm("-3"))).expect("fits");
        let edge = mm("-8");
        assert!(plan.short[1].x > edge, "the short does not cross the edge");
        assert!(
            plan.vias.iter().all(|via| via.x > edge),
            "a via is inside the strip"
        );
        assert!(
            plan.element
                .iter()
                .chain(&plan.feed_arm)
                .all(|point| point.x < edge),
            "the element or the feed arm is on the GND side"
        );
        assert_eq!(plan.strip.max().x, edge);
        assert_eq!(plan.ground.min().x, edge);
    }

    /// A length that does not fit is refused (a shrunk shape is a different antenna).
    #[test]
    fn an_element_that_runs_off_the_board_is_refused() {
        let mut long = spec();
        long.length = mm("25");
        let why = plan(&long, board(), Point::ORIGIN).expect_err("runs off the board");
        assert!(
            why.iter().any(|line| line.contains("runs off the board")),
            "{why:?}"
        );
    }

    /// Dimensions with no source written are refused.
    #[test]
    fn dimensions_without_a_source_are_refused() {
        let mut bare = spec();
        bare.source = " ".into();
        let why = plan(&bare, board(), Point::ORIGIN).expect_err("no source");
        assert!(why.iter().any(|line| line.contains("source")), "{why:?}");
    }

    /// Whichever edge it is placed on, the element stays inside the board.
    #[test]
    fn wide_feed_leaving_the_strip_can_meet_the_root() {
        let mut s = spec();
        s.pattern = Pattern::FoldedMonopole;
        s.height = mm("1.4");
        s.width = mm("0.3");
        s.feed_width = mm("1");
        assert!(plan(&s, board(), Point::new(mm("-3"), s.short_at)).is_ok());
    }
    #[test]
    fn secondary_arm_can_be_longer_without_a_root_short() {
        let mut s = spec();
        s.pattern = Pattern::BranchedMonopole;
        s.width = mm("1");
        s.height = mm("3");
        s.length = mm("6");
        assert!(plan(&s, board(), Point::new(mm("-3"), s.short_at)).is_ok());
        assert!(plan(&s, board(), Point::new(mm("-7"), mm("6"))).is_err());
    }
    #[test]
    fn folded_tip_cannot_short_to_the_feed_line() {
        let mut s = spec();
        s.pattern = Pattern::FoldedMonopole;
        s.height = mm("2");
        s.width = mm("0.5");
        assert!(
            plan(&s, board(), Point::new(mm("-7"), mm("10")))
                .err()
                .unwrap()
                .join(" ")
                .contains("feed line")
        );
    }
    #[test]
    fn monopoles_start_at_feed_and_keep_path_length() {
        for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
            for pattern in [
                Pattern::InvertedL,
                Pattern::FoldedMonopole,
                Pattern::Meander,
                Pattern::BranchedMonopole,
            ] {
                for toward_positive in [false, true] {
                    let mut s = spec();
                    s.edge = edge;
                    s.pattern = pattern;
                    s.toward_positive = toward_positive;
                    s.short_at = mm(if toward_positive { "-7" } else { "7" });
                    let a = plan(&s, board(), Point::ORIGIN).unwrap();
                    assert!(a.vias.is_empty() && a.short.is_empty());
                    assert_eq!(a.element[0], a.feed_arm[0]);
                    assert_eq!(path_length(&a.element), s.length);
                    if pattern == Pattern::BranchedMonopole {
                        assert_eq!(path_length(&a.branch), s.branch_length);
                    }
                    if pattern == Pattern::Meander {
                        assert_eq!(a.element.len(), 6);
                    }
                    assert!(a.element.iter().all(|p| a.strip.contains(*p)));
                }
            }
        }
        let mut s = spec();
        s.pattern = Pattern::FoldedMonopole;
        s.height = mm("2");
        assert!(plan(&s, board(), Point::ORIGIN).is_err());
    }

    #[test]
    fn every_edge_keeps_the_element_inside_the_board() {
        for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
            let mut one = spec();
            one.edge = edge;
            let plan = plan(&one, board(), Point::ORIGIN).expect("fits");
            for point in plan.element.iter().chain(&plan.feed_arm) {
                assert!(board().contains(*point), "{edge:?}: {point:?}");
                assert!(
                    plan.strip.contains(*point),
                    "{edge:?}: outside the strip {point:?}"
                );
            }
            assert!(
                plan.vias.iter().all(|via| plan.ground.contains(*via)),
                "{edge:?}: a via is not on the GND side"
            );
        }
    }
}
