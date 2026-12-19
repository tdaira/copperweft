//! Product Information v4. Keep client secrets and bearer tokens on curl's stdin.
use super::{Reply, cost, order_count, quantity, text};
use serde_json::{Value, json};
use std::{
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

fn encode(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_~.".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}
fn token(id: &str, secret: &str) -> Option<(String, Instant)> {
    let data = format!(
        "grant_type=client_credentials&client_id={}&client_secret={}",
        encode(id),
        encode(secret)
    );
    let start = Instant::now();
    let value: Value = serde_json::from_slice(&super::curl(
        &format!("url = \"https://api.digikey.com/v1/oauth2/token\"\ndata = \"{data}\""),
        &["--fail"],
    )?)
    .ok()?;
    let bearer = text(&value["access_token"]);
    let ttl = quantity(&value["expires_in"])?;
    if bearer.is_empty()
        || !bearer
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
    {
        return None;
    }
    Some((
        bearer.into(),
        start + Duration::from_secs(u64::from(ttl.saturating_sub(30))),
    ))
}
fn search(id: &str, account: &str, bearer: &str, mpn: &str) -> Option<Vec<Value>> {
    let url = format!(
        "https://api.digikey.com/products/v4/search/{}/pricing?limit=10&excludeMarketplace=true",
        encode(mpn)
    );
    let data = super::curl(
        &format!(
            r#"url = "{url}"
header = "X-DIGIKEY-Client-Id: {id}"
header = "X-DIGIKEY-Account-Id: {account}"
header = "Authorization: Bearer {bearer}"
header = "X-DIGIKEY-Locale-Site: JP"
header = "X-DIGIKEY-Locale-Language: en"
header = "X-DIGIKEY-Locale-Currency: JPY""#
        ),
        &["--write-out", "%{http_code}"],
    )?;
    pricing_response(&data, mpn)
}

// Only a missing product is recoverable. Do not spend more quota on
// authentication, transport or rate-limit failures.
fn pricing_response(data: &[u8], mpn: &str) -> Option<Vec<Value>> {
    let (body, status) = data.split_at_checked(data.len().checked_sub(3)?)?;
    match status {
        b"404" => Some(vec![]),
        b"200" => parse(&serde_json::from_slice(body).ok()?, mpn),
        _ => None,
    }
}

fn parse(response: &Value, mpn: &str) -> Option<Vec<Value>> {
    if quantity(&response["ProductsCount"]) == Some(0) {
        return Some(vec![]);
    }
    let products = response["ProductPricings"].as_array()?;
    let currency = &response["SettingsUsed"]["SearchLocale"]["Currency"];
    let mut parts = vec![];
    for product in products {
        if !text(&product["ManufacturerProductNumber"]).eq_ignore_ascii_case(mpn) {
            continue;
        }
        let mut offers = vec![];
        for v in product["ProductVariations"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if v["MarketPlace"] == true || v["DigiReelingFee"].as_f64().is_some_and(|f| f > 0.) {
                continue;
            }
            let Some(min) = quantity(&v["MinimumOrderQuantity"]).filter(|m| *m > 0) else {
                continue;
            };
            let tiers: Vec<_> = v["StandardPricing"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p["UnitPrice"].as_f64().is_some_and(|u| u > 0.))
                .map(|p| {
                    json!({
                    "Quantity":p["BreakQuantity"],
                    "Price":format!("{:.6}",p["UnitPrice"].as_f64().unwrap_or_default()),
                    "Currency":currency
                    })
                })
                .collect();
            offers.push(json!({
            "Min":min,"Mult":min,
            "AvailabilityInStock":v["QuantityAvailableforPackageType"],
            "PriceBreaks":tiers,"SKU":v["DigiKeyProductNumber"]
            }));
        }
        parts.push(json!({
        "Manufacturer":product["Manufacturer"]["Name"],
        "ManufacturerPartNumber":mpn,
        "offers":offers
        }));
    }
    Some(parts)
}

// Package stock overlaps. Choose one orderable SKU, never sum across packages.
pub(super) fn offer(product: &Value, needed: u64) -> Option<&Value> {
    product["offers"].as_array()?.iter().min_by_key(|p| {
        let stock = quantity(&p["AvailabilityInStock"]);
        let enough =
            stock.is_some_and(|n| order_count(p, needed).is_some_and(|q| u64::from(n) >= q));
        let price = cost(p, needed);
        (
            price.is_none(),
            !enough,
            price.map_or(u128::MAX, |c| c.total()),
            std::cmp::Reverse(stock),
        )
    })
}
pub(super) fn run(key: String, mpns: Vec<String>, tx: Sender<Reply>) {
    let mut fields = key.splitn(3, ':');
    let (Some(id), Some(account), Some(secret)) = (fields.next(), fields.next(), fields.next())
    else {
        return;
    };
    if !crate::mouser_key::valid_credentials(id, account, secret) {
        return;
    }
    let mut auth = None;
    for mpn in mpns {
        static NEXT: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        let Ok(mut next) = NEXT.lock() else { return };
        if let Some(at) = *next {
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
        }
        if tx.send(Reply::Started).is_err() {
            return;
        }
        if !matches!(&auth,Some((_,expiry)) if Instant::now()<*expiry) {
            auth = token(id, secret);
        }
        let Some((bearer, _)) = &auth else { return };
        *next = Some(Instant::now() + Duration::from_millis(1050));
        drop(next);
        let result = search(id, account, bearer, &mpn);
        let failed = result.is_none();
        if tx.send(Reply::Finished(result)).is_err() || failed {
            return;
        }
    }
}

#[cfg(test)]
pub(super) fn sample() -> Value {
    let response = json!({"SettingsUsed":{"SearchLocale":{"Currency":"JPY"}},"ProductPricings":[{"ManufacturerProductNumber":"abc123","Manufacturer":{"Name":"Maker"},"ProductVariations":[
 {"DigiKeyProductNumber":"reel","MinimumOrderQuantity":100,"QuantityAvailableforPackageType":100,"StandardPricing":[{"BreakQuantity":100,"UnitPrice":1}]},
 {"DigiKeyProductNumber":"cut","MinimumOrderQuantity":1,"QuantityAvailableforPackageType":20,"StandardPricing":[{"BreakQuantity":1,"UnitPrice":8},{"BreakQuantity":5,"UnitPrice":6.5}]},
 {"MarketPlace":true,"MinimumOrderQuantity":1,"QuantityAvailableforPackageType":99,"StandardPricing":[{"BreakQuantity":1,"UnitPrice":1}]}
 ]},{"ManufacturerProductNumber":"abc1234"}]});
    let parts = parse(&response, "ABC123").unwrap();
    assert_eq!(parts.len(), 1);
    parts.into_iter().next().unwrap()
}
#[test]
fn digikey_packages() {
    assert!(!crate::mouser_key::valid_credentials(
        "client",
        "1\nheader",
        "secret"
    ));
    assert!(
        parse(&json!({"ProductsCount":0}), "unknown")
            .unwrap()
            .is_empty()
    );
    assert_eq!(encode("a/b# +"), "a%2Fb%23%20%2B");
    let p = sample();
    assert_eq!(offer(&p, 6).unwrap()["SKU"], "cut");
    assert_eq!(cost(offer(&p, 6).unwrap(), 6).unwrap().total(), 39_000_000);
    assert_eq!(offer(&p, 21).unwrap()["SKU"], "reel");
    assert_eq!(order_count(offer(&p, 101).unwrap(), 101), Some(200));
    assert!(parse(&json!({"Error":"denied"}), "ABC123").is_none());
}

#[test]
fn digikey_missing_product_is_not_a_failed_request() {
    assert_eq!(pricing_response(b"not found404", "missing"), Some(vec![]));
    assert_eq!(
        pricing_response(br#"{"ProductsCount":0}200"#, "missing"),
        Some(vec![])
    );
    for status in ["401", "403", "429", "500", ""] {
        assert!(pricing_response(status.as_bytes(), "test").is_none());
    }
}
#[test]
fn digikey_price_precision_and_unpriced_fallback() {
    let mut products = parse(
        &json!({
        "SettingsUsed":{"SearchLocale":{"Currency":"JPY"}},
        "ProductPricings":[{"ManufacturerProductNumber":"TEST","Manufacturer":{"Name":"Maker"},
        "ProductVariations":[
        {"MinimumOrderQuantity":1,"QuantityAvailableforPackageType":100,"StandardPricing":[]},
        {"MinimumOrderQuantity":1,"QuantityAvailableforPackageType":5,"StandardPricing":[
        {"BreakQuantity":1,"UnitPrice":0.1234567},{"BreakQuantity":20,"UnitPrice":0.00001}]}
        ]}]}),
        "TEST",
    )
    .unwrap();
    let p = &mut products[0];
    for (n, unit) in [(10, 123457), (20, 10)] {
        let package = offer(p, n).unwrap();
        assert_eq!(package["AvailabilityInStock"], 5);
        assert_eq!(cost(package, n).unwrap().unit, unit);
    }
    p["offers"].as_array_mut().unwrap().pop();
    assert_eq!(offer(p, 10).unwrap()["AvailabilityInStock"], 100);
}
