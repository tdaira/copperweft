//! Reading back the Gerber files this crate writes.
//!
//! It exists to **verify our own output** (DESIGN.md, "Fabrication output"): write, read back,
//! and see whether the geometry matches. It therefore reads exactly what [`super::write_layer`]
//! produces — millimetres, the 3.4 format, circular apertures, straight segments, regions and
//! the X2 attributes the writer puts in — and answers [`GerberReadError::Unsupported`] to
//! anything else, naming the command. A command skipped is geometry that may be missing.

use copperweft_geom::{Contour, Point, Polygon};
use copperweft_units::{Nm, Unit};

use super::model::{Aperture, FileFunction, GerberLayer, Polarity, Primitive};
use super::writer::FORMAT;

/// Why reading failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GerberReadError {
    #[error("line {line}: a coordinate appeared before the coordinate format (%FS) was declared")]
    MissingFormat { line: usize },
    #[error("the file does not say what it is (%TF.FileFunction)")]
    MissingFileFunction,
    #[error("line {line}: undefined aperture D{code} was selected")]
    UnknownAperture { line: usize, code: u32 },
    #[error("line {line}: no aperture is selected")]
    NoApertureSelected { line: usize },
    #[error("line {line}: cannot parse the command {text:?}")]
    Malformed { line: usize, text: String },
    #[error("line {line}: unsupported feature: {feature}")]
    Unsupported { line: usize, feature: String },
    #[error("line {line}: cannot parse the coordinate: {source}")]
    Coord {
        line: usize,
        #[source]
        source: copperweft_units::CoordError,
    },
}

/// Reads Gerber text written by [`super::write_layer`].
pub fn read_layer(text: &str) -> Result<GerberLayer, GerberReadError> {
    Reader::new().run(text)
}

struct Reader {
    /// Whether `%FS` has been seen.
    format_declared: bool,
    apertures: std::collections::BTreeMap<u32, Aperture>,
    current: Option<Aperture>,
    polarity: Polarity,
    position: Point,
    function: Option<FileFunction>,
    /// The draw currently being assembled. Gathers consecutive D01s.
    stroke: Vec<Point>,
    /// The vertices of the region started with G36.
    region: Option<Vec<Point>>,
    /// The outer contours closed just before. A Clear region that comes next is absorbed as a hole.
    pending_regions: Vec<(Contour, Polarity)>,
    primitives: Vec<Primitive>,
}

impl Reader {
    fn new() -> Self {
        Self {
            format_declared: false,
            apertures: std::collections::BTreeMap::new(),
            current: None,
            polarity: Polarity::Dark,
            position: Point::ORIGIN,
            function: None,
            stroke: Vec::new(),
            region: None,
            pending_regions: Vec::new(),
            primitives: Vec::new(),
        }
    }

    fn run(mut self, text: &str) -> Result<GerberLayer, GerberReadError> {
        for (index, line) in text.lines().enumerate() {
            self.handle(line.trim(), index + 1)?;
        }
        self.flush_stroke();
        self.flush_regions();
        Ok(GerberLayer {
            function: self.function.ok_or(GerberReadError::MissingFileFunction)?,
            primitives: self.primitives,
        })
    }

    fn handle(&mut self, block: &str, line: usize) -> Result<(), GerberReadError> {
        if let Some(ext) = block.strip_prefix('%') {
            return self.handle_extended(ext.trim_end_matches('%').trim_end_matches('*'), line);
        }
        for command in block.split('*') {
            let command = command.trim();
            if command.is_empty() {
                continue;
            }
            self.handle_command(command, line)?;
        }
        Ok(())
    }

