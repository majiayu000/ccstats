//! Currency conversion with exchange rate caching
//!
//! Fetches rates from open.er-api.com (free, no API key required), with a
//! second keyless source of the same shape when it can't be reached.
//! Caches to the platform cache directory (`ccstats/exchange_rates.json`),
//! with `~/.cache/ccstats/exchange_rates.json` as a legacy read fallback.

use crate::utils::paths as dirs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const EXCHANGE_RATE_URL: &str = "https://open.er-api.com/v6/latest/USD";
/// Same response shape, ECB reference currencies only.
const FALLBACK_EXCHANGE_RATE_URL: &str = "https://allratestoday.com/api/open/latest/USD";
const CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const EXCHANGE_CACHE_FILE: &str = "exchange_rates.json";

#[derive(Debug, Serialize, Deserialize)]
struct ExchangeRateResponse {
    rates: HashMap<String, f64>,
}

/// Currency converter with cached exchange rates
#[derive(Debug, Clone)]
pub(crate) struct CurrencyConverter {
    currency: String,
    rate: f64,
    symbol: String,
}

impl CurrencyConverter {
    /// Load converter for the given currency code (e.g., "CNY", "EUR")
    pub(crate) fn load(currency: &str, offline: bool) -> Option<Self> {
        let upper = currency.to_uppercase();
        if upper == "USD" {
            return Some(Self {
                currency: "USD".to_string(),
                rate: 1.0,
                symbol: "$".to_string(),
            });
        }

        let rate = load_rate_with_fallback(
            &upper,
            offline,
            cache_paths(),
            || fetch_rates(EXCHANGE_RATE_URL),
            || fetch_rates(FALLBACK_EXCHANGE_RATE_URL),
        )?;
        let symbol = currency_symbol(&upper);

        Some(Self {
            currency: upper,
            rate,
            symbol,
        })
    }

    /// Convert USD amount to target currency
    pub(crate) fn convert(&self, usd: f64) -> f64 {
        if usd.is_nan() {
            return f64::NAN;
        }
        usd * self.rate
    }

    /// Format a converted amount with currency symbol
    pub(crate) fn format(&self, usd: f64) -> String {
        let converted = self.convert(usd);
        if converted.is_nan() {
            return "N/A".to_string();
        }
        format!("{}{converted:.2}", self.symbol)
    }

    pub(crate) fn currency_code(&self) -> &str {
        &self.currency
    }

    #[cfg(test)]
    pub(crate) fn from_rate_for_test(currency: &str, rate: f64, symbol: &str) -> Self {
        Self {
            currency: currency.to_string(),
            rate,
            symbol: symbol.to_string(),
        }
    }
}

fn currency_symbol(code: &str) -> String {
    match code {
        "CNY" | "RMB" | "JPY" => "¥".to_string(),
        "EUR" => "€".to_string(),
        "GBP" => "£".to_string(),
        "KRW" => "₩".to_string(),
        "INR" => "₹".to_string(),
        "BRL" => "R$".to_string(),
        "CAD" | "AUD" | "USD" | "HKD" | "SGD" | "NZD" | "TWD" => "$".to_string(),
        _ => format!("{code} "),
    }
}

fn exchange_cache_file(root: &Path) -> PathBuf {
    root.join("ccstats").join(EXCHANGE_CACHE_FILE)
}

fn legacy_exchange_cache_file(home: &Path) -> PathBuf {
    home.join(".cache")
        .join("ccstats")
        .join(EXCHANGE_CACHE_FILE)
}

fn select_exchange_cache_paths(
    platform_cache_dir: Option<&Path>,
    home_dir: Option<&Path>,
) -> (Option<PathBuf>, Vec<PathBuf>) {
    let preferred = platform_cache_dir.map(exchange_cache_file);
    let legacy = home_dir.map(legacy_exchange_cache_file);
    let write_path = preferred.clone().or_else(|| legacy.clone());

    let mut read_paths = Vec::new();
    if let Some(path) = &write_path {
        read_paths.push(path.clone());
    }
    if let Some(path) = legacy
        && !read_paths.contains(&path)
    {
        read_paths.push(path);
    }

    (write_path, read_paths)
}

fn cache_paths() -> (Option<PathBuf>, Vec<PathBuf>) {
    select_exchange_cache_paths(dirs::cache_dir().as_deref(), dirs::home_dir().as_deref())
}

fn is_fresh(file: &File) -> bool {
    file.metadata()
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age <= CACHE_TTL)
}

fn valid_rate(rate: f64) -> bool {
    rate.is_finite() && rate > 0.0
}

