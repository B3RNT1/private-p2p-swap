//! Live USD spot prices from public no-API-key endpoints.
//!
//! A price is marked live only when a public feed actually returns it. Missing
//! or offline coins stay unset so the UI can fall back to a manual/cached rate.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;

const COINGECKO_URL: &str = "https://api.coingecko.com/api/v3/simple/price?ids=kaspa,bitcoin,monero,zcash,tether,zkas&vs_currencies=usd";
const PAPRIKA_IDS: &[(&str, &str)] = &[
    ("KAS", "kas-kaspa"),
    ("BTC", "btc-bitcoin"),
    ("XMR", "xmr-monero"),
    ("ZEC", "zec-zcash"),
    ("USDT", "usdt-tether"),
    ("ZKAS", "zkas-zkas"),
];
const XT_ZKAS_URL: &str = "https://sapi.xt.com/v4/public/ticker?symbol=zkas_usdt";
const NOIRTRADE_TICKERS_URL: &str = "https://noirtrade.com/api/v1/tickers";

#[derive(Clone, Debug, Serialize)]
pub struct CoinPriceDto {
    pub asset: String,
    pub usd: Option<f64>,
    pub source: Option<String>,
    pub live: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct LivePricesDto {
    pub fetched_at_unix: u64,
    pub prices: Vec<CoinPriceDto>,
    pub note: String,
}

pub async fn fetch_live_prices() -> Result<LivePricesDto, String> {
    let client = reqwest::Client::builder()
        .user_agent("ZovereignSwap/0.1")
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;

    let mut found: BTreeMap<String, (f64, String)> = BTreeMap::new();

    if let Ok(body) = get_json(&client, COINGECKO_URL).await {
        for (asset, usd) in parse_coingecko_simple(&body) {
            found.insert(asset, (usd, "CoinGecko".into()));
        }
    }

    for (asset, id) in PAPRIKA_IDS {
        if found.contains_key(*asset) {
            continue;
        }
        let url = format!("https://api.coinpaprika.com/v1/tickers/{id}");
        if let Ok(body) = get_json(&client, &url).await {
            if let Some(usd) = parse_paprika_ticker(&body) {
                found.insert((*asset).to_string(), (usd, "CoinPaprika".into()));
            }
        }
    }

    if !found.contains_key("ZKAS") {
        if let Ok(body) = get_json(&client, XT_ZKAS_URL).await {
            if let Some(zkas_usdt) = parse_xt_ticker(&body) {
                if let Some((usdt_usd, _)) = found.get("USDT") {
                    found.insert("ZKAS".into(), (zkas_usdt * usdt_usd, "XT zkas_usdt".into()));
                }
            }
        }
    }

    if !found.contains_key("ZMR") {
        if let Ok(body) = get_json(&client, NOIRTRADE_TICKERS_URL).await {
            if let Some(zmr_usdt) = parse_noirtrade_pair(&body, "ZMR_USDT") {
                let usd = found
                    .get("USDT")
                    .map(|(usdt_usd, _)| zmr_usdt * usdt_usd)
                    .unwrap_or(zmr_usdt);
                found.insert("ZMR".into(), (usd, "NoirTrade ZMR/USDT".into()));
            }
        }
    }

    let prices = ["KAS", "BTC", "XMR", "ZEC", "ZMR", "USDT", "ZKAS"]
        .into_iter()
        .map(|asset| match found.get(asset) {
            Some((usd, source)) => CoinPriceDto {
                asset: asset.into(),
                usd: Some(*usd),
                source: Some(source.clone()),
                live: true,
            },
            None => CoinPriceDto {
                asset: asset.into(),
                usd: None,
                source: None,
                live: false,
            },
        })
        .collect::<Vec<_>>();

    let live_count = prices.iter().filter(|price| price.live).count();
    if live_count == 0 {
        return Err("no public price feed returned a live USD quote".into());
    }

    Ok(LivePricesDto {
        fetched_at_unix: unix_now(),
        prices,
        note: "Live USD quotes come from public no-key feeds. Unlisted or offline coins stay manual/cached.".into(),
    })
}

async fn get_json(client: &reqwest::Client, url: &str) -> Result<Value, String> {
    let response = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("{url} returned {}", response.status()));
    }
    response.json::<Value>().await.map_err(|e| e.to_string())
}

pub fn parse_coingecko_simple(body: &Value) -> Vec<(String, f64)> {
    let mapping = [
        ("kaspa", "KAS"),
        ("bitcoin", "BTC"),
        ("monero", "XMR"),
        ("zcash", "ZEC"),
        ("tether", "USDT"),
        ("zkas", "ZKAS"),
    ];
    mapping
        .into_iter()
        .filter_map(|(id, asset)| {
            let usd = body.get(id)?.get("usd")?.as_f64()?;
            positive(usd).map(|price| (asset.to_string(), price))
        })
        .collect()
}

pub fn parse_paprika_ticker(body: &Value) -> Option<f64> {
    positive(body.get("quotes")?.get("USD")?.get("price")?.as_f64()?)
}

pub fn parse_xt_ticker(body: &Value) -> Option<f64> {
    let result = body.get("result")?.as_array()?.first()?;
    let close = result.get("c")?.as_str()?.parse::<f64>().ok()?;
    positive(close)
}

pub fn parse_noirtrade_pair(body: &Value, pair: &str) -> Option<f64> {
    let rows = body.as_array()?;
    let row = rows.iter().find(|row| {
        row.get("ticker_id")
            .and_then(Value::as_str)
            .is_some_and(|id| id.eq_ignore_ascii_case(pair))
    })?;
    let last = match row.get("last_price") {
        Some(Value::String(text)) => text.parse::<f64>().ok()?,
        Some(Value::Number(number)) => number.as_f64()?,
        _ => return None,
    };
    positive(last)
}

fn positive(value: f64) -> Option<f64> {
    (value.is_finite() && value > 0.0).then_some(value)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_coingecko_and_skips_missing_coins() {
        let body = json!({
            "kaspa": {"usd": 0.02},
            "bitcoin": {"usd": 49000.0},
            "tether": {"usd": 1.0},
            "zkas": {"usd": 0.0014}
        });
        let parsed = parse_coingecko_simple(&body);
        assert!(parsed
            .iter()
            .any(|(asset, usd)| asset == "KAS" && *usd == 0.02));
        assert!(parsed.iter().any(|(asset, _)| asset == "ZKAS"));
        assert!(!parsed.iter().any(|(asset, _)| asset == "ZMR"));
    }

    #[test]
    fn parses_exchange_tickers_and_rejects_zero() {
        let xt = json!({"result":[{"c":"0.00142"}]});
        assert_eq!(parse_xt_ticker(&xt), Some(0.00142));
        let noir = json!([
            {"ticker_id":"ZMR_USDT","last_price":"0.27"},
            {"ticker_id":"BTC_USDT","last_price":"0"}
        ]);
        assert_eq!(parse_noirtrade_pair(&noir, "ZMR_USDT"), Some(0.27));
        assert_eq!(parse_noirtrade_pair(&noir, "BTC_USDT"), None);
    }
}