    fn handle_extended(&mut self, body: &str, line: usize) -> Result<(), GerberReadError> {
        let unsupported = |feature: String| GerberReadError::Unsupported { line, feature };
        if let Some(spec) = body.strip_prefix("FS") {
            let ours = format!(
                "LAX{i}{d}Y{i}{d}",
                i = FORMAT.int_digits,
                d = FORMAT.dec_digits
            );
            if spec != ours {
                return Err(unsupported(format!("the coordinate format {spec}")));
            }
            self.format_declared = true;
            return Ok(());
        }
        if let Some(unit) = body.strip_prefix("MO") {
            if unit != "MM" {
                return Err(unsupported(format!("the unit {unit}")));
            }
            return Ok(());
        }
        if let Some(rest) = body.strip_prefix("LP") {
            self.polarity = match rest {
                "D" => Polarity::Dark,
                "C" => Polarity::Clear,
                _ => return Err(unsupported(format!("the polarity {rest}"))),
            };
            return Ok(());
        }
        if let Some(rest) = body.strip_prefix("ADD") {
            return self.parse_aperture(rest, line);
        }
        if let Some(value) = body.strip_prefix("TF.FileFunction,") {
            self.function = Some(
                parse_file_function(value)
                    .ok_or_else(|| unsupported(format!("the file function {value}")))?,
            );
            return Ok(());
        }
        // The other attributes the writer emits carry no geometry
        const ATTRIBUTES: [&str; 3] = [
            "TF.GenerationSoftware,",
            "TF.CreationDate,",
            "TA.AperFunction,",
        ];
        if body == "TF.FilePolarity,Positive"
            || body == "TD"
            || ATTRIBUTES.iter().any(|known| body.starts_with(known))
        {
            return Ok(());
        }
        Err(unsupported(format!("the extended command %{body}*%")))
    }

    /// `10C,0.250000`: the D code, then a circle and its diameter.
    fn parse_aperture(&mut self, spec: &str, line: usize) -> Result<(), GerberReadError> {
        let malformed = || GerberReadError::Malformed {
            line,
            text: spec.to_owned(),
        };
        let split = spec
            .find(|c: char| !c.is_ascii_digit())
            .ok_or_else(malformed)?;
        let (code_text, rest) = spec.split_at(split);
        let code: u32 = code_text.parse().map_err(|_| malformed())?;
        let Some(diameter) = rest.strip_prefix("C,") else {
            return Err(GerberReadError::Unsupported {
                line,
                feature: format!("the aperture {rest}"),
            });
        };
        let diameter = Nm::parse(diameter.trim(), Unit::Mm).map_err(|_| malformed())?;
        self.apertures.insert(code, Aperture::circle(diameter));
        Ok(())
    }

    fn handle_command(&mut self, command: &str, line: usize) -> Result<(), GerberReadError> {
        if command == "G36" {
            self.flush_stroke();
            self.region = Some(Vec::new());
            return Ok(());
        }
        if command == "G37" {
            self.close_region();
            return Ok(());
        }
        if command.starts_with("G04") || command == "G01" {
            return Ok(());
        }
        if command.starts_with("G02") || command.starts_with("G03") {
            return Err(GerberReadError::Unsupported {
                line,
                feature: "circular interpolation (G02/G03)".into(),
            });
        }
        if command == "M02" {
            return Ok(());
        }
        // Aperture selection (Dnn, nn >= 10)
        if let Some(rest) = command.strip_prefix('D')
            && let Ok(code) = rest.parse::<u32>()
            && code >= 10
        {
            self.flush_stroke();
            let aperture = self
                .apertures
                .get(&code)
                .copied()
                .ok_or(GerberReadError::UnknownAperture { line, code })?;
            self.current = Some(aperture);
            return Ok(());
        }
        // Drawing commands with coordinates
        if command.starts_with('X') || command.starts_with('Y') {
            return self.handle_move(command, line);
        }
        Err(GerberReadError::Unsupported {
            line,
            feature: format!("the command {command}"),
        })
    }

    fn handle_move(&mut self, command: &str, line: usize) -> Result<(), GerberReadError> {
        if !self.format_declared {
            return Err(GerberReadError::MissingFormat { line });
        }

        let unsupported = || GerberReadError::Unsupported {
            line,
            feature: format!("the command {command}"),
        };
        let mut x = None;
        let mut y = None;
        let mut op = None;
        let mut chars = command.char_indices().peekable();
        while let Some((start, ch)) = chars.next() {
            match ch {
                'X' | 'Y' => {
                    let value_start = start + 1;
                    let mut end = command.len();
                    for (i, c) in command[value_start..].char_indices() {
                        if !matches!(c, '0'..='9' | '-' | '+') {
                            end = value_start + i;
                            break;
                        }
                    }
                    let raw = &command[value_start..end];
                    let value = FORMAT
                        .decode(raw)
                        .map_err(|source| GerberReadError::Coord { line, source })?;
                    if ch == 'X' {
                        x = Some(value);
                    } else {
                        y = Some(value);
                    }
                    while chars.peek().is_some_and(|&(i, _)| i < end) {
                        chars.next();
                    }
                }
                'D' => {
                    let rest: String = command[start + 1..]
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect();
                    op = rest.parse::<u32>().ok();
                    for _ in 0..rest.len() {
                        chars.next();
                    }
                }
                // Arc offsets (I, J) and anything else the writer never puts in a move
                _ => return Err(unsupported()),
            }
        }

        let target = Point::new(x.unwrap_or(self.position.x), y.unwrap_or(self.position.y));

        match op {
            Some(1) => {
                if let Some(region) = self.region.as_mut() {
                    region.push(target);
                } else {
                    if self.stroke.is_empty() {
                        self.stroke.push(self.position);
                    }
                    self.stroke.push(target);
                }
            }
            Some(2) => {
                if let Some(region) = self.region.as_mut() {
                    region.push(target);
                } else {
                    self.flush_stroke();
                }
            }
            Some(3) => {
                self.flush_stroke();
                let aperture = self
                    .current
                    .ok_or(GerberReadError::NoApertureSelected { line })?;
                // Settle the zones first. **Gerber compositing depends on order**, so
                // moving the pending zones to the back changes what a Clear-polarity cut-out acts on.
                self.flush_regions();
                self.primitives.push(Primitive::Flash {
                    aperture,
                    at: target,
                    polarity: self.polarity,
                });
            }
            // The writer always says which operation a coordinate is for
            _ => return Err(unsupported()),
        }

        self.position = target;
        Ok(())
    }

