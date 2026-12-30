use comfy_table::{
    Attribute, Cell, CellAlignment, Color, ContentArrangement, LineStyle, Table, TableStyle,
    presets::UTF8_FULL,
};

use crate::error::AppError;
use crate::pricing::CurrencyConverter;

#[derive(Debug, Clone, Copy)]
pub(crate) struct NumberFormat {
    group_sep: char,
    decimal_sep: char,
}

impl Default for NumberFormat {
    fn default() -> Self {
        NumberFormat {
            group_sep: ',',
            decimal_sep: '.',
        }
    }
}

impl NumberFormat {
    pub(crate) fn from_locale(locale: Option<&str>) -> Result<Self, AppError> {
        let Some(raw) = locale else {
            return Ok(NumberFormat::default());
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(NumberFormat::default());
        }
        let base = trimmed
            .split(['-', '_'])
            .next()
            .unwrap_or(trimmed)
            .to_ascii_lowercase();

        let format = match base.as_str() {
            "de" => NumberFormat {
                group_sep: '.',
                decimal_sep: ',',
            },
            "fr" | "ru" => NumberFormat {
                group_sep: ' ',
                decimal_sep: ',',
            },
            "en" | "zh" => NumberFormat::default(),
            _ => {
                return Err(AppError::UnsupportedLocale {
                    input: trimmed.to_string(),
                });
            }
        };

        Ok(format)
    }
}

pub(super) fn format_number(n: i64, format: NumberFormat) -> String {
    let raw = n.to_string();
    let (sign, digits) = raw
        .strip_prefix('-')
        .map_or(("", raw.as_str()), |digits| ("-", digits));
    let separators = (digits.len() - 1) / 3;
    let mut result = String::with_capacity(raw.len() + separators * format.group_sep.len_utf8());
    result.push_str(sign);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(format.group_sep);
        }
        result.push(digit);
    }
    result
}

/// Format number in compact form (K, M, B suffixes)
pub(super) fn format_compact(n: i64, format: NumberFormat) -> String {
    let (sign, value) = if n < 0 { ("-", -n) } else { ("", n) };
    let (scaled, suffix) = if value >= 1_000_000_000 {
        (value as f64 / 1_000_000_000.0, "B")
    } else if value >= 1_000_000 {
        (value as f64 / 1_000_000.0, "M")
    } else if value >= 1_000 {
        (value as f64 / 1_000.0, "K")
    } else {
        return format!("{sign}{value}");
    };
    let mut s = format!("{scaled:.1}");
    if format.decimal_sep != '.' {
        s = s.replace('.', &format.decimal_sep.to_string());
    }
    format!("{sign}{s}{suffix}")
}

pub(super) fn compare_cost(a: f64, b: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a.is_nan() && b.is_nan() {
        Ordering::Equal
    } else if a.is_nan() {
        Ordering::Greater
    } else if b.is_nan() {
        Ordering::Less
    } else {
        a.partial_cmp(&b).unwrap_or(Ordering::Equal)
    }
}

pub(crate) fn format_cost(cost: f64, currency: Option<&CurrencyConverter>) -> String {
    match currency {
        Some(conv) => conv.format(cost),
        None => {
            if cost.is_nan() {
                "N/A".to_string()
            } else {
                format!("${cost:.2}")
            }
        }
    }
}

pub(super) fn format_cache_hit_rate(rate: Option<f64>) -> String {
    rate.map_or_else(|| "N/A".to_string(), |value| format!("{value:.1}%"))
}

