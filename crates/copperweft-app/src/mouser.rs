//! Read-only, session-local BOM estimate. Never changes procurement sign-off.
mod digikey;
mod stock;
use crate::mouser_key::{Input, Supplier, Vault};
use crate::{App, procurement::placeholder, theme};
use copperweft_i18n::tr;
use eframe::egui;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
pub(crate) use stock::stock;

#[derive(PartialEq)]
struct Line {
    maker: String,
    mpn: String,
    variant: String,
    refs: Vec<String>,
    valid: bool,
}
fn identifiable(maker: &str, mpn: &str) -> bool {
    !placeholder(maker)
        && !placeholder(mpn)
        && (3..=40).contains(&mpn.len())
        && !mpn.contains('|')
        && !mpn.chars().any(char::is_control)
}
fn bom(app: &App) -> Vec<Line> {
    let mut lines = Vec::new();
    for ((maker, mpn), parts) in app.populated_bom() {
        // Generic catalogue labels often span several values or packages.
        // Preserve those requirements separately without guessing a SKU.
        let mut variants = BTreeMap::<_, Vec<_>>::new();
        for c in parts {
            let package = app.board.footprint_of(c).map_or("", |fp| fp.name.as_str());
            variants
                .entry((c.value.trim(), package))
                .or_default()
                .push(c.reference.clone());
        }
        let valid = identifiable(&maker, &mpn) && variants.len() == 1;
        for ((value, package), refs) in variants {
            lines.push(Line {
                maker: maker.clone(),
                mpn: mpn.clone(),
                variant: format!("{value}  {package}"),
                refs,
                valid,
            });
        }
    }
    lines
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default().trim()
}
fn quantity(v: &Value) -> Option<u32> {
    if let Some(n) = v.as_u64() {
        return n.try_into().ok();
    }
    text(v).parse().ok()
}

// Fixed-point millionths of one currency unit. Refuse ambiguous separators.
fn money(v: &Value) -> Option<u64> {
    let raw = v["RawPrice"].as_number().map(ToString::to_string);
    let printed = text(&v["Price"])
        .trim_matches(['$', '¥', '€', '£', '￥'])
        .trim();
    let s = raw.as_deref().unwrap_or(printed);
    let (whole, frac) = match (s.rfind('.'), s.rfind(',')) {
        (Some(dot), Some(comma)) => {
            let last = dot.max(comma);
            (&s[..last], &s[last + 1..])
        }
        (Some(dot), None) => (&s[..dot], &s[dot + 1..]),
        (None, Some(comma)) => {
            let (head, tail) = (&s[..comma], &s[comma + 1..]);
            if tail.len() == 3 && head != "0" {
                match text(&v["Currency"]) {
                    "JPY" | "USD" | "GBP" => (s, ""),
                    "EUR" if text(&v["Price"]).ends_with('€') => (head, tail),
                    _ => return None,
                }
            } else {
                (head, tail)
            }
        }
        (None, None) => (s, ""),
    };
    let mut groups = whole.split([',', '.', ' ', '\u{a0}', '\u{202f}']);
    let first = groups.next()?;
    let mut whole = first.to_owned();
    for group in groups {
        if first.len() > 3 || first.is_empty() || group.len() != 3 {
            return None;
        }
        whole.push_str(group);
    }
    if whole.is_empty()
        || frac.len() > 6
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    format!("{whole}{frac:0<6}").parse().ok().filter(|n| *n > 0)
}
fn display(n: u128) -> String {
    format!("{}.{:06}", n / 1_000_000, n % 1_000_000)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

struct Cost<'a> {
    order: u64,
    unit: u64,
    currency: &'a str,
}
impl Cost<'_> {
    fn total(&self) -> u128 {
        u128::from(self.order) * u128::from(self.unit)
    }
}
fn order_count(part: &Value, needed: u64) -> Option<u64> {
    let min = u64::from(quantity(&part["Min"])?);
    let multiple = u64::from(quantity(&part["Mult"]).filter(|n| *n > 0)?);
    needed.max(min).div_ceil(multiple).checked_mul(multiple)
}
fn cost(part: &Value, needed: u64) -> Option<Cost<'_>> {
    let order = order_count(part, needed)?;
    let mut best = None;
    for tier in part["PriceBreaks"].as_array()? {
        let threshold = u64::from(quantity(&tier["Quantity"])?);
        if threshold <= order && best.is_none_or(|(qty, _)| threshold > qty) {
            best = Some((threshold, tier));
        }
    }
    let (_, tier) = best?;
    let currency = text(&tier["Currency"]);
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    Some(Cost {
        order,
        unit: money(tier)?,
        currency,
    })
}