    fn flush_stroke(&mut self) {
        if self.stroke.len() >= 2
            && let Some(aperture) = self.current
        {
            self.flush_regions();
            self.primitives.push(Primitive::Draw {
                aperture,
                points: core::mem::take(&mut self.stroke),
                polarity: self.polarity,
            });
        }
        self.stroke.clear();
    }

    fn close_region(&mut self) {
        let Some(points) = self.region.take() else {
            return;
        };
        let contour = Contour::from_points(points);
        if contour.is_valid() {
            self.pending_regions.push((contour, self.polarity));
        }
    }

    /// Assembles the pending regions into outer contours and holes, then outputs them.
    ///
    /// Gerber expresses this as a plain sequence, "Dark for the outer contour, Clear for the cut-out", so
    /// it has to be restored to the outer contour + holes of a [`Polygon`].
    ///
    /// What is pending is **settled when a drawing other than a zone arrives**.
    /// Holding it until the end changes the order things come out in,
    /// and what was written no longer matches the original when read back.
    fn flush_regions(&mut self) {
        if self.pending_regions.is_empty() {
            return;
        }
        let regions = core::mem::take(&mut self.pending_regions);
        let mut current: Option<Polygon> = None;

        for (contour, polarity) in regions {
            match polarity {
                Polarity::Dark => {
                    if let Some(polygon) = current.take() {
                        self.primitives.push(Primitive::Region {
                            polygon,
                            polarity: Polarity::Dark,
                        });
                    }
                    current = Some(Polygon::new(contour));
                }
                Polarity::Clear => match current.as_mut() {
                    // If the outer contour just before contains it, absorb it as a hole
                    Some(polygon)
                        if polygon
                            .outer()
                            .contains_point(contour.points()[0])
                            .is_inside_or_boundary() =>
                    {
                        polygon.add_hole(contour);
                    }
                    _ => {
                        self.primitives.push(Primitive::Region {
                            polygon: Polygon::new(contour),
                            polarity: Polarity::Clear,
                        });
                    }
                },
            }
        }

        if let Some(polygon) = current {
            self.primitives.push(Primitive::Region {
                polygon,
                polarity: Polarity::Dark,
            });
        }
    }
}