fn save_cached_rates(path: &Path, rates: &HashMap<String, f64>) {
    if let Some(parent) = path.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        eprintln!("Warning: failed to create cache dir: {e}");
        return;
    }
    match File::create(path) {
        Ok(file) => {
            if let Err(e) = serde_json::to_writer(file, rates) {
                eprintln!("Warning: failed to write exchange rate cache: {e}");
            }
        }
        Err(e) => eprintln!("Warning: failed to create exchange rate cache: {e}"),
    }
}

fn fetch_rates(url: &str) -> Option<HashMap<String, f64>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into();
    let response = agent.get(url).call().ok()?;
    let parsed: ExchangeRateResponse =
        serde_json::from_reader(response.into_body().as_reader()).ok()?;
    Some(parsed.rates)
}

#[cfg(test)]
fn load_rate(
    code: &str,
    offline: bool,
    paths: (Option<PathBuf>, Vec<PathBuf>),
    fetch: impl FnOnce() -> Option<HashMap<String, f64>>,
) -> Option<f64> {
    load_rate_with_fallback(code, offline, paths, fetch, || None)
}

fn load_rate_with_fallback(
    code: &str,
    offline: bool,
    (write_path, read_paths): (Option<PathBuf>, Vec<PathBuf>),
    fetch_primary: impl FnOnce() -> Option<HashMap<String, f64>>,
    fetch_fallback: impl FnOnce() -> Option<HashMap<String, f64>>,
) -> Option<f64> {
    let mut stale = None;
    let mut fresh_catalog = false;
    let mut previous = None;
    for path in read_paths {
        let Ok(file) = File::open(&path) else {
            continue;
        };
        let Ok(rates) =
            serde_json::from_reader::<_, HashMap<String, f64>>(std::io::BufReader::new(&file))
        else {
            continue;
        };
        let fresh = !offline && is_fresh(&file);
        fresh_catalog |= fresh;
        if let Some(rate) = rates.get(code).copied().filter(|&value| valid_rate(value)) {
            if offline || fresh {
                return Some(rate);
            }
            stale.get_or_insert(rate);
        }
        if write_path.as_ref() == Some(&path) {
            previous = Some(rates);
        }
    }

    // A fresh catalog suppresses requests, but an older cache may still
    // have a usable quote for a code the fresh catalog lacks.
    if offline || fresh_catalog {
        return stale;
    }

    let Some(mut rates) = fetch_primary() else {
        // Primary source failed; try the second source without caching so the
        // next run retries the primary source, keeping any older cached rate
        // when the fallback lacks the requested currency.
        let fallback_rate = fetch_fallback()
            .and_then(|rates| rates.get(code).copied())
            .filter(|&value| valid_rate(value));
        return fallback_rate.or(stale);
    };
    let received = rates.len();
    rates.retain(|_, value| valid_rate(*value));
    let rate = rates.get(code).copied();

    // Cache usable quotes even on a cold miss, without discarding an older
    // quote on a partial refresh or giving stale values a new timestamp.
    let complete = rate.is_some() && rates.len() == received;
    let no_loss = (rate.is_some() || stale.is_none())
        && previous.is_none_or(|old| {
            old.iter()
                .all(|(key, &value)| !valid_rate(value) || rates.contains_key(key))
        });
    if let Some(path) = write_path
        && !rates.is_empty()
        && (complete || no_loss)
    {
        save_cached_rates(&path, &rates);
    }
    rate.or(stale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usd_converter_is_identity() {
        let conv = CurrencyConverter::load("USD", true).unwrap();
        assert!((conv.convert(10.0) - 10.0).abs() < f64::EPSILON);
        assert_eq!(conv.format(10.0), "$10.00");
    }

    #[test]
    fn usd_converter_handles_nan() {
        let conv = CurrencyConverter::load("USD", true).unwrap();
        assert!(conv.convert(f64::NAN).is_nan());
        assert_eq!(conv.format(f64::NAN), "N/A");
    }

    #[test]
    fn currency_symbol_known() {
        assert_eq!(currency_symbol("CNY"), "¥");
        assert_eq!(currency_symbol("EUR"), "€");
        assert_eq!(currency_symbol("GBP"), "£");
        assert_eq!(currency_symbol("JPY"), "¥");
    }

    #[test]
    fn currency_symbol_unknown_uses_code() {
        assert_eq!(currency_symbol("XYZ"), "XYZ ");
    }

    #[test]
    fn converter_format_with_rate() {
        let conv = CurrencyConverter {
            currency: "CNY".to_string(),
            rate: 7.25,
            symbol: "¥".to_string(),
        };
        assert_eq!(conv.format(1.0), "¥7.25");
        assert_eq!(conv.format(10.0), "¥72.50");
    }

    #[test]
    fn currency_code_accessor() {
        let conv = CurrencyConverter::load("USD", true).unwrap();
        assert_eq!(conv.currency_code(), "USD");
    }

    #[test]
    fn fallback_source_used_without_saving_and_keeps_cached_only_codes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(EXCHANGE_CACHE_FILE);
        let old = r#"{"CNY":7,"VND":25000}"#;
        std::fs::write(&path, old).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() - CACHE_TTL - Duration::from_secs(60))
            .unwrap();
        drop(file);
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let paths = (Some(path.clone()), vec![path.clone()]);
        let fresh = HashMap::from([("CNY".to_string(), 7.1), ("EUR".to_string(), 0.92)]);

        // Primary fails -> fallback provides fresh CNY and EUR without modifying cache
        assert_eq!(
            load_rate_with_fallback("CNY", false, paths.clone(), || None, || Some(fresh.clone())),
            Some(7.1)
        );
        assert_eq!(
            load_rate_with_fallback("EUR", false, paths.clone(), || None, || Some(fresh.clone())),
            Some(0.92)
        );
        // Currency missing from fallback keeps stale cache value
        assert_eq!(
            load_rate_with_fallback("VND", false, paths.clone(), || None, || Some(fresh)),
            Some(25_000.0)
        );
        // Invalid fallback value falls back to stale cache
        assert_eq!(
            load_rate_with_fallback(
                "CNY",
                false,
                paths.clone(),
                || None,
                || Some(HashMap::from([("CNY".to_string(), 0.0)]))
            ),
            Some(7.0)
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            modified
        );

        // Cold cache with fallback still succeeds without writing cache
        let cold_dir = tempfile::tempdir().unwrap();
        let cold_paths = select_exchange_cache_paths(Some(cold_dir.path()), None);
        assert_eq!(
            load_rate_with_fallback(
                "EUR",
                false,
                cold_paths.clone(),
                || None,
                || Some(HashMap::from([("EUR".to_string(), 0.92)]))
            ),
            Some(0.92)
        );
        assert!(!cold_paths.0.unwrap().exists());
    }

    #[test]
    fn unusable_refresh_does_not_replace_or_retimestamp_cached_rates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(EXCHANGE_CACHE_FILE);
        let old = r#"{"CNY":7,"GBP":0.8}"#;
        std::fs::write(&path, old).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() - CACHE_TTL - Duration::from_secs(60))
            .unwrap();
        drop(file);
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let paths = (Some(path.clone()), vec![path.clone()]);
        for (json, expected) in [
            ("{}", 7.0),
            (r#"{"EUR":0.92}"#, 7.0),
            (r#"{"CNY":0}"#, 7.0),
            (r#"{"CNY":-1}"#, 7.0),
            (r#"{"CNY":8,"GBP":0}"#, 8.0),
        ] {
            let rate = load_rate("CNY", false, paths.clone(), || {
                serde_json::from_str(json).ok()
            });
            assert_eq!(rate, Some(expected), "{json}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
            assert_eq!(
                std::fs::metadata(&path).unwrap().modified().unwrap(),
                modified
            );
        }
        assert_eq!(load_rate("CNY", false, paths.clone(), || None), Some(7.0));
        assert_eq!(
            load_rate("CNY", true, paths, || panic!("offline fetch")),
            Some(7.0)
        );
    }

    #[test]
    fn fresh_catalog_does_not_hide_a_stale_quote_in_another_cache() {
        let dir = tempfile::tempdir().unwrap();
        let platform = dir.path().join("platform.json");
        let legacy = dir.path().join("legacy.json");
        let paths = (
            Some(platform.clone()),
            vec![platform.clone(), legacy.clone()],
        );
        std::fs::write(&legacy, r#"{"CNY":7}"#).unwrap();
        File::options()
            .write(true)
            .open(&legacy)
            .unwrap()
            .set_modified(SystemTime::now() - CACHE_TTL - Duration::from_secs(60))
            .unwrap();
        let snapshot = |path: &Path| {
            (
                std::fs::read(path).unwrap(),
                std::fs::metadata(path).unwrap().modified().unwrap(),
            )
        };

        for (catalog, expected) in [
            (r#"{"EUR":0.92}"#, 7.0),
            (r#"{"CNY":0}"#, 7.0),
            (r#"{"CNY":8}"#, 8.0),
        ] {
            std::fs::write(&platform, catalog).unwrap();
            let before = [snapshot(&platform), snapshot(&legacy)];
            for offline in [false, true] {
                let get =
                    |code| load_rate(code, offline, paths.clone(), || panic!("unexpected fetch"));
                assert_eq!(get("CNY"), Some(expected), "{catalog}, offline={offline}");
                assert_eq!(get("ZZZ"), None);
                assert_eq!([snapshot(&platform), snapshot(&legacy)], before);
            }
        }
    }

    #[test]
    fn no_usable_cache_does_not_persist_an_invalid_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let paths = select_exchange_cache_paths(Some(dir.path()), None);
        assert_eq!(
            load_rate("CNY", true, paths.clone(), || panic!("offline fetch")),
            None
        );
        for rate in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let rates = HashMap::from([("CNY".to_string(), rate)]);
            assert_eq!(load_rate("CNY", false, paths.clone(), || Some(rates)), None);
        }
        assert!(!paths.0.unwrap().exists());
    }

    #[test]
    fn cold_cache_reuses_positive_quotes_after_missing_or_mixed_refresh() {
        for (code, expected) in [("CNY", Some(7.0)), ("ZZZ", None)] {
            let dir = tempfile::tempdir().unwrap();
            let paths = select_exchange_cache_paths(Some(dir.path()), None);
            let mut rates = HashMap::from([("CNY".to_string(), 7.0)]);
            if code == "CNY" {
                rates.insert("GBP".to_string(), 0.0);
            }
            assert_eq!(
                load_rate(code, false, paths.clone(), || Some(rates)),
                expected
            );
            assert_eq!(
                load_rate(code, false, paths.clone(), || panic!("repeated fetch")),
                expected
            );
            assert_eq!(
                load_rate("CNY", true, paths.clone(), || panic!("offline fetch")),
                Some(7.0)
            );
            let saved: HashMap<String, f64> =
                serde_json::from_reader(File::open(paths.0.unwrap()).unwrap()).unwrap();
            assert_eq!(saved, HashMap::from([("CNY".to_string(), 7.0)]));
        }
    }

    #[test]
    fn stale_cache_reuses_clean_and_lossless_filtered_refreshes() {
        for (old, refresh) in [
            (r#"{"CNY":7}"#, r#"{"CNY":8,"GBP":0}"#),
            // A clean catalog can retire a currency without pinning the old cache.
            (r#"{"CNY":7,"GBP":0.8}"#, r#"{"CNY":8}"#),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(EXCHANGE_CACHE_FILE);
            std::fs::write(&path, old).unwrap();
            let file = File::options().write(true).open(&path).unwrap();
            file.set_modified(SystemTime::now() - CACHE_TTL - Duration::from_secs(60))
                .unwrap();
            drop(file);
            let paths = (Some(path.clone()), vec![path.clone()]);
            let refreshed = load_rate("CNY", false, paths.clone(), || {
                serde_json::from_str(refresh).ok()
            });
            assert_eq!(refreshed, Some(8.0));
            for offline in [true, false] {
                assert_eq!(
                    load_rate("CNY", offline, paths.clone(), || panic!("repeated fetch")),
                    Some(8.0)
                );
            }
            let saved: HashMap<String, f64> =
                serde_json::from_reader(File::open(path).unwrap()).unwrap();
            assert_eq!(saved, HashMap::from([("CNY".to_string(), 8.0)]));
        }
    }

    #[test]
    fn valid_refresh_is_reused_without_fetching_unknown_codes() {
        let dir = tempfile::tempdir().unwrap();
        let paths = select_exchange_cache_paths(Some(dir.path()), None);
        let rates = HashMap::from([("CNY".to_string(), 7.0), ("GBP".to_string(), 0.8)]);
        assert_eq!(
            load_rate("CNY", false, paths.clone(), || Some(rates)),
            Some(7.0)
        );
        assert_eq!(
            load_rate("GBP", false, paths.clone(), || panic!("fresh cache")),
            Some(0.8)
        );
        assert_eq!(
            load_rate("ZZZ", false, paths, || panic!("unknown code")),
            None
        );
    }

    #[test]
    fn exchange_cache_paths_prefer_platform_cache_dir() {
        let platform = PathBuf::from("/tmp/xdg-cache");
        let home = PathBuf::from("/tmp/home");
        let (write_path, read_paths) =
            select_exchange_cache_paths(Some(platform.as_path()), Some(home.as_path()));
        assert_eq!(
            write_path,
            Some(platform.join("ccstats").join(EXCHANGE_CACHE_FILE))
        );
        assert_eq!(
            read_paths,
            vec![
                platform.join("ccstats").join(EXCHANGE_CACHE_FILE),
                home.join(".cache")
                    .join("ccstats")
                    .join(EXCHANGE_CACHE_FILE),
            ]
        );
    }

    #[test]
    fn exchange_cache_paths_fall_back_to_home_cache() {
        let home = PathBuf::from("/tmp/home");
        let (write_path, read_paths) = select_exchange_cache_paths(None, Some(home.as_path()));
        let legacy = home
            .join(".cache")
            .join("ccstats")
            .join(EXCHANGE_CACHE_FILE);
        assert_eq!(write_path, Some(legacy.clone()));
        assert_eq!(read_paths, vec![legacy]);
    }
}