fn matched<'a>(line: &Line, parts: &'a [Value]) -> Option<&'a Value> {
    if !line.valid {
        return None;
    }
    let mut hits = parts.iter().filter(|p| {
        text(&p["ManufacturerPartNumber"]).eq_ignore_ascii_case(&line.mpn)
            && ["Manufacturer", "ActualMfrName"]
                .iter()
                .any(|k| text(&p[k]).eq_ignore_ascii_case(&line.maker))
    });
    let part = hits.next()?;
    hits.next().is_none().then_some(part)
}

enum Page {
    Complete(Vec<Value>),
    Truncated,
}

fn response(data: &[u8]) -> Option<Page> {
    let mut root: Value = serde_json::from_slice(data).ok()?;
    if !root["Errors"].is_null() && !root["Errors"].as_array()?.is_empty() {
        return None;
    }
    let results = &mut root["SearchResults"];
    let parts = results["Parts"].as_array_mut()?;
    let parts = std::mem::take(parts);
    if quantity(&results["NumberOfResult"])? as usize != parts.len() || parts.len() >= 50 {
        return Some(Page::Truncated);
    }
    Some(Page::Complete(parts))
}

// A partial response can hide a second match. Split only that batch, down
// to a single unverified part if necessary. Never total a partial match.
fn batch(
    mpns: &[String],
    request: &mut impl FnMut(&[String]) -> Option<Page>,
) -> Option<Vec<Value>> {
    match request(mpns)? {
        Page::Complete(parts) => Some(parts),
        Page::Truncated if mpns.len() <= 1 => Some(vec![]),
        Page::Truncated => {
            let (left, right) = mpns.split_at(mpns.len() / 2);
            let mut parts = batch(left, request)?;
            parts.extend(batch(right, request)?);
            Some(parts)
        }
    }
}