/// The value of `%TF.FileFunction` as [`FileFunction::attribute_value`] writes it.
///
/// A copper file names its own layer but not how many there are, so `total` is
/// the layer's own number.
fn parse_file_function(value: &str) -> Option<FileFunction> {
    let parts: Vec<&str> = value.split(',').collect();
    let top = parts.get(1) != Some(&"Bot");
    match parts.first().copied() {
        Some("Copper") => {
            let index = parts.get(1)?.strip_prefix('L')?.parse().ok()?;
            Some(FileFunction::Copper {
                index,
                total: index,
            })
        }
        Some("Soldermask") => Some(FileFunction::SolderMask { top }),
        Some("Solderpaste") => Some(FileFunction::SolderPaste { top }),
        Some("Legend") => Some(FileFunction::Legend { top }),
        Some("Profile") => Some(FileFunction::Profile),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::writer::{GerberOptions, write_layer};
    use super::*;
    use copperweft_geom::Aabb;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    #[test]
    fn flashes_become_pads() {
        let text = "\
%TF.FileFunction,Copper,L1,Top*%
%MOMM*%
%FSLAX34Y34*%
%ADD10C,0.600000*%
D10*
X10000Y20000D03*
X30000Y20000D03*
M02*
";
        let layer = read_layer(text).unwrap();
        assert_eq!(layer.primitives.len(), 2);
        assert!(matches!(layer.primitives[0], Primitive::Flash { .. }));
        assert_eq!(layer.primitives[0].bounds().center(), p("1", "2"));
    }

    #[test]
    fn regions_with_holes_are_reassembled() {
        // The structure of an inner-layer GND plane
        let text = "\
%TF.FileFunction,Copper,L1,Top*%
%MOMM*%
%FSLAX34Y34*%
%LPD*%
G36*
X0Y0D02*
X100000Y0D01*
X100000Y100000D01*
X0Y100000D01*
X0Y0D01*
G37*
%LPC*%
G36*
X40000Y40000D02*
X60000Y40000D01*
X60000Y60000D01*
X40000Y60000D01*
X40000Y40000D01*
G37*
M02*
";
        let layer = read_layer(text).unwrap();
        assert_eq!(
            layer.primitives.len(),
            1,
            "outer contour + hole make one Region"
        );
        let Primitive::Region { polygon, polarity } = &layer.primitives[0] else {
            panic!("should be a Region");
        };
        assert_eq!(*polarity, Polarity::Dark);
        assert_eq!(polygon.holes().len(), 1);
        assert_eq!(polygon.outer().aabb().width(), mm("10").unwrap());
        assert_eq!(polygon.holes()[0].aabb().width(), mm("2").unwrap());
    }

    #[test]
    fn coordinates_are_modal() {
        // Giving only X or only Y carries over the previous value
        let text = "\
%TF.FileFunction,Copper,L1,Top*%
%MOMM*%
%FSLAX34Y34*%
%ADD10C,0.150000*%
D10*
X0Y0D02*
X100000D01*
Y100000D01*
M02*
";
        let layer = read_layer(text).unwrap();
        let Primitive::Draw { points, .. } = &layer.primitives[0] else {
            panic!("should be a Draw");
        };
        assert_eq!(points[1], p("10", "0"));
        assert_eq!(points[2], p("10", "10"), "X is carried over");
    }

    #[test]
    fn arcs_are_reported_as_unsupported() {
        let text = "\
%TF.FileFunction,Copper,L1,Top*%
%MOMM*%
%FSLAX34Y34*%
%ADD10C,0.150000*%
D10*
X0Y0D02*
G03X10000Y10000I0J10000D01*
M02*
";
        assert!(matches!(
            read_layer(text),
            Err(GerberReadError::Unsupported { .. })
        ));
    }

    #[test]
    fn undefined_aperture_is_an_error() {
        let text = "%TF.FileFunction,Copper,L1,Top*%\n%MOMM*%\n%FSLAX34Y34*%\nD42*\nM02*\n";
        assert!(matches!(
            read_layer(text),
            Err(GerberReadError::UnknownAperture { code: 42, .. })
        ));
    }

    #[test]
    fn the_file_function_is_read() {
        let text = "\
%TF.FileFunction,Copper,L2,Inr*%
%MOMM*%
%FSLAX34Y34*%
M02*
";
        let layer = read_layer(text).unwrap();
        assert_eq!(layer.function, FileFunction::Copper { index: 2, total: 2 });
    }

    // ── Does writing then reading match? (the round trip in DESIGN.md, "Fabrication output") ──

    fn round_trip(layer: &GerberLayer) -> GerberLayer {
        let text = write_layer(layer, &GerberOptions::default()).expect("write");
        read_layer(&text).expect("read")
    }

    #[test]
    fn draw_round_trips() {
        let mut layer = GerberLayer::new(FileFunction::Profile);
        layer.push(Primitive::Draw {
            aperture: Aperture::circle(mm("0.254").unwrap()),
            points: vec![p("-15", "-9.5"), p("-14.5", "-10"), p("15", "-10")],
            polarity: Polarity::Dark,
        });
        let back = round_trip(&layer);
        assert_eq!(back.primitives, layer.primitives);
    }

    #[test]
    fn flashes_round_trip() {
        let mut layer = GerberLayer::new(FileFunction::Copper { index: 1, total: 4 });
        for (i, aperture) in [
            Aperture::circle(mm("0.8").unwrap()),
            Aperture::circle(mm("0.45").unwrap()),
        ]
        .into_iter()
        .enumerate()
        {
            layer.push(Primitive::Flash {
                aperture,
                at: Point::from_nm(i64::try_from(i).unwrap() * 2_000_000, 1_000_000),
                polarity: Polarity::Dark,
            });
        }
        let back = round_trip(&layer);
        assert_eq!(back.primitives, layer.primitives);
    }

    #[test]
    fn region_with_hole_round_trips() {
        let outer = Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("10", "10")));
        let hole = Contour::from_aabb(Aabb::from_corners(p("4", "4"), p("6", "6")));
        let mut layer = GerberLayer::new(FileFunction::Copper { index: 2, total: 4 });
        layer.push(Primitive::Region {
            polygon: Polygon::with_holes(outer, [hole]),
            polarity: Polarity::Dark,
        });

        let back = round_trip(&layer);
        assert_eq!(back.primitives.len(), 1);
        let Primitive::Region { polygon, .. } = &back.primitives[0] else {
            panic!("should be a Region");
        };
        assert_eq!(polygon.holes().len(), 1);
        assert_eq!(polygon.area_2x(), 2 * 96 * 1_000_000i128.pow(2));
    }

    /// A file that is not one of ours is refused, not half read.
    #[test]
    fn what_the_writer_does_not_produce_is_refused() {
        for text in [
            "%TF.FileFunction,Profile,NP*%\n%MOIN*%\n",
            "%TF.FileFunction,Profile,NP*%\n%FSTAX24Y24*%\n",
            "%TF.FileFunction,Profile,NP*%\n%ADD10R,0.600000X0.300000*%\n",
            "%TF.FileFunction,Drawing*%\n",
        ] {
            assert!(
                matches!(read_layer(text), Err(GerberReadError::Unsupported { .. })),
                "{text}"
            );
        }
        assert_eq!(
            read_layer("%MOMM*%\n%FSLAX34Y34*%\nM02*\n"),
            Err(GerberReadError::MissingFileFunction)
        );
    }

    /// ★ A command the reader does not know is refused by name, not skipped: a
    /// step-and-repeat, a mirror, an aperture macro or a quadrant mode skipped would
    /// read back as other copper than the file draws.
    #[test]
    fn a_command_the_writer_never_emits_is_refused_by_name() {
        let header =
            "%TF.FileFunction,Copper,L1,Top*%\n%MOMM*%\n%FSLAX34Y34*%\n%ADD10C,0.600000*%\nD10*\n";
        for (command, named) in [
            ("%SRX2Y1I5.0J0*%", "%SRX2Y1I5.0J0*%"),
            ("%LMX*%", "%LMX*%"),
            ("%AMDONUT*1,1,0.5,0,0*%", "%AMDONUT"),
            ("%TO.N,GND*%", "%TO.N,GND*%"),
            ("%TF.FilePolarity,Negative*%", "FilePolarity,Negative"),
            ("%LPX*%", "the polarity X"),
            ("G75*", "G75"),
            ("G74*", "G74"),
            ("M00*", "M00"),
            ("G01X10000Y10000D01*", "G01X10000Y10000D01"),
            ("X10000Y10000I500J0D01*", "X10000Y10000I500J0D01"),
            ("X10000Y10000*", "X10000Y10000"),
            ("D02*", "D02"),
        ] {
            let text = format!("{header}{command}\nM02*\n");
            match read_layer(&text) {
                Err(GerberReadError::Unsupported { line: 6, feature }) => {
                    assert!(feature.contains(named), "{command}: {feature}");
                }
                other => panic!("{command}: {other:?}"),
            }
        }
    }

    /// Every line the writer puts in a file is read: the comments and all the attributes.
    #[test]
    fn everything_the_writer_emits_is_accepted() {
        let mut layer = GerberLayer::new(FileFunction::Copper { index: 1, total: 4 });
        layer.push(Primitive::Flash {
            aperture: Aperture::circle(mm("0.6").unwrap()),
            at: p("1", "2"),
            polarity: Polarity::Dark,
        });
        let options = GerberOptions {
            creation_date: Some("2026-01-01T00:00:00Z".into()),
            ..GerberOptions::default()
        };
        let text = write_layer(&layer, &options).expect("write");
        for line in [
            "G04 ",
            "%TF.GenerationSoftware,",
            "%TF.CreationDate,",
            "%TF.FilePolarity,Positive*%",
            "%TA.AperFunction,",
            "%TD*%",
        ] {
            assert!(text.contains(line), "{line} is not written:\n{text}");
        }
        assert_eq!(
            read_layer(&text).expect("read").primitives,
            layer.primitives
        );
    }
}
