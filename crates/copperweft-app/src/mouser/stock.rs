//! Read-only supplier lookup for the same CLI used by the in-app assistant.
use super::{Estimate, Line, Quote, Supplier, cost, display, identifiable, order_count, quantity};
use crate::App;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const USAGE: &str =
    "board stock <mouser|digikey|both> [boards | part <manufacturer> <mpn> [quantity]]";

fn count(args: &[&str]) -> Result<u32, Vec<String>> {
    match args {
        [] => Ok(1),
        [n] => n
            .parse()
            .ok()
            .filter(|n| (1..=1_000_000).contains(n))
            .ok_or_else(|| vec!["expected an integer from 1 to 1000000".into()]),
        _ => Err(vec![USAGE.into()]),
    }
}

pub(crate) fn stock(app: &App, args: &[&str]) -> Result<Value, Vec<String>> {
    let Some((supplier, rest)) = args.split_first() else {
        return Err(vec![USAGE.into()]);
    };
    let sources: &[Supplier] = match *supplier {
        "mouser" => &[Supplier::Mouser],
        "digikey" => &[Supplier::DigiKey],
        "both" => &[Supplier::Mouser, Supplier::DigiKey],
        _ => return Err(vec![USAGE.into()]),
    };
    let mut estimate = Estimate::new(app);
    let single = if let ["part", maker, mpn, qty @ ..] = rest {
        let maker = maker.trim();
        let mpn = mpn.trim();
        if !identifiable(maker, mpn) || maker.chars().any(char::is_control) {
            return Err(vec![
                "provide an exact manufacturer and a single part number (3–40 bytes)".into(),
            ]);
        }
        estimate.lines = vec![Line {
            maker: maker.into(),
            mpn: mpn.into(),
            valid: true,
            refs: vec![],
            variant: String::new(),
        }];
        Some(count(qty)?)
    } else {
        estimate.boards = count(rest)?;
        None
    };
    let numbers = estimate.numbers();
    let results = std::thread::scope(|scope| {
        let handles: Vec<_> = sources
            .iter()
            .map(|&source| {
                let numbers = numbers.clone();
                scope.spawn(move || lookup(source, numbers))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("stock worker"))
            .collect::<Vec<_>>()
    });
    let mut suppliers = BTreeMap::new();
    let mut errors = vec![];
    for (quote, status) in results {
        let name = quote.supplier.name();
        if quote.done == 0 && !numbers.is_empty() {
            errors.push(format!("{name}: {status}"));
        }
        suppliers.insert(
            name,
            report(&estimate.lines, estimate.boards, single, &quote, status),
        );
    }
    if errors.len() == sources.len() {
        return Err(errors);
    }
    Ok(json!({"boards":if single.is_none(){Some(estimate.boards)}else{None},"suppliers":suppliers}))
}

fn lookup(source: Supplier, numbers: Vec<String>) -> (Quote, &'static str) {
    let mut q = Quote::new(source);
    if numbers.is_empty() {
        return (q, "no_valid_parts");
    }
    let key = match q.vault.saved_key() {
        Ok(key) => key,
        Err(reason) => return (q, reason),
    };
    q.start(numbers, key);
    if let Some(rx) = q.pending.take() {
        for reply in rx {
            q.receive(reply);
        }
    }
    let status = if q.failed || q.done != q.batches {
        if q.done == 0 {
            "lookup_failed"
        } else {
            "partial"
        }
    } else {
        "complete"
    };
    (q, status)
}

fn report(lines: &[Line], boards: u32, single: Option<u32>, q: &Quote, status: &str) -> Value {
    let mut totals = BTreeMap::<&str, u128>::new();
    let mut unpriced = 0;
    let rows: Vec<_> = lines
        .iter()
        .map(|line| {
            let needed =
                single.map_or_else(|| line.refs.len() as u64 * u64::from(boards), u64::from);
            let part = q.part(line, needed);
            let stock = part
                .and_then(|p| quantity(&p["AvailabilityInStock"]))
                .map(u64::from);
            let order = part.and_then(|p| order_count(p, needed));
            let state = match stock {
                _ if !line.valid => "unresolved",
                None => "unverified",
                Some(0) => "out_of_stock",
                Some(n) if n < needed => "short",
                Some(n) if order.is_some_and(|o| n < o) => "below_order_quantity",
                Some(_) => "sufficient",
            };
            let price=part.and_then(|p|cost(p,needed)).map(|c|{
 *totals.entry(c.currency).or_default()+=c.total();
 json!({"currency":c.currency,"unit":display(c.unit.into()),"total":display(c.total())})
 });
            if price.is_none() {
                unpriced += 1;
            }
            json!({"manufacturer":line.maker,"mpn":line.mpn,"refs":line.refs,"needed":needed,
 "stock":stock,"state":state,"short_by":stock.map(|n|needed.saturating_sub(n)),
 "order":order,"price":price})
        })
        .collect();
    let subtotals: BTreeMap<_, _> = totals
        .into_iter()
        .map(|(currency, n)| (currency, display(n)))
        .collect();
    json!({"status":status,"lines":rows,"unpriced":unpriced,"subtotals":subtotals})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mouser::{digikey, sample};

    fn line() -> Line {
        Line {
            maker: "Maker".into(),
            mpn: "ABC123".into(),
            variant: String::new(),
            refs: vec!["R1".into(), "R2".into()],
            valid: true,
        }
    }

    #[test]
    fn stock_distinguishes_minimum_order_shortages_and_unknowns() {
        let mut q = Quote::new(Supplier::Mouser);
        q.parts.push(sample());
        let calc = |q: &Quote, boards| report(&[line()], boards, None, q, "complete");
        let result = calc(&q, 3);
        let row = &result["lines"][0];
        assert_eq!(row["needed"], 6);
        assert_eq!(row["order"], 10);
        assert_eq!(row["short_by"], 4);
        assert_eq!(row["state"], "short");
        assert_eq!(result["subtotals"]["USD"], "12.5");
        assert_eq!(calc(&q, 1)["lines"][0]["state"], "below_order_quantity");
        q.parts[0]["AvailabilityInStock"] = json!(0);
        assert_eq!(calc(&q, 1)["lines"][0]["state"], "out_of_stock");
        q.parts[0]["Manufacturer"] = json!("Different maker");
        let unmatched = calc(&q, 1);
        assert!(unmatched["lines"][0]["stock"].is_null());
        assert!(unmatched["lines"][0]["short_by"].is_null());
        assert_eq!(unmatched["unpriced"], 1);
        assert_eq!(unmatched["subtotals"], json!({}));
    }
    #[test]
    fn stock_single_part_uses_requested_quantity_and_package() {
        let mut q = Quote::new(Supplier::DigiKey);
        q.parts.push(digikey::sample());
        let r = report(&[line()], 1, Some(6), &q, "complete");
        assert_eq!(r["lines"][0]["state"], "sufficient");
        assert_eq!(r["lines"][0]["stock"], 20);
        assert_eq!(r["subtotals"]["JPY"], "39");
    }
    #[test]
    fn stock_rejects_invalid_requests_before_accessing_credentials() {
        let app = App::open(None, true);
        for args in [
            &[][..],
            &["other"],
            &["both", "0"],
            &["mouser", "1000001"],
            &["mouser", "part", "TBD", "ABC"],
            &["both", "part", "Maker", "ABC|DEF"],
            &["digikey", "part", "Maker", "ABC", "-1"],
        ] {
            assert!(stock(&app, args).is_err_and(|e| !e.join(" ").contains("credentials")));
        }
        assert_eq!(
            stock(&app, &["both", "part", "Maker", "ABC"]).unwrap_err(),
            [
                "Mouser: missing_credentials",
                "DigiKey: missing_credentials"
            ]
        );
    }
    #[test]
    fn stock_skips_dnp_and_unresolved_lines() {
        let mut app = App::open(None, true);
        for (i, c) in app.board.components.values_mut().enumerate() {
            c.dnp = i != 0;
            c.sourcing = None;
        }
        let result = stock(&app, &["mouser", "3"]).unwrap();
        assert_eq!(result["boards"], 3);
        let r = &result["suppliers"]["Mouser"];
        assert_eq!(r["status"], "no_valid_parts");
        assert_eq!(r["lines"].as_array().unwrap().len(), 1);
        assert_eq!(r["lines"][0]["state"], "unresolved");
        assert_eq!(r["lines"][0]["needed"], 3);
    }
}
