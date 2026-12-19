//! Compare one populated board with the supplied supplier snapshots.
use crate::App;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn key(s: &str) -> String {
    s.trim().to_ascii_uppercase()
}
pub(crate) fn placeholder(s: &str) -> bool {
    matches!(
        key(s).as_str(),
        "" | "?" | "-" | "TBD" | "GENERIC" | "N/A" | "UNKNOWN" | "NONE" | "TBC" | "PLACEHOLDER"
    )
}

fn valid_date(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
    {
        return false;
    }
    let year = s[..4].parse::<u32>().unwrap_or(0);
    let month = s[5..7].parse::<u32>().unwrap_or(0);
    let day = s[8..].parse::<u32>().unwrap_or(0);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    year > 0 && (1..=last).contains(&day)
}
impl App {
    pub(crate) fn populated_bom(
        &self,
    ) -> BTreeMap<(String, String), Vec<&copperweft_model::Component>> {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for c in self.board.components.values().filter(|c| !c.dnp) {
            let source = c.sourcing.as_ref();
            let maker = source
                .and_then(|s| s.manufacturer.as_deref())
                .unwrap_or_default();
            let mpn = source.and_then(|s| s.mpn.as_deref()).unwrap_or_default();
            groups.entry((key(maker), key(mpn))).or_default().push(c);
        }
        groups
    }

    pub(crate) fn bom_issues(&self) -> Vec<Value> {
        let groups = self.populated_bom();
        let mut issues = vec![];
        for ((maker, mpn), parts) in groups {
            let variants = parts
                .iter()
                .map(|c| {
                    (
                        c.value.trim(),
                        self.board.footprint_of(c).map(|fp| key(&fp.name)),
                    )
                })
                .collect::<BTreeSet<_>>();
            let mut reasons = vec![];
            if placeholder(&maker) {
                reasons.push("missing_manufacturer");
            }
            if placeholder(&mpn) {
                reasons.push("missing_mpn");
            }
            if variants
                .iter()
                .any(|(_, p)| p.as_deref().is_none_or(placeholder))
            {
                reasons.push("missing_package");
            }
            if variants.len() > 1 && !placeholder(&mpn) {
                reasons.push("conflicting_value_or_package");
            }
            let quotes = self
                .rules
                .stock_quotes
                .iter()
                .filter(|q| key(&q.manufacturer) == maker && key(&q.mpn) == mpn)
                .collect::<Vec<_>>();
            match quotes.as_slice() {
                [] => reasons.push("missing_quote"),
                [q] => {
                    if placeholder(&q.supplier) || !valid_date(&q.checked_on) {
                        reasons.push("missing_evidence");
                    }
                    if u64::from(q.available) < parts.len() as u64 {
                        reasons.push("insufficient_stock");
                    }
                }
                _ => reasons.push("ambiguous_quote"),
            }
            if !reasons.is_empty() {
                let refs = parts.iter().map(|c| &c.reference).collect::<Vec<_>>();
                issues.push(json!({"manufacturer":maker,"mpn":mpn,"references":refs,"needed":parts.len(),"errors":reasons,"quotes":quotes}));
            }
        }
        issues
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{Board, Component, Footprint, Sourcing};
    #[test]
    fn quoted_quantity_excludes_dnp_and_conflicts_block_production() {
        assert!(!valid_date("2025-02-29"));
        assert!(valid_date("2024-02-29"));
        let mut b = Board::new();
        let fp = b.add_footprint(Footprint::new("0402"));
        for r in ["C1", "C2", "C3"] {
            let mut c = Component::new(r, fp, Default::default());
            c.value = "1mΩ".into();
            c.dnp = r == "C3";
            c.sourcing = Some(Sourcing {
                manufacturer: Some("Maker".into()),
                mpn: Some("ABC".into()),
                ..Default::default()
            });
            b.add_component(c);
        }
        let mut app = App::with(b, None, String::new());
        assert_eq!(app.bom_issues()[0]["needed"], 2);
        app.rules.require_quotes = true;
        app.rules.stock_quotes=serde_json::from_value(json!([{"manufacturer":"Maker","mpn":"ABC","supplier":"Shop","checked_on":"2026-12-01","available":1}])).unwrap();
        assert_eq!(app.bom_issues()[0]["errors"], json!(["insufficient_stock"]));
        app.rules.stock_quotes[0].available = 2;
        assert!(app.bom_issues().is_empty());
        app.board.components.values_mut().next().unwrap().value = "1MΩ".into();
        assert_eq!(
            app.bom_issues()[0]["errors"],
            json!(["conflicting_value_or_package"])
        );
        assert!(
            app.board_check()["fab_blocked_by"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["rule"] == "bom")
        );
    }
}