// Keep JSON and CSV on the same two-decimal rounding rule at exact ties.
fn rounded_cache_hit_rate(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub(super) fn cache_hit_rate_json_value(rate: Option<f64>) -> serde_json::Value {
    rate.map_or(serde_json::Value::Null, |value| {
        serde_json::json!(rounded_cache_hit_rate(value))
    })
}

pub(super) fn cache_hit_rate_csv_value(rate: Option<f64>) -> String {
    rate.map_or_else(String::new, |value| {
        format!("{:.2}", rounded_cache_hit_rate(value))
    })
}

pub(super) fn cost_json_value(
    cost: f64,
    currency: Option<&CurrencyConverter>,
) -> serde_json::Value {
    match currency {
        Some(conv) => {
            let converted = conv.convert(cost);
            if converted.is_nan() {
                serde_json::Value::Null
            } else {
                serde_json::json!(converted)
            }
        }
        None => {
            if cost.is_nan() {
                serde_json::Value::Null
            } else {
                serde_json::json!(cost)
            }
        }
    }
}

pub(super) fn styled_cell(text: &str, color: Option<Color>, bold: bool) -> Cell {
    let mut cell = Cell::new(text);
    if let Some(c) = color {
        cell = cell.fg(c);
    }
    if bold {
        cell = cell.add_attribute(Attribute::Bold);
    }
    cell
}

pub(super) fn header_cell(text: &str, use_color: bool) -> Cell {
    let mut cell = Cell::new(text).add_attribute(Attribute::Bold);
    if use_color {
        cell = cell.fg(Color::Cyan);
    }
    cell
}

/// `UTF8_FULL` with solid inner borders and a single-line header separator (├─┼─┤)
/// instead of the double-line one (╞═╪═╡).
const TABLE_STYLE: TableStyle = UTF8_FULL
    .with_solid_inner_borders()
    .header_separator(LineStyle::new('├', '─', '┼', '┤'));

/// Create a table with the standard style and dynamic content arrangement.
pub(super) fn create_styled_table() -> Table {
    let mut table = Table::new();
    table
        .load_style(TABLE_STYLE)
        .set_content_arrangement(ContentArrangement::Dynamic);
    table
}

pub(super) fn right_cell(text: &str, color: Option<Color>, bold: bool) -> Cell {
    let mut cell = Cell::new(text).set_alignment(CellAlignment::Right);
    if let Some(c) = color {
        cell = cell.fg(c);
    }
    if bold {
        cell = cell.add_attribute(Attribute::Bold);
    }
    cell
}

/// Escape a string for CSV output (RFC 4180 compatible quoting).
///
/// Wraps the value in double quotes and doubles any embedded quotes if the
/// input contains a comma, double quote, newline, or carriage return.
pub(crate) fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp)]
mod tests {
    use super::{
        NumberFormat, cache_hit_rate_csv_value, cache_hit_rate_json_value, compare_cost,
        format_cache_hit_rate, format_compact, format_cost, format_number,
    };

    #[test]
    fn format_number_with_commas() {
        let fmt = NumberFormat::default();
        assert_eq!(format_number(0, fmt), "0");
        assert_eq!(format_number(999, fmt), "999");
        assert_eq!(format_number(1000, fmt), "1,000");
        assert_eq!(format_number(1_234_567, fmt), "1,234,567");
    }

    #[test]
    fn grouped_numbers_match_locale_reference() {
        for locale in ["en", "de", "fr", "ru", "zh"] {
            let fmt = NumberFormat::from_locale(Some(locale)).unwrap();
            for n in [
                0_i64,
                7,
                99,
                999,
                1000,
                10000,
                -1234,
                -1_000_000,
                1_234_567_890,
            ] {
                let raw = n.abs().to_string();
                let expected = raw
                    .chars()
                    .rev()
                    .enumerate()
                    .fold(String::new(), |mut out, (i, digit)| {
                        if i > 0 && i % 3 == 0 {
                            out.push(fmt.group_sep);
                        }
                        out.push(digit);
                        out
                    })
                    .chars()
                    .rev()
                    .collect::<String>();
                assert_eq!(
                    format_number(n, fmt),
                    format!("{}{expected}", if n < 0 { "-" } else { "" })
                );
            }
        }
    }

    #[test]
    fn format_compact_units() {
        let fmt = NumberFormat::default();
        assert_eq!(format_compact(0, fmt), "0");
        assert_eq!(format_compact(999, fmt), "999");
        assert_eq!(format_compact(1_000, fmt), "1.0K");
        assert_eq!(format_compact(1_500, fmt), "1.5K");
        assert_eq!(format_compact(1_000_000, fmt), "1.0M");
        assert_eq!(format_compact(2_500_000, fmt), "2.5M");
        assert_eq!(format_compact(1_000_000_000, fmt), "1.0B");
    }

