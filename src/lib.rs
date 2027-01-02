//! `ccstats` is a local-first library and CLI for token and cost analytics from
//! Claude Code, `OpenAI` Codex, Cursor, Grok, Kimi Code, Gemini CLI, Amp,
//! Qwen Code, Cline, Roo Code, Kilo Code, `OpenCode`, `MiMo` Code, Kilo CLI, Pi,
//! Senpi, Kimchi, Gajae Code, Prime Agent, Oh My Pi, GitHub Copilot CLI, Goose,
//! `OpenClaw`, Xum, Hermes Agent, Reasonix, Vercel Fx, Unsloth Studio, and
//! `DeepSeek Harness` local usage data.
//!
//! The public SDK entry points are [`summarize_cost`] and
//! [`summarize_cost_ranges`] for cost analytics (or
//! [`summarize_cost_ranges_with_scan_quality`] for separate shared scan error counts), [`load_codex_weekly_quota`]
//! for provider-authoritative Codex quota pace,
//! [`estimate_codex_weekly_value`] and [`estimate_codex_weekly_value_for_window`]
//! for API-equivalent weekly estimates, plus
//! [`summarize_cost_with_cli_config`] and
//! [`summarize_cost_ranges_with_cli_config`] for CLI-aligned config defaults.
//! The binary target calls [`run_cli`] to preserve the existing command-line
//! behavior.

#![warn(clippy::pedantic)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

mod activity;
mod app;
mod catalog;
mod cli;
mod config;
mod consts;
mod core;
mod credentials;
mod device_sync;
mod diagnose_cmd;
mod doctor_cmd;
mod endpoints_cmd;
mod error;
mod limits_cmd;
mod login_cmd;
mod mcp_cmd;
mod output;
mod pricing;
mod quota;
mod quota_cmd;
mod sdk;
mod serve_cmd;
mod session_details;
mod source;
mod sources_cmd;
mod sync_cmd;
mod utils;
mod verify_cmd;
mod watch_cmd;

/// Exact SDK package version for dependent application cache keys.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use activity::{
    ModelTurnUsage, ToolUsage, TurnToolBreakdown, turn_tool_breakdown,
    turn_tool_breakdown_with_cli_config,
};
pub use catalog::{
    AnalysisFilter, AnalysisSummary, AnalyticsQuality, DailyUsagePoint, DrilldownError,
    HistoryCostStatus, HourlyUsagePoint, MeasuredOutputSpeed, ModelOutputSpeed, OutputSpeed,
    OutputSpeedUnavailable, ProjectDrilldown, ProjectDrilldownSummary, SessionDrilldown,
    SourceDescriptor, SourceDiagnosticDescriptor, SourceDiagnosticStatus, UsageAnalysis,
    UsageHistory, UsageMetrics, diagnose_usage_sources, list_usage_sources,
    summarize_project_drilldown, summarize_project_drilldown_with_cli_config,
    usage_analysis_cancellable_with_cli_config, usage_analysis_with_cli_config, usage_history,
    usage_history_with_cli_config,
};
pub use sdk::{
    ApiEquivalentCostCoverage, CodexModelTokenEstimate, CodexQuotaError, CodexQuotaStatus,
    CodexWeeklyQuota, CodexWeeklyValueError, CodexWeeklyValueEstimate, CodexWeeklyValueWindow,
    CodexWeeklyValueWindowError, CostSummary, CurrentUsageWindow, ForecastBasis,
    ForecastConfidence, ForecastInput, ForecastReason, GrokApiEquivalentCostSummary, LimitForecast,
    ModelCostSummary, MultiCostSummary, MultiSummaryOptions, QuotaSample, ScanErrorCounts,
    SdkError, SummaryOptions, TokenBreakdown, UsageRange, UsageSource,
    current_usage_date_with_cli_config, current_usage_windows_with_cli_config,
    estimate_codex_weekly_value, estimate_codex_weekly_value_for_window, forecast_limit,
    load_codex_weekly_quota, summarize_cost, summarize_cost_ranges,
    summarize_cost_ranges_with_cli_config, summarize_cost_ranges_with_scan_quality,
    summarize_cost_with_cli_config,
};
pub use source::session_titles::{SessionTitle, SessionTitleOrigin, load_session_titles};

use clap::Parser;
use jiff::Timestamp;
use jiff::civil::Date;