fn search(key: &str, mpns: &[String]) -> Option<Page> {
    if !crate::mouser_key::valid(key) {
        return None;
    }
    let body = json!({"SearchByPartRequest":{"mouserPartNumber":mpns.join("|"),"partSearchOptions":"Exact"}});
    let config = format!("url = \"https://api.mouser.com/api/v1/search/partnumber?apiKey={key}\"");
    response(&curl(
        &config,
        &[
            "--fail",
            "--header",
            "Content-Type: application/json",
            "--data-raw",
            &body.to_string(),
        ],
    )?)
}
fn curl(config: &str, args: &[&str]) -> Option<Vec<u8>> {
    let mut child = Command::new("curl")
        .args([
            "-q",
            "--silent",
            "--max-time",
            "20",
            "--max-filesize",
            "4194304",
            "--globoff",
            "--config",
            "-",
        ])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let sent = writeln!(child.stdin.take()?, "{config}").is_ok();
    let out = child.wait_with_output().ok()?;
    (sent && out.status.success()).then_some(out.stdout)
}
enum Reply {
    Started,
    Finished(Option<Vec<Value>>),
}
pub(crate) struct Estimate {
    lines: Vec<Line>,
    boards: u32,
    quotes: Box<[Quote; 2]>,
}
#[derive(Default)]
struct Quote {
    supplier: Supplier,
    enabled: bool,
    key: Input,
    vault: Vault,
    parts: Vec<Value>,
    pending: Option<mpsc::Receiver<Reply>>,
    failed: bool,
    batches: usize,
    done: usize,
}
impl Quote {
    fn new(supplier: Supplier) -> Self {
        Self {
            supplier,
            enabled: supplier == Supplier::Mouser,
            vault: Vault::new(supplier),
            ..Default::default()
        }
    }
    fn busy(&self) -> bool {
        self.pending.is_some() || self.vault.busy()
    }
    fn check(&mut self, mpns: Vec<String>) {
        self.parts.clear();
        self.failed = false;
        self.done = 0;
        self.vault.clear_notice();
        if self.key.empty() {
            self.vault.load();
        } else if let Some(key) = self.key.value(self.supplier) {
            self.start(mpns, key);
        } else {
            self.failed = true;
        }
    }
    fn start(&mut self, mpns: Vec<String>, key: String) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        if self.supplier == Supplier::DigiKey {
            self.batches = mpns.len();
            std::thread::spawn(move || digikey::run(key, mpns, tx));
            return;
        }
        self.batches = mpns.len().div_ceil(10);
        std::thread::spawn(move || {
            static NEXT: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
            for chunk in mpns.chunks(10) {
                let result = batch(chunk, &mut |numbers| {
                    // One request per two seconds across successive dialogs.
                    let mut next = NEXT.lock().ok()?;
                    if let Some(at) = *next {
                        std::thread::sleep(at.saturating_duration_since(Instant::now()));
                    }
                    tx.send(Reply::Started).ok()?;
                    *next = Some(Instant::now() + Duration::from_millis(2050));
                    drop(next);
                    search(&key, numbers)
                });
                let failed = result.is_none();
                if tx.send(Reply::Finished(result)).is_err() || failed {
                    return;
                }
            }
        });
    }
    fn receive(&mut self, reply: Reply) {
        match reply {
            Reply::Started => {}
            Reply::Finished(Some(parts)) => {
                self.parts.extend(parts);
                self.done += 1;
            }
            Reply::Finished(None) => self.failed = true,
        }
    }
    fn poll(&mut self, ui: &egui::Ui) {
        while let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(reply) => self.receive(reply),
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(200));
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.failed |= self.done != self.batches;
                    self.pending = None;
                }
            }
        }
    }
    fn part(&self, line: &Line, needed: u64) -> Option<&Value> {
        let p = matched(line, &self.parts)?;
        match self.supplier {
            Supplier::Mouser => Some(p),
            Supplier::DigiKey => digikey::offer(p, needed),
        }
    }
}
impl Estimate {
    pub(crate) fn new(app: &App) -> Self {
        Self {
            lines: bom(app),
            boards: 1,
            quotes: Box::new([Quote::new(Supplier::Mouser), Quote::new(Supplier::DigiKey)]),
        }
    }
    fn numbers(&self) -> Vec<String> {
        self.lines
            .iter()
            .filter(|l| l.valid)
            .map(|l| l.mpn.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub(crate) fn show(&mut self, app: &App, ui: &mut egui::Ui) {
        if self.lines != bom(app) {
            *self = Self::new(app);
        }
        let mpns = self.numbers();
        for q in self.quotes.iter_mut() {
            q.poll(ui);
            if let Some(key) = q.vault.poll(ui, &mut q.key) {
                q.start(mpns.clone(), key);
            }
            if q.vault.settings {
                q.vault.show(ui);
                if ui.button(tr!("Close report")).clicked() {
                    ui.close();
                }
                return;
            }
        }
        let busy = self.quotes.iter().any(Quote::busy);
        ui.horizontal_wrapped(|ui| {
            ui.heading(tr!("Mouser / DigiKey estimate"));
            ui.label(tr!("Boards"));
            ui.add(egui::DragValue::new(&mut self.boards).range(1..=1_000_000));
            if ui
                .add_enabled(
                    !busy && !mpns.is_empty() && self.quotes.iter().any(|q| q.enabled),
                    theme::primary(tr!("Check stock and prices")),
                )
                .clicked()
            {
                for q in self.quotes.iter_mut() {
                    if q.enabled {
                        q.check(mpns.clone());
                    }
                }
            }
        });
        theme::hint(
            ui,
            tr!("Only part numbers are sent to selected suppliers. Blank fields use saved keys."),
        );
        for q in self.quotes.iter_mut() {
            ui.push_id(q.supplier.name(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if ui.checkbox(&mut q.enabled, q.supplier.name()).changed() {
                            q.parts.clear();
                            q.failed = false;
                            q.vault.clear_notice();
                        }
                        if ui.button(q.supplier.settings()).clicked() {
                            q.vault.open();
                        }
                        ui.add_enabled_ui(q.enabled, |ui| {
                            if q.key.field(ui, q.supplier, false) {
                                q.parts.clear();
                                q.failed = false;
                                q.vault.clear_notice();
                            }
                        });
                    });
                    if q.pending.is_some() {
                        ui.spinner();
                        ui.label(format!("{} / {}", q.done, q.batches));
                    }
                });
                if q.enabled {
                    q.vault.status(ui);
                    if q.failed {
                        ui.colored_label(
                            theme::WARN,
                            tr!("Check API credentials, network and request limit."),
                        );
                    }
                }
            });
        }
        theme::hint(
            ui,
            tr!("Enter the manufacturer and exact part number to match a unique item."),
        );
        theme::hint(
            ui,
            tr!(
                "Stock indicates any availability. Prices include out-of-stock items and exclude shipping and tax."
            ),
        );
        let mut rows = Vec::new();
        for (index, q) in self.quotes.iter().enumerate().filter(|(_, q)| q.enabled) {
            let mut totals = BTreeMap::<&str, u128>::new();
            let mut missing = 0;
            let supplier_rows = self
                .lines
                .iter()
                .map(|line| {
                    let needed = line.refs.len() as u64 * u64::from(self.boards);
                    let part = q.part(line, needed);
                    let sku = part.map_or("", |p| text(&p["SKU"]));
                    let stock = part.and_then(|p| quantity(&p["AvailabilityInStock"]));
                    let price = part.and_then(|p| cost(p, needed));
                    if let Some(c) = &price {
                        *totals.entry(c.currency).or_default() += c.total();
                    } else {
                        missing += 1;
                    }
                    (
                        (index, q.supplier, sku, line),
                        needed,
                        stock,
                        part.and_then(|p| order_count(p, needed)),
                        price,
                    )
                })
                .collect::<Vec<_>>();
            ui.horizontal_wrapped(|ui| {
                ui.strong(q.supplier.name());
                if missing > 0 || totals.is_empty() {
                    ui.colored_label(
                        theme::WARN,
                        format!("{} {missing} / {}", tr!("Unpriced"), supplier_rows.len()),
                    );
                }
                let label = if missing == 0 && totals.len() == 1 {
                    tr!("Parts total")
                } else {
                    tr!("Subtotal")
                };
                for (currency, sum) in totals {
                    ui.strong(format!("{label}  {currency} {}", display(sum)));
                }
            });
            rows.extend(supplier_rows);
        }
        rows.sort_by_key(|((index, _, _, l), ..)| (&l.maker, &l.mpn, &l.variant, *index));
        ui.separator();
        egui::ScrollArea::both()
            .max_height((ui.ctx().content_rect().height() - 415.).clamp(95., 460.))
            .show(ui, |ui| {
                egui::Grid::new("mouser-lines")
                    .striped(true)
                    .spacing([14., 8.])
                    .show(ui, |ui| {
                        for title in [
                            tr!("Part number"),
                            tr!("Stock"),
                            tr!("Need / order"),
                            tr!("Unit price"),
                            tr!("Line total"),
                        ] {
                            ui.strong(title);
                        }
                        ui.end_row();
                        for ((_, supplier, sku, line), needed, stock, order, price) in rows {
                            ui.vertical(|ui| {
                                ui.set_width(156.);
                                ui.label(if line.mpn.is_empty() {
                                    "—"
                                } else {
                                    &line.mpn
                                });
                                ui.small(&line.maker);
                                if !line.valid {
                                    ui.small(&line.variant);
                                }
                                ui.add(egui::Label::new(line.refs.join(", ")).truncate())
                                    .on_hover_text(line.refs.join(", "));
                            });
                            ui.vertical(|ui| {
                                ui.set_width(137.);
                                ui.strong(supplier.name()).on_hover_text(sku);
                                if let Some(n) = stock {
                                    let n = u64::from(n);
                                    let label = if n == 0 {
                                        tr!("Out of stock")
                                    } else {
                                        tr!("In stock")
                                    };
                                    ui.colored_label(
                                        if n < order.unwrap_or(needed) {
                                            theme::WARN
                                        } else {
                                            theme::OK
                                        },
                                        format!("{label}  {n}"),
                                    );
                                    if n < needed {
                                        ui.colored_label(
                                            theme::DANGER,
                                            tr!("Short by {count}", count = needed - n),
                                        );
                                    } else if order.is_some_and(|qty| qty > n) {
                                        ui.colored_label(theme::WARN, tr!("Below order quantity"));
                                    }
                                } else {
                                    ui.colored_label(theme::TEXT_DIM, tr!("Unverified"));
                                }
                            });
                            ui.label(format!(
                                "{needed} / {}",
                                order.map_or_else(|| "—".into(), |n| n.to_string())
                            ));
                            if let Some(c) = price {
                                ui.label(format!("{} {}", c.currency, display(c.unit.into())));
                                ui.label(format!("{} {}", c.currency, display(c.total())));
                            } else {
                                ui.label("—");
                                ui.label("—");
                            }
                            ui.end_row();
                        }
                    });
            });
        if ui.button(tr!("Close report")).clicked() {
            ui.close();
        }
    }
}

