#[cfg(unix)]
#[test]
fn classified_scan_errors_preserve_partial_usage_and_legacy_summary() {
    use ccstats::{
        MultiSummaryOptions, UsageRange, UsageSource, summarize_cost_ranges,
        summarize_cost_ranges_with_scan_quality,
    };
    use std::{fs, os::unix::fs::PermissionsExt};
    let tmp = tempfile::tempdir().unwrap();
    let projects = tmp.path().join("projects/project");
    fs::create_dir_all(&projects).unwrap();
    let path = projects.join("one.jsonl");
    // The only test in this executable; no other environment users.
    unsafe { std::env::set_var("CLAUDE_CONFIG_DIR", tmp.path()) };
    let day = |day| {
        let date = jiff::civil::Date::new(2026, 10, day).unwrap();
        UsageRange::DateRange {
            since: Some(date),
            until: Some(date),
        }
    };
    let opts = MultiSummaryOptions {
        source: UsageSource::Claude,
        ranges: vec![day(30), day(31)],
        timezone: Some("UTC".into()),
        offline: true,
        ..Default::default()
    };
    let valid = r#"{"timestamp":"2026-10-31T06:00:00Z","message":{"id":"message-one","model":"claude-sonnet-4-20250514","usage":{"input_tokens":100,"output_tokens":20}}}"#;
    fs::write(&path, format!("{{bad\n{valid}\n")).unwrap();
    let (partial, quality) = summarize_cost_ranges_with_scan_quality(opts.clone()).unwrap();
    let legacy = summarize_cost_ranges(opts.clone()).unwrap();
    for (a, b) in partial.summaries.iter().zip(&legacy.summaries) {
        let mut a = a.clone();
        a.elapsed_ms = b.elapsed_ms;
        assert_eq!(&a, b);
        assert_eq!(
            serde_json::to_value(&a).unwrap(),
            serde_json::to_value(b).unwrap()
        );
    }
    assert_eq!(quality.record_errors, 1);
    assert_eq!(quality.read_errors, 0);
    assert_eq!(quality.discovery_errors, 0);
    assert_eq!(quality.unclassified_errors, 0);
    assert_eq!(partial.summaries[0].parse_error_entries, 1);
    assert_eq!(partial.summaries[0].tokens.total_tokens, 0);
    assert_eq!(partial.summaries[1].tokens.total_tokens, 120);

    fs::set_permissions(&path, fs::Permissions::from_mode(0o0)).unwrap();
    let cannot_read = fs::File::open(&path).is_err();
    let result = summarize_cost_ranges_with_scan_quality(opts.clone());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let (unavailable, quality) = result.unwrap();
    if cannot_read {
        assert_eq!(quality.record_errors, 0);
        assert_eq!(quality.read_errors, 1);
        assert_eq!(unavailable.summaries[0].parse_error_entries, 1);
        assert_eq!(unavailable.summaries[0].tokens.total_tokens, 0);
    } else {
        // Privileged test runners can read mode-000 files.
        assert_eq!(quality.record_errors, 1);
        assert_eq!(quality.read_errors, 0);
    }

    fs::write(&path, format!("{valid}\n")).unwrap();
    let (clean, quality) = summarize_cost_ranges_with_scan_quality(opts).unwrap();
    assert_eq!(
        quality.record_errors
            + quality.read_errors
            + quality.discovery_errors
            + quality.unclassified_errors,
        0
    );
    assert_eq!(clean.summaries[0].tokens.total_tokens, 0);
    assert_eq!(clean.summaries[1].tokens.total_tokens, 120);
}