use app::{CommandContext, handle_all_sources_command, handle_source_command};
use cli::{Cli, Commands, SourceCommand, parse_command};
use config::Config;
use core::DateFilter;
use output::NumberFormat;
use pricing::{CurrencyConverter, PricingDb};
use source::{
    ALL_SOURCES, CodexScope, CodexSource, auto_detected_source_name, get_source,
    ready_source_names, source_choices, suggest_source,
};
use utils::{Timezone, parse_date};

enum TimezoneSource {
    Cli,
    Config,
}

fn load_config(is_statusline: bool) -> Config {
    let config_result = if is_statusline {
        Config::try_load_quiet()
    } else {
        Config::try_load()
    };
    match config_result {
        Ok(config) => config,
        Err(err) => {
            eprintln!("Error: {err}");
            std::process::exit(1);
        }
    }
}

fn resolve_timezone(timezone: Option<&str>, cli_timezone_was_set: bool) -> Timezone {
    let timezone_source = if cli_timezone_was_set {
        Some(TimezoneSource::Cli)
    } else if timezone.is_some() {
        Some(TimezoneSource::Config)
    } else {
        None
    };

    match Timezone::parse(timezone) {
        Ok(tz) => tz,
        Err(err) => {
            if let Some(TimezoneSource::Config) = timezone_source {
                eprintln!("Warning: {err}. Falling back to local timezone.");
                Timezone::Local
            } else {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
    }
}

fn resolve_number_format(locale: Option<&str>) -> NumberFormat {
    match NumberFormat::from_locale(locale) {
        Ok(format) => format,
        Err(err) => {
            eprintln!("Warning: {err}. Using default locale.");
            NumberFormat::default()
        }
    }
}

fn parse_date_flag(value: Option<&str>, flag: &str) -> Option<Date> {
    value.map(|s| match parse_date(s) {
        Ok(date) => date,
        Err(err) => {
            eprintln!("{flag}: {err}");
            std::process::exit(1);
        }
    })
}

fn validate_date_range(since: Option<Date>, until: Option<Date>) {
    if let (Some(s), Some(u)) = (since, until)
        && s > u
    {
        eprintln!("Error: --since ({s}) is after --until ({u})");
        std::process::exit(1);
    }
}

fn validate_week_start(cli: &Cli, source_cmd: SourceCommand) {
    if cli.start_of_week.is_some() && source_cmd != SourceCommand::Weekly {
        eprintln!("Error: --start-of-week only supports the weekly command");
        std::process::exit(1);
    }
}

fn validate_monthly_budget(cli: &Cli, source_cmd: SourceCommand) {
    let Some(monthly_budget) = cli.monthly_budget else {
        return;
    };
    if !monthly_budget.is_finite() || monthly_budget <= 0.0 {
        eprintln!("Error: --monthly-budget must be a positive number");
        std::process::exit(1);
    }
    if source_cmd != SourceCommand::Monthly {
        eprintln!("Error: --monthly-budget only supports the monthly command");
        std::process::exit(1);
    }
    if !cli.show_cost() {
        eprintln!("Error: --monthly-budget requires cost display; remove --no-cost or --cost hide");
        std::process::exit(1);
    }
}

fn build_date_filter(
    source_cmd: SourceCommand,
    today: Date,
    since: Option<Date>,
    until: Option<Date>,
) -> DateFilter {
    if source_cmd.needs_today_filter() {
        DateFilter::new(Some(today), Some(today))
    } else {
        DateFilter::new(since, until)
    }
}

fn load_pricing_db(cli: &Cli, needs_pricing: bool, is_statusline: bool) -> PricingDb {
    if !needs_pricing {
        PricingDb::default()
    } else if is_statusline {
        PricingDb::load_quiet(cli.offline, cli.strict_pricing)
    } else {
        PricingDb::load(cli.offline, cli.strict_pricing)
    }
}

fn unknown_source_message(input: &str) -> String {
    let available = source_choices().join(", ");
    if let Some(suggested) = suggest_source(input) {
        format!(
            "Error: unknown source '{input}'. Did you mean '{suggested}'? Available: {available}"
        )
    } else {
        format!("Error: unknown source '{input}'. Available: {available}")
    }
}

fn resolve_source_name<'a>(
    source_hint: Option<&'static str>,
    source_override: Option<&'a str>,
    source_cmd: SourceCommand,
) -> Option<&'a str> {
    if matches!(source_cmd, SourceCommand::Doctor | SourceCommand::Sources) {
        return Some("claude");
    }

    if source_cmd == SourceCommand::Limits
        || matches!(
            source_cmd,
            SourceCommand::Watch { .. }
                | SourceCommand::Verify
                | SourceCommand::Serve
                | SourceCommand::Mcp
        )
    {
        return Some(source_override.unwrap_or(ALL_SOURCES));
    }

    match (source_hint, source_override) {
        (Some(hint), Some(override_name)) => {
            Some(resolve_overridden_command_source(hint, override_name))
        }
        (Some(hint), None) => Some(hint),
        (None, Some(name)) => Some(name),
        (None, None) => auto_detected_source_name(&ready_source_names()),
    }
}

