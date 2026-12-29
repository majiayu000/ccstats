//! Deterministic JSON and CSV serialization of daily usage history.

use super::{SdkError, UsageHistory};

fn validate_history_floats(history: &UsageHistory) -> Result<(), SdkError> {
    let valid = history.points.iter().all(|point| {
        point.cost.is_none_or(f64::is_finite)
            && point.cost_usd.is_none_or(f64::is_finite)
            && point.tokens.cache_hit_rate.is_none_or(f64::is_finite)
            && point
                .api_equivalent_cost_coverage
                .as_ref()
                .is_none_or(|coverage| coverage.percent.is_finite())
    });
    if valid {
        Ok(())
    } else {
        Err(SdkError::Configuration(
            "history contains non-finite values".to_string(),
        ))
    }
}

fn csv_cell(value: &str) -> String {
    if value.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

impl UsageHistory {
    /// Serializes this history as deterministic, pretty-printed JSON.
    ///
    /// # Errors
    ///
    /// Returns an error when the history contains non-finite numeric values or
    /// JSON serialization fails.
    pub fn to_json(&self) -> Result<String, SdkError> {
        validate_history_floats(self)?;
        serde_json::to_string_pretty(self)
            .map_err(|error| SdkError::Configuration(error.to_string()))
    }

    /// Serializes this history as deterministic RFC 4180-style CSV.
    ///
    /// `cache_creation_1h_tokens` is a subset of `cache_creation_tokens`. The signed
    /// `reported_total_adjustment` reconciles the token columns with `total_tokens`.
    ///
    /// # Errors
    ///
    /// Returns an error when the history contains non-finite numeric values.
    pub fn to_csv(&self) -> Result<String, SdkError> {
        validate_history_floats(self)?;
        let mut csv = String::from(
            "date,currency,input_tokens,output_tokens,reasoning_tokens,cache_creation_tokens,cache_read_tokens,cache_hit_rate,total_tokens,records,cost,cost_usd,cost_status,cost_kind,pricing_source,cost_is_lower_bound,valid_entries,dedup_skipped_entries,parse_error_entries,cache_creation_1h_tokens,reported_total_adjustment\r\n",
        );
        for point in &self.points {
            let values = [
                point.date.to_string(),
                csv_cell(&point.currency),
                point.tokens.input_tokens.to_string(),
                point.tokens.output_tokens.to_string(),
                point.tokens.reasoning_tokens.to_string(),
                point.tokens.cache_creation_tokens.to_string(),
                point.tokens.cache_read_tokens.to_string(),
                point
                    .tokens
                    .cache_hit_rate
                    .map_or_else(String::new, |value| value.to_string()),
                point.tokens.total_tokens.to_string(),
                point.records.to_string(),
                point
                    .cost
                    .map_or_else(|| "unknown".to_string(), |value| value.to_string()),
                point
                    .cost_usd
                    .map_or_else(|| "unknown".to_string(), |value| value.to_string()),
                format!("{:?}", point.cost_status).to_ascii_lowercase(),
                csv_cell(&point.cost_kind),
                csv_cell(&point.pricing_source),
                point
                    .api_equivalent_cost_coverage
                    .as_ref()
                    .is_some_and(|coverage| coverage.cost_is_lower_bound)
                    .to_string(),
                self.quality.valid_entries.to_string(),
                self.quality.dedup_skipped_entries.to_string(),
                self.quality.parse_error_entries.to_string(),
                point.tokens.cache_creation_1h_tokens.to_string(),
                point.tokens.reported_total_adjustment.to_string(),
            ];
            csv.push_str(&values.join(","));
            csv.push_str("\r\n");
        }
        Ok(csv)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        AnalyticsQuality, DailyUsagePoint, Date, HistoryCostStatus, Stats, UsageHistory,
        UsageRange, UsageSource, token_breakdown,
    };

    #[test]
    fn history_csv_preserves_token_accounting_evidence() {
        let cases = [(1, 15, 25), (2, 0, -25), (3, 20, 0)];
        let points = cases
            .into_iter()
            .map(|(day, one_hour, adjustment)| {
                let stats = Stats {
                    input_tokens: 100,
                    output_tokens: 20,
                    reasoning_tokens: 7,
                    cache_creation: 80,
                    cache_creation_1h: one_hour,
                    cache_read: 40,
                    reported_total_adjustment: adjustment,
                    ..Stats::default()
                };
                DailyUsagePoint {
                    date: Date::new(2026, 9, day).unwrap(),
                    currency: "USD".to_string(),
                    tokens: token_breakdown(&stats, true),
                    records: 1,
                    cost: None,
                    cost_usd: None,
                    cost_status: HistoryCostStatus::Unknown,
                    cost_kind: "unknown".to_string(),
                    pricing_source: "unknown".to_string(),
                    api_equivalent_cost_coverage: None,
                }
            })
            .collect();
        let history = UsageHistory {
            source: UsageSource::Claude,
            source_name: "claude".to_string(),
            display_name: "Claude Code".to_string(),
            range: UsageRange::ThisMonth,
            as_of_date: Date::new(2026, 9, 4).unwrap(),
            currency: "USD".to_string(),
            points,
            quality: AnalyticsQuality {
                valid_entries: 3,
                dedup_skipped_entries: 0,
                parse_error_entries: 0,
            },
        };

        let csv = history.to_csv().unwrap();
        let mut lines = csv.lines();
        let columns: Vec<_> = lines.next().unwrap().split(',').collect();
        assert_eq!(columns.len(), 21);
        assert_eq!(columns[5], "cache_creation_tokens");
        assert_eq!(columns[8], "total_tokens");
        assert_eq!(columns[19], "cache_creation_1h_tokens");
        assert_eq!(columns[20], "reported_total_adjustment");
        for (_, one_hour, adjustment) in cases {
            let row: Vec<_> = lines.next().unwrap().split(',').collect();
            assert_eq!(row.len(), columns.len());
            assert_eq!(row[5], "80");
            assert_eq!(row[8].parse::<i64>().unwrap(), 247 + adjustment);
            assert_eq!(row[19].parse::<i64>().unwrap(), one_hour);
            assert_eq!(row[20].parse::<i64>().unwrap(), adjustment);
        }
        assert_eq!(lines.next(), None);
    }

    fn unknown_cost_history() -> UsageHistory {
        UsageHistory {
            source: UsageSource::Claude,
            source_name: "claude".to_string(),
            display_name: "Claude Code".to_string(),
            range: crate::sdk::UsageRange::ThisMonth,
            as_of_date: jiff::civil::Date::new(2026, 9, 2).unwrap(),
            currency: "USD".to_string(),
            points: vec![DailyUsagePoint {
                date: jiff::civil::Date::new(2026, 9, 1).unwrap(),
                currency: "USD".to_string(),
                tokens: crate::sdk::TokenBreakdown::default(),
                records: 2,
                cost: None,
                cost_usd: None,
                cost_status: HistoryCostStatus::Unknown,
                cost_kind: "unknown".to_string(),
                pricing_source: "unknown".to_string(),
                api_equivalent_cost_coverage: None,
            }],
            quality: AnalyticsQuality {
                valid_entries: 2,
                dedup_skipped_entries: 1,
                parse_error_entries: 0,
            },
        }
    }

    #[test]
    fn history_exports_reject_non_finite_coverage() {
        let mut history = unknown_cost_history();
        for percent in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 50.0] {
            history.points[0].api_equivalent_cost_coverage =
                Some(crate::sdk::ApiEquivalentCostCoverage {
                    total_tokens: 10,
                    priced_tokens: 5,
                    percent,
                    complete: false,
                    cost_is_lower_bound: true,
                });
            if percent.is_finite() {
                let json = history.to_json().unwrap();
                assert_eq!(
                    serde_json::from_str::<UsageHistory>(&json).unwrap(),
                    history
                );
                assert!(history.to_csv().is_ok());
            } else {
                assert!(history.to_json().is_err());
                assert!(history.to_csv().is_err());
            }
        }
    }

    #[test]
    fn history_exports_are_deterministic_and_preserve_unknown_cost() {
        let history = unknown_cost_history();
        assert_eq!(history.to_json().unwrap(), history.to_json().unwrap());
        let csv = history.to_csv().unwrap();
        assert!(csv.contains("cost_status"));
        assert!(csv.contains(",unknown,unknown,"));
        assert!(csv.ends_with("\r\n"));
    }
}
