//! Tolerant reading of rollout payloads that are not objects.

use std::marker::PhantomData;

use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

/// Quota data only lives in object payloads. Other tools append to rollout
/// files too, so a scalar or array payload is an unrelated record, not a
/// corrupt snapshot; a malformed object still fails.
pub(super) fn object_or_none<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    deserializer.deserialize_any(ObjectOrNone(PhantomData))
}

struct ObjectOrNone<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectOrNone<T> {
    type Value = Option<T>;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a rollout payload")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(Some)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(None)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::super::quota::snapshot_from_line;

    #[test]
    fn non_object_payloads_are_not_quota_records() {
        for payload in [
            r#""error""#,
            r#"["a",{"b":1}]"#,
            "-1",
            "1",
            "1.5",
            "true",
            "null",
        ] {
            let line = format!(
                r#"{{"timestamp": "2026-08-21T09:00:01Z", "type": "event_msg", "payload": {payload}}}"#
            );

            assert!(snapshot_from_line(&line).unwrap().is_none(), "{payload}");
        }
    }

    #[test]
    fn malformed_object_payload_is_an_error() {
        let line = r#"{"timestamp":"2026-08-21T09:00:00Z","type":"event_msg","payload":{"type":"token_count","rate_limits":"error"}}"#;

        assert!(snapshot_from_line(line).is_err());
    }
}