fn resolve_overridden_command_source(hint: &'static str, override_name: &str) -> &'static str {
    if override_name.eq_ignore_ascii_case(ALL_SOURCES) {
        eprintln!("Error: command source '{hint}' conflicts with --source all");
        std::process::exit(1);
    }

    let Some(override_source) = get_source(override_name) else {
        eprintln!("{}", unknown_source_message(override_name));
        std::process::exit(1);
    };
    if override_source.name() != hint {
        eprintln!(
            "Error: command source '{hint}' conflicts with --source '{}'",
            override_source.name()
        );
        std::process::exit(1);
    }
    override_source.name()
}

fn load_currency_converter(
    cli: &Cli,
    needs_pricing: bool,
    is_statusline: bool,
) -> Option<CurrencyConverter> {
    if !needs_pricing {
        return None;
    }

    cli.currency.as_ref().map(|code| {
        let Some(converter) = CurrencyConverter::load(code, cli.offline) else {
            eprintln!(
                "Error: failed to load exchange rate for '{code}'. Use a supported currency with cached rates, refresh rates without --offline, or omit --currency."
            );
            std::process::exit(1);
        };
        if !is_statusline && converter.currency_code() != "USD" {
            eprintln!(
                "Converting costs to {} (rate: displayed as {})",
                converter.currency_code(),
                converter.format(1.0)
            );
        }
        converter
    })
}

fn validate_source_breakdown(cli: &Cli, source_name: &str, source_cmd: SourceCommand) {
    if !cli.source_breakdown {
        return;
    }
    if !source_cmd.supports_source_breakdown() {
        eprintln!(
            "Error: {} does not support --source-breakdown",
            source_cmd.cli_name()
        );
        std::process::exit(1);
    }
    if !source_name.eq_ignore_ascii_case(ALL_SOURCES) {
        eprintln!("Error: --source-breakdown requires --source all");
        std::process::exit(1);
    }
}

fn validate_codex_scope(scope: CodexScope, source_name: &str) {
    if scope == CodexScope::All {
        return;
    }

    if source_name.eq_ignore_ascii_case(ALL_SOURCES) {
        eprintln!("Error: --codex-scope only supports the Codex source");
        std::process::exit(1);
    }

    let Some(source) = get_source(source_name) else {
        return;
    };
    if source.name() != "codex" {
        eprintln!("Error: --codex-scope only supports the Codex source");
        std::process::exit(1);
    }
}

fn validate_quota_currency(cli: &Cli, source_cmd: SourceCommand, currency_was_set: bool) {
    if source_cmd == SourceCommand::Quota
        && cli.show_cost()
        && currency_was_set
        && cli
            .currency
            .as_deref()
            .is_some_and(|currency| !currency.eq_ignore_ascii_case("USD"))
    {
        eprintln!(
            "Error: --currency is not supported for quota estimates; API-equivalent value is reported in USD"
        );
        std::process::exit(1);
    }
}

fn dispatch_command(source_name: &str, source_cmd: SourceCommand, context: &CommandContext<'_>) {
    if source_name.eq_ignore_ascii_case(ALL_SOURCES) {
        return handle_all_sources_command(source_cmd, context);
    }

    let Some(source) = get_source(source_name) else {
        eprintln!("{}", unknown_source_message(source_name));
        std::process::exit(1);
    };

    if source.name() == "codex" {
        let scoped_source = CodexSource::with_scope(context.cli.codex_scope);
        return handle_source_command(&scoped_source, source_cmd, context);
    }

    handle_source_command(source, source_cmd, context);
}

/// Run the `ccstats` CLI using process arguments.
///
/// This is intended for the binary target. SDK consumers should prefer
/// [`summarize_cost`], [`summarize_cost_ranges`], or their CLI-config variants
/// so they receive structured data instead of rendered CLI output.
pub fn run_cli() {
    let raw_cli = Cli::parse();
    let parsed_command = parse_command(raw_cli.command.as_ref());
    let source_cmd = parsed_command.command;
    validate_week_start(&raw_cli, source_cmd);
    if let Some(Commands::Login { target }) = &raw_cli.command {
        crate::login_cmd::handle_login(target);
        return;
    }
    let cli_timezone_was_set = raw_cli.timezone.is_some();
    let cli_currency_was_set = raw_cli.currency.is_some();
    let is_statusline = source_cmd.is_statusline();

    let config = load_config(is_statusline);
    let cli = raw_cli.with_config(&config);
    crate::source::set_disabled(cli.no_cache);
    validate_quota_currency(&cli, source_cmd, cli_currency_was_set);
    let timezone = resolve_timezone(cli.timezone.as_deref(), cli_timezone_was_set);
    if let Some(Commands::Sync { command }) = &cli.command {
        crate::sync_cmd::handle(command, &cli, &config, timezone);
        return;
    }
    let number_format = resolve_number_format(cli.locale.as_deref());

    let jq_filter = cli.jq.as_deref();
    let since = parse_date_flag(cli.since.as_deref(), "--since");
    let until = parse_date_flag(cli.until.as_deref(), "--until");
    validate_date_range(since, until);
    validate_monthly_budget(&cli, source_cmd);

    let today = timezone.to_fixed_offset(Timestamp::now()).date();
    let budget_as_of = until.map_or(today, |end| end.min(today));
    let filter = build_date_filter(source_cmd, today, since, until);
    let show_cost = cli.show_cost();
    let source_name = resolve_source_name(
        parsed_command.source_hint,
        cli.source.as_deref(),
        source_cmd,
    );
    if !cli.details && (!cli.details_workdir.is_empty() || cli.details_exclude_subagents) {
        eprintln!("Error: --details-workdir and --details-exclude-subagents require --details");
        std::process::exit(1);
    }
    if cli.details
        && (source_cmd != SourceCommand::Session
            || !cli.json
            || cli.csv
            || !matches!(
                source_name.and_then(get_source).map(source::Source::name),
                Some("claude" | "codex")
            ))
    {
        eprintln!("Error: --details requires session --json with --source claude or codex");
        std::process::exit(1);
    }
    if source_name.is_none() && is_statusline {
        println!();
        return;
    }

    let metadata_only = matches!(
        source_cmd,
        SourceCommand::Doctor | SourceCommand::Sources | SourceCommand::Diagnose
    ) || source_name.is_none();
    let needs_pricing = !metadata_only && (is_statusline || show_cost || cli.details);
    // Top ranks by cost even when the column is hidden. Use local prices
    // without enabling pricing refreshes or currency conversion.
    let hidden_top =
        !metadata_only && !show_cost && matches!(source_cmd, SourceCommand::Top { .. });
    let pricing_db = if hidden_top {
        PricingDb::for_hidden_ranking(cli.strict_pricing)
    } else {
        load_pricing_db(&cli, needs_pricing, is_statusline)
    };
    if let Some(source_name) = source_name {
        validate_source_breakdown(&cli, source_name, source_cmd);
        validate_codex_scope(cli.codex_scope, source_name);
    }
    let needs_currency = source_name.is_some()
        && source_cmd != SourceCommand::Quota
        && needs_pricing
        && !cli.details;
    let currency_converter = load_currency_converter(&cli, needs_currency, is_statusline);
    let devices =
        crate::sync_cmd::resolve_report_devices(&cli, &config, source_cmd, source_name, timezone);

    let context = CommandContext {
        filter: &filter,
        cli: &cli,
        pricing_db: &pricing_db,
        timezone,
        number_format,
        jq_filter,
        currency: currency_converter.as_ref(),
        budget_as_of,
        devices: devices.as_ref(),
    };
    match source_name {
        Some(source_name) => dispatch_command(source_name, source_cmd, &context),
        None => crate::doctor_cmd::handle_doctor(&context),
    }

    if cli.debug && needs_pricing {
        for diagnostic in pricing_db.pricing_diagnostics() {
            eprintln!("{diagnostic}");
        }
    }
}
