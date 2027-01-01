use crate::consts::UNKNOWN;
use crate::core::AdvisorUsage;
use serde_json::Value;

/// Read just the fields not projected by the shared session reader. Never
/// reject the executor because an optional iteration has an unexpected shape.
#[derive(serde::Deserialize)]
pub(super) struct Usage {
    iterations: Option<Value>,
}

impl Usage {
    pub(super) fn advisors(&self) -> Vec<AdvisorUsage> {
        let Some(Value::Array(rows)) = &self.iterations else {
            return Vec::new();
        };
        rows.iter().filter_map(advisor).collect()
    }
}

fn count(value: &Value) -> Option<i64> {
    if value.is_null() {
        Some(0)
    } else {
        value.as_i64().filter(|n| *n >= 0)
    }
}

fn advisor(row: &Value) -> Option<AdvisorUsage> {
    // Ordinary message iterations are already in the outer usage totals.
    if row["type"] != "advisor_message" {
        return None;
    }
    let model = row["model"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(UNKNOWN);
    let model = super::parser::normalize_model_name(model);
    if model.is_empty() || model == "<synthetic>" {
        return None;
    }
    let usage = AdvisorUsage {
        model,
        input: count(&row["input_tokens"])?,
        output: count(&row["output_tokens"])?,
        cache_read: count(&row["cache_read_input_tokens"])?,
        cache_write: count(&row["cache_creation_input_tokens"])?,
        cache_write_1h: count(&row["cache_creation"]["ephemeral_1h_input_tokens"])?,
        reasoning: count(&row["reasoning_output_tokens"])?,
    };
    if usage.cache_write_1h > usage.cache_write
        || [
            usage.input,
            usage.output,
            usage.cache_read,
            usage.cache_write,
            usage.reasoning,
        ] == [0; 5]
    {
        return None;
    }
    Some(usage)
}
