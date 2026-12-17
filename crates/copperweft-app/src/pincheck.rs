//! Compare complete per-part tables supplied from the datasheet with the
//! actual footprint, symbol and netlist. No assumptions about NC names.
use crate::App;
use copperweft_model::PinRef;
use serde_json::{Value, json};
use std::collections::BTreeSet;

impl App {
    pub(crate) fn pin_issues(&self) -> Vec<Value> {
        let mut issues = Vec::new();
        let mut seen = BTreeSet::new();
        for table in &self.rules.pin_tables {
            let r = &table.reference;
            let mut problem = |pin: &str, reason: &str| {
                issues.push(json!({"reference":r,"pad":pin,"error":reason,"source":table.source,"page":table.page}))
            };
            if !seen.insert(r) {
                problem("", "duplicate_table");
            }
            if table.source.trim().is_empty()
                || table.page.trim().is_empty()
                || table.pins.is_empty()
            {
                problem("", "incomplete_table");
            }
            let Some((_, c)) = self.board.component_by_reference(r) else {
                problem("", "missing_component");
                continue;
            };
            if table.mpn.trim().is_empty()
                || c.sourcing.as_ref().and_then(|s| s.mpn.as_ref()) != Some(&table.mpn)
            {
                problem("", "part_number");
            }
            let Some(fp) = self.board.footprint_of(c) else {
                problem("", "missing_footprint");
                continue;
            };
            let pads = fp
                .pads
                .iter()
                .filter(|p| p.kind.is_connectable() && !p.name.trim().is_empty())
                .map(|p| p.name.as_str())
                .collect::<BTreeSet<_>>();
            let symbol = self.symbol_of(r);
            let mut covered = BTreeSet::new();
            for p in &table.pins {
                let pad = p.pad.as_str();
                if !covered.insert(pad) {
                    problem(pad, "duplicate_pin");
                }
                if !pads.contains(pad) {
                    problem(pad, "missing_pad");
                }
                if symbol
                    .and_then(|s| s.pin(pad))
                    .is_none_or(|pin| pin.name != p.function)
                {
                    problem(pad, "function");
                }
                let pin = PinRef::new(r, pad);
                let mut actual = self
                    .board
                    .netlist
                    .nets()
                    .filter(|n| n.find_pin(&pin).is_some());
                let first = actual.next();
                let ok = match p.connection.as_str() {
                    "unconnected" => first.is_none(),
                    value => value.strip_prefix("net:").is_some_and(|name| {
                        !name.trim().is_empty()
                            && first.is_some_and(|n| n.name == name)
                            && actual.next().is_none()
                    }),
                };
                if !ok {
                    problem(pad, "connection");
                }
            }
            let mut expected = pads;
            if let Some(sym) = symbol {
                expected.extend(sym.pins.iter().map(|p| p.number.as_str()));
            }
            expected.extend(
                self.board
                    .netlist
                    .nets()
                    .flat_map(|n| &n.pins)
                    .filter(|p| &p.pin.reference == r)
                    .map(|p| p.pin.pad.as_str()),
            );
            for missing in expected.difference(&covered) {
                problem(missing, "unverified_pin");
            }
        }
        issues
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{
        Board, Component, Footprint, Net, NetPin, Pad, PadShape, PinRole, Sourcing, Symbol,
        SymbolPin,
    };
    #[test]
    fn nc_must_be_disconnected_and_functions_must_match() {
        let mut b = Board::new();
        let fp = b.add_footprint(Footprint::new("IC").with_pads([Pad::smd(
            "1",
            PadShape::Circle {
                diameter: copperweft_units::Nm::new(100000),
            },
            Default::default(),
        )]));
        let pads = &mut b.footprints.get_mut(fp).unwrap().pads;
        let mut mechanical = pads[0].clone();
        mechanical.name.clear();
        pads.push(mechanical);
        let mut c = Component::new("U1", fp, Default::default());
        c.sourcing = Some(Sourcing {
            mpn: Some("ABC".into()),
            ..Default::default()
        });
        b.add_component(c);
        let mut app = App::with(b, None, String::new());
        let mut sym = Symbol::new("ABC");
        sym.pins.push(SymbolPin::new("1", "NC", PinRole::Passive));
        app.symbols.push(sym);
        app.rules.pin_tables=serde_json::from_value(json!([{"reference":"U1","mpn":"ABC","source":"rev A","page":"2","pins":[{"pad":"1","function":"NC","connection":"unconnected"}]}])).unwrap();
        assert!(app.pin_issues().is_empty());
        app.rules.pin_tables[0].pins[0].function.clear();
        assert_eq!(app.pin_issues()[0]["error"], "function");
        app.symbols
            .iter_mut()
            .find(|s| s.name == "ABC")
            .unwrap()
            .pins[0]
            .name
            .clear();
        assert!(app.pin_issues().is_empty());
        let mut n = Net::new("GND");
        n.pins.push(NetPin::new(PinRef::new("U1", "1")));
        app.board.netlist.add(n);
        assert_eq!(app.pin_issues()[0]["error"], "connection");
        app.rules.pin_tables[0].pins[0].connection = "net:GND".into();
        app.rules.pin_tables[0].pins[0].function = "VDD".into();
        assert_eq!(app.pin_issues()[0]["error"], "function");
    }
}
