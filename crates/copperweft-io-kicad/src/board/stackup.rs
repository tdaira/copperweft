use super::{Node, Result, Stackup, field, length, word};
use copperweft_model::SurfaceFinish;

// KiCad 9 numbers B.Cu before the inner layers. Physical order is
// F.Cu, In1.Cu, ..., B.Cu, independent of the optional display names.
pub(super) fn read(root: &Node) -> Result<Stackup> {
    let layers = field(root, "layers")?
        .items()
        .iter()
        .filter_map(|l| word(l, 1))
        .filter(|s| s.ends_with(".Cu"))
        .collect::<Vec<_>>();
    let count = layers.len();
    if !(2..=Stackup::MAX_LAYERS as usize).contains(&count) || !count.is_multiple_of(2) {
        return Err(format!("unsupported copper layer count {count}"));
    }
    let mut stack = Stackup::standard(u8::try_from(count).map_err(|_| "too many layers")?);
    for (i, name) in layers.iter().enumerate() {
        let expected = if i == 0 {
            "F.Cu".into()
        } else if i + 1 == count {
            "B.Cu".into()
        } else {
            format!("In{i}.Cu")
        };
        if *name != expected {
            return Err(format!("expected layer {expected}, got {name}"));
        }
        stack.copper[i].name = expected;
    }
    let Some(spec) = root.get("setup").and_then(|s| s.get("stackup")) else {
        return Ok(stack);
    };
    let mut pos = 0usize;
    for row in spec.all("layer") {
        let name = word(row, 1).ok_or("missing stackup layer name")?;
        if matches!(
            name,
            "F.SilkS" | "B.SilkS" | "F.Mask" | "B.Mask" | "F.Paste" | "B.Paste"
        ) {
            continue;
        }
        let kind = word(field(row, "type")?, 1).ok_or("missing layer type")?;
        let mut plies = row.items().split(|v| v.word() == Some("addsublayer"));
        let first = Node::List(plies.next().unwrap_or_default().to_vec());
        if first.all("thickness").count() != 1 {
            return Err(format!("expected one thickness for {name}"));
        }
        let mut thickness = length(&first, "thickness")?;
        let mut sizes = vec![thickness.to_string()];
        for ply in plies {
            let mut rest = vec![Node::Atom("ply".into())];
            rest.extend_from_slice(ply);
            let rest = Node::List(rest);
            // Copperweft has a single permittivity and loss tangent per gap.
            // Only merge plies of the same material and electrical properties.
            if kind == "copper"
                || rest.all("thickness").count() != 1
                || ["material", "epsilon_r", "loss_tangent"]
                    .iter()
                    .any(|k| first.get(k) != rest.get(k))
            {
                return Err(format!(
                    "unsupported mixed or malformed sublayers in {name}"
                ));
            }
            let t = length(&rest, "thickness")?;
            sizes.push(t.to_string());
            thickness = copperweft_units::Nm::new(
                thickness
                    .as_nm()
                    .checked_add(t.as_nm())
                    .ok_or("stackup overflow")?,
            );
        }
        let i = pos / 2;
        if pos.is_multiple_of(2) {
            if kind != "copper" || layers.get(i).copied() != Some(name) {
                return Err(format!("unexpected stackup layer {name}"));
            }
            stack.copper[i].thickness = thickness;
        } else {
            if !matches!(kind, "core" | "prepreg") || name != format!("dielectric {}", i + 1) {
                return Err(format!("unexpected dielectric {name}"));
            }
            let d = stack.dielectrics.get_mut(i).ok_or("extra dielectric")?;
            d.thickness = thickness;
            d.name = match row.get("material").and_then(|m| word(m, 1)) {
                None | Some("") => kind.to_owned(),
                Some(material) => format!("{kind} {material}"),
            };
            if sizes.len() > 1 {
                d.name.push_str(&format!(" ({})", sizes.join(" + ")));
            }
            if let Some(e) = row.get("epsilon_r") {
                d.epsilon_r = e
                    .number(1)
                    .filter(|x| x.is_finite() && *x >= 1.)
                    .ok_or("invalid epsilon_r")?;
            }
            if let Some(loss) = row.get("loss_tangent") {
                d.loss_tangent = Some(
                    loss.number(1)
                        .filter(|x| x.is_finite() && *x >= 0.)
                        .ok_or("invalid loss_tangent")?,
                );
            }
        }
        pos += 1;
    }
    if pos != 2 * count - 1 {
        return Err("incomplete physical stackup".into());
    }
    stack.finish = match spec.get("copper_finish").and_then(|n| word(n, 1)) {
        None | Some("None" | "HAL SnPb" | "HASL") => SurfaceFinish::Hasl,
        Some("HAL lead-free" | "Lead-free HASL") => SurfaceFinish::LeadFreeHasl,
        Some("ENIG") => SurfaceFinish::Enig,
        Some("OSP") => SurfaceFinish::Osp,
        Some("Immersion silver") => SurfaceFinish::ImmersionSilver,
        Some("Immersion tin") => SurfaceFinish::ImmersionTin,
        Some(value) => return Err(format!("unsupported copper finish {value}")),
    };
    Ok(stack)
}