#[cfg(test)]
pub(crate) fn sample() -> Value {
    json!({"Manufacturer":"Maker","ManufacturerPartNumber":"ABC123","AvailabilityInStock":"2","Min":"5","Mult":"5","PriceBreaks":[{"Quantity":10,"RawPrice":1.25,"Currency":"USD"},{"Quantity":1,"Price":"$2.10","Currency":"USD"}]})
}
#[cfg(test)]
impl Estimate {
    pub(crate) fn compare_fixture(&mut self) {
        self.quotes[1].enabled = true;
        self.quotes[1].parts.push(digikey::sample());
    }
    pub(crate) fn simulate(&mut self) {
        if self.quotes[0].parts.is_empty() {
            self.quotes[0].parts.push(sample());
            self.boards = 6;
        } else {
            let mut part = sample();
            part["AvailabilityInStock"] = json!("0");
            part["ManufacturerPartNumber"] = json!("XYZ456");
            self.quotes[0].parts.push(part);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mouser_unresolved_variants_remain_separate() {
        let mut app = App::open(None, true);
        for (i, c) in app.board.components.values_mut().enumerate() {
            c.dnp = i > 2;
            c.value = if i == 0 { "10k" } else { "1k" }.into();
            c.sourcing = Some(copperweft_model::Sourcing {
                manufacturer: Some("generic".into()),
                mpn: Some("R0402".into()),
                ..Default::default()
            });
        }
        let rows = bom(&app);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| !row.valid));
        assert_eq!(rows.iter().map(|r| r.refs.len()).sum::<usize>(), 3);
    }