    #[test]
    fn format_cost_handles_nan() {
        assert_eq!(format_cost(f64::NAN, None), "N/A");
        assert_eq!(format_cost(1.234, None), "$1.23");
    }

    #[test]
    fn cache_hit_rate_formats_for_table_json_and_csv() {
        assert_eq!(format_cache_hit_rate(Some(12.345)), "12.3%");
        assert_eq!(format_cache_hit_rate(None), "N/A");
        assert_eq!(
            cache_hit_rate_json_value(Some(12.345)),
            serde_json::json!(12.35)
        );
        assert_eq!(cache_hit_rate_json_value(None), serde_json::Value::Null);
        assert_eq!(cache_hit_rate_csv_value(Some(12.345)), "12.35");
        assert_eq!(cache_hit_rate_csv_value(None), "");
    }

    #[test]
    fn cost_json_value_nan_is_null() {
        assert_eq!(
            super::cost_json_value(f64::NAN, None),
            serde_json::Value::Null
        );
    }

    #[test]
    fn cost_json_value_normal() {
        let val = super::cost_json_value(1.5, None);
        assert_eq!(val.as_f64().unwrap(), 1.5);
    }

    #[test]
    fn from_locale_none_returns_default() {
        let fmt = NumberFormat::from_locale(None).unwrap();
        assert_eq!(format_number(1000, fmt), "1,000");
    }

    #[test]
    fn from_locale_empty_returns_default() {
        let fmt = NumberFormat::from_locale(Some("")).unwrap();
        assert_eq!(format_number(1000, fmt), "1,000");
    }

    #[test]
    fn from_locale_de_uses_dot_separator() {
        let fmt = NumberFormat::from_locale(Some("de")).unwrap();
        assert_eq!(format_number(1000, fmt), "1.000");
    }

    #[test]
    fn from_locale_fr_uses_space_separator() {
        let fmt = NumberFormat::from_locale(Some("fr")).unwrap();
        assert_eq!(format_number(1000, fmt), "1 000");
    }

    #[test]
    fn from_locale_with_region_suffix() {
        let fmt = NumberFormat::from_locale(Some("de-DE")).unwrap();
        assert_eq!(format_number(1000, fmt), "1.000");
    }

    #[test]
    fn from_locale_unsupported_returns_error() {
        assert!(NumberFormat::from_locale(Some("ja")).is_err());
    }

    #[test]
    fn format_compact_with_de_locale() {
        let fmt = NumberFormat::from_locale(Some("de")).unwrap();
        assert_eq!(format_compact(1500, fmt), "1,5K");
    }

    #[test]
    fn format_number_negative() {
        let fmt = NumberFormat::default();
        assert_eq!(format_number(-1234, fmt), "-1,234");
    }

    #[test]
    fn compare_cost_normal_values() {
        use std::cmp::Ordering;
        assert_eq!(compare_cost(1.0, 2.0), Ordering::Less);
        assert_eq!(compare_cost(2.0, 1.0), Ordering::Greater);
        assert_eq!(compare_cost(1.0, 1.0), Ordering::Equal);
    }

    #[test]
    fn compare_cost_nan_handling() {
        use std::cmp::Ordering;
        assert_eq!(compare_cost(f64::NAN, f64::NAN), Ordering::Equal);
        assert_eq!(compare_cost(f64::NAN, 1.0), Ordering::Greater);
        assert_eq!(compare_cost(1.0, f64::NAN), Ordering::Less);
    }

    #[test]
    fn compare_cost_zero_and_negative() {
        use std::cmp::Ordering;
        assert_eq!(compare_cost(0.0, 0.0), Ordering::Equal);
        assert_eq!(compare_cost(-1.0, 1.0), Ordering::Less);
    }
}