    #[test]
    fn mouser_tiers_and_quantities() {
        let p = sample();
        assert_eq!(display(cost(&p, 2).unwrap().total()), "10.5");
        assert_eq!(display(cost(&p, 6).unwrap().total()), "12.5");
        assert_eq!(display(cost(&p, 11).unwrap().total()), "18.75");
        assert_eq!(money(&json!({"Price":"¥0.0001"})), Some(100));
        assert_eq!(money(&json!({"Price":"1,000"})), None);
        assert_eq!(
            money(&json!({"Price":"0,183 €","Currency":"EUR"})),
            Some(183000)
        );
        assert_eq!(money(&json!({"Price":"$1,234.56"})), Some(1234560000));
        assert_eq!(money(&json!({"Price":"1.234,56 €"})), Some(1234560000));
        assert_eq!(
            money(&json!({"Price":"¥1,234","Currency":"JPY"})),
            Some(1234000000)
        );
        assert_eq!(money(&json!({"Price":"unknown"})), None);
    }
    #[test]
    fn mouser_truncated_batch_retries_before_counting() {
        let result = batch(&["XYZ456".into(), "ABC123".into()], &mut |ids| {
            if ids.len() == 1 && ids[0] == "ABC123" {
                Some(Page::Complete(vec![sample()]))
            } else {
                response(br#"{"SearchResults":{"NumberOfResult":51,"Parts":[]}}"#)
            }
        })
        .unwrap();
        assert_eq!(result, vec![sample()]);
    }
    #[test]
    fn mouser_ambiguous_and_failed_searches() {
        let l = Line {
            maker: "MAKER".into(),
            mpn: "ABC123".into(),
            variant: String::new(),
            refs: vec![],
            valid: true,
        };
        let reply = json!({"Errors":[],"SearchResults":{"NumberOfResult":1,"Parts":[sample()]}});
        let Page::Complete(mut parts) = response(reply.to_string().as_bytes()).unwrap() else {
            panic!()
        };
        assert!(matched(&l, &parts).is_some());
        parts.push(sample());
        assert!(matched(&l, &parts).is_none());
        parts.clear();
        assert!(matched(&l, &parts).is_none());
        assert!(response(br#"{"Errors":[{}]}"#).is_none());
        assert!(search("invalid\nkey", &[]).is_none());
    }
}
