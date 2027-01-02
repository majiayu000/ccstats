mod codex_scope;
mod cost_coverage;
mod period_table;
mod source_breakdown;

use std::collections::HashMap;

use crate::cli::{Cli, SourceCommand, TopDimension};
use crate::core::{
    BlockStats, DateFilter, LoadResult, ProjectStats, SessionStats, ToolSummary, aggregate_tools,
};
use crate::output::NumberFormat;
use crate::output::{
    BlockTableOptions, MonthlyBudgetOptions, OutputFormat, Period, ProjectTableOptions,
    SessionTableOptions, StatuslineHook, TopRow, TopTableOptions, add_monthly_budget_to_json,
    append_data_quality_csv_comment, monthly_budget_reports, output_block_csv, output_block_json,
    output_monthly_budget_csv, output_period_csv_with_quality, output_period_json_with_quality,
    output_project_csv, output_project_json, output_session_csv, output_session_json,
    output_tools_csv, output_tools_json, output_top_csv, output_top_json, print_block_table,
    print_project_table, print_session_table, print_statusline, print_statusline_json_with_quality,
    print_tools_table, print_top_table, rank_by_model, rank_by_model_with_cost_mode,
    rank_by_project,
};
use crate::pricing::{CostDisplayMode, PricingDb};
use crate::source::{
    Capabilities, CodexScope, CostCoverage, GrokCostReport, Source, load_blocks, load_daily,
    load_grok_daily_with_cost, load_projects, load_sessions, load_tool_calls,
};
use crate::utils::{Timezone, filter_json};

/// Print JSON output, optionally filtering through jq
pub(crate) fn print_json(json: &str, jq_filter: Option<&str>) {
    match jq_filter {
        Some(filter) => match filter_json(json, filter) {
            Ok(filtered) => print!("{filtered}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
        None => println!("{json}"),
    }
}

pub(crate) struct CommandContext<'a> {
    pub(crate) filter: &'a DateFilter,
    pub(crate) cli: &'a Cli,
    pub(crate) pricing_db: &'a PricingDb,
    pub(crate) timezone: Timezone,
    pub(crate) number_format: NumberFormat,
    pub(crate) jq_filter: Option<&'a str>,
    pub(crate) currency: Option<&'a crate::pricing::CurrencyConverter>,
    pub(crate) budget_as_of: jiff::civil::Date,
    /// Other devices' synced rows; `None` keeps reports to this device.
    pub(crate) devices: Option<&'a crate::device_sync::DeviceMerge>,
}

/// Merge other devices' rows for one source; drop local rows when `--devices` names another device.
pub(crate) fn apply_devices(
    devices: Option<&crate::device_sync::DeviceMerge>,
    source_name: &str,
    filter: &DateFilter,
    result: &mut LoadResult,
) {
    let Some(devices) = devices else {
        return;
    };
    if !devices.include_local {
        *result = LoadResult::default();
    }
    crate::core::merge_day_stats(
        &mut result.day_stats,
        devices.day_stats_for(source_name, filter),
    );
}

pub(crate) fn print_no_data_hint(source_name: &str, category: &str) {
    println!(
        "No {source_name} {category} data found in the selected date range.\nHint: widen --since/--until, try `today`, or run `ccstats sources` to pick a different --source."
    );
}

fn codex_scope_for_source(source: &dyn Source, ctx: &CommandContext<'_>) -> Option<CodexScope> {
    (source.name() == "codex" && ctx.cli.codex_scope != CodexScope::All)
        .then_some(ctx.cli.codex_scope)
}

fn source_label(source: &dyn Source, ctx: &CommandContext<'_>) -> String {
    match codex_scope_for_source(source, ctx) {
        Some(scope) => format!("{} ({})", source.display_name(), scope.label()),
        None => source.display_name().to_string(),
    }
}

pub(super) fn should_render_empty_structured_result(
    result: &LoadResult,
    ctx: &CommandContext<'_>,
) -> bool {
    result.day_stats.is_empty()
        && result.data_quality().has_warnings()
        && matches!(
            ctx.cli.output_format(),
            OutputFormat::Json | OutputFormat::Csv
        )
}

fn handle_session(source: &dyn Source, ctx: &CommandContext<'_>) {
    if ctx.cli.details {
        match crate::session_details::report(source, ctx) {
            Ok(report) => print_json(&report.to_string(), ctx.jq_filter),
            Err(error) => {
                eprintln!("Session details: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    let sessions = load_sessions(source, ctx.filter, ctx.timezone, false);
    if sessions.is_empty() {
        print_no_data_hint(&source_label(source, ctx), "session");
        return;
    }

    render_session(&sessions, source, ctx);
}

fn render_session(sessions: &[SessionStats], source: &dyn Source, ctx: &CommandContext<'_>) {
    let scope = codex_scope_for_source(source, ctx);
    match ctx.cli.output_format() {
        OutputFormat::Csv => {
            let csv = output_session_csv(
                sessions,
                ctx.pricing_db,
                ctx.cli.sort_order(),
                ctx.cli.show_cost(),
                source.capabilities().has_cache_read,
                ctx.currency,
            );
            print!("{}", codex_scope::annotate_csv(csv, scope));
        }
        OutputFormat::Json => {
            let json = output_session_json(
                sessions,
                ctx.pricing_db,
                ctx.cli.sort_order(),
                ctx.cli.show_cost(),
                source.capabilities().has_cache_read,
                ctx.currency,
            );
            let json = codex_scope::annotate_json(&json, scope);
            print_json(&json, ctx.jq_filter);
        }
        OutputFormat::Table => {
            let label = source_label(source, ctx);
            print_session_table(
                sessions,
                ctx.pricing_db,
                SessionTableOptions {
                    order: ctx.cli.sort_order(),
                    use_color: ctx.cli.use_color(),
                    compact: ctx.cli.compact,
                    show_cost: ctx.cli.show_cost(),
                    supports_cache_read: source.capabilities().has_cache_read,
                    number_format: ctx.number_format,
                    source_label: &label,
                    timezone: ctx.timezone,
                    currency: ctx.currency,
                },
            );
        }
    }
}

fn handle_project(source: &dyn Source, ctx: &CommandContext<'_>) {
    let projects = load_projects(source, ctx.filter, ctx.timezone, false);
    if projects.is_empty() {
        print_no_data_hint(source.display_name(), "project");
        return;
    }

    render_project(&projects, source, ctx);
}

fn render_project(projects: &[ProjectStats], source: &dyn Source, ctx: &CommandContext<'_>) {
    // Project output sorts by cost even without a Cost column. Load only
    // after a supported source produced rows; never refresh prices or FX.
    let hidden_prices =
        (!ctx.cli.show_cost()).then(|| PricingDb::for_hidden_ranking(ctx.cli.strict_pricing));
    let pricing_db = hidden_prices.as_ref().unwrap_or(ctx.pricing_db);
    match ctx.cli.output_format() {
        OutputFormat::Csv => {
            let csv = output_project_csv(
                projects,
                pricing_db,
                ctx.cli.sort_order(),
                ctx.cli.show_cost(),
                source.capabilities().has_cache_read,
                ctx.currency,
            );
            print!("{csv}");
        }
        OutputFormat::Json => {
            let json = output_project_json(
                projects,
                pricing_db,
                ctx.cli.sort_order(),
                ctx.cli.show_cost(),
                source.capabilities().has_cache_read,
                ctx.currency,
            );
            print_json(&json, ctx.jq_filter);
        }
        OutputFormat::Table => print_project_table(
            projects,
            pricing_db,
            ProjectTableOptions {
                order: ctx.cli.sort_order(),
                use_color: ctx.cli.use_color(),
                compact: ctx.cli.compact,
                show_cost: ctx.cli.show_cost(),
                supports_cache_read: source.capabilities().has_cache_read,
                source_label: source.display_name(),
                number_format: ctx.number_format,
                currency: ctx.currency,
            },
        ),
    }
}

fn handle_blocks(source: &dyn Source, ctx: &CommandContext<'_>) {
    let blocks = load_blocks(source, ctx.filter, ctx.timezone, false);
    if blocks.is_empty() {
        print_no_data_hint(source.display_name(), "session window");
        return;
    }

    render_blocks(&blocks, source, ctx);
}

fn render_blocks(blocks: &[BlockStats], source: &dyn Source, ctx: &CommandContext<'_>) {
    match ctx.cli.output_format() {
        OutputFormat::Csv => {
            let csv = output_block_csv(
                blocks,
                ctx.pricing_db,
                ctx.cli.sort_order(),
                ctx.cli.show_cost(),
                source.capabilities().has_cache_read,
                ctx.currency,
            );
            print!("{csv}");
        }
        OutputFormat::Json => {
            let json = output_block_json(
                blocks,
                ctx.pricing_db,
                ctx.cli.sort_order(),
                ctx.cli.show_cost(),
                source.capabilities().has_cache_read,
                ctx.currency,
            );
            print_json(&json, ctx.jq_filter);
        }
        OutputFormat::Table => print_block_table(
            blocks,
            ctx.pricing_db,
            BlockTableOptions {
                order: ctx.cli.sort_order(),
                use_color: ctx.cli.use_color(),
                compact: ctx.cli.compact,
                show_cost: ctx.cli.show_cost(),
                supports_cache_read: source.capabilities().has_cache_read,
                source_label: source.display_name(),
                number_format: ctx.number_format,
                currency: ctx.currency,
            },
        ),
    }
}

#[derive(Debug, Clone, Copy)]
struct TopRenderOptions<'a> {
    source_label: &'a str,
    supports_cache_read: bool,
    codex_scope: Option<CodexScope>,
    cost_mode: CostDisplayMode,
}

fn handle_top(
    rows: &[TopRow],
    dim: TopDimension,
    limit: usize,
    options: TopRenderOptions<'_>,
    ctx: &CommandContext<'_>,
) {
    if rows.is_empty() {
        print_no_data_hint(options.source_label, "usage");
        return;
    }

    match ctx.cli.output_format() {
        OutputFormat::Csv => {
            let csv = output_top_csv(
                rows,
                dim,
                limit,
                ctx.cli.show_cost(),
                options.supports_cache_read,
                ctx.currency,
            );
            print!("{}", codex_scope::annotate_csv(csv, options.codex_scope));
        }
        OutputFormat::Json => {
            let json = output_top_json(
                rows,
                dim,
                limit,
                ctx.cli.show_cost(),
                options.supports_cache_read,
                ctx.currency,
            );
            let json = codex_scope::annotate_json(&json, options.codex_scope);
            print_json(&json, ctx.jq_filter);
        }
        OutputFormat::Table => print_top_table(
            rows,
            TopTableOptions {
                use_color: ctx.cli.use_color(),
                compact: ctx.cli.compact,
                show_cost: ctx.cli.show_cost(),
                supports_cache_read: options.supports_cache_read,
                source_label: options.source_label,
                number_format: ctx.number_format,
                currency: ctx.currency,
                dim,
                limit,
                cost_mode: options.cost_mode,
            },
        ),
    }
}

fn handle_top_for_source(
    source: &dyn Source,
    dim: TopDimension,
    limit: usize,
    ctx: &CommandContext<'_>,
) {
    let scope = codex_scope_for_source(source, ctx);
    let label = source_label(source, ctx);
    match dim {
        TopDimension::Model => {
            let result = load_daily(source, ctx.filter, ctx.timezone, false, ctx.cli.debug);
            let rows = rank_by_model(&result.day_stats, ctx.pricing_db);
            handle_top(
                &rows,
                dim,
                limit,
                TopRenderOptions {
                    source_label: &label,
                    supports_cache_read: source.capabilities().has_cache_read,
                    codex_scope: scope,
                    cost_mode: CostDisplayMode::Total,
                },
                ctx,
            );
        }
        TopDimension::Project => {
            if !source.capabilities().has_projects {
                println!(
                    "{} does not support project ranking.\nHint: try `--dim model`, or run `ccstats sources` to inspect capabilities.",
                    source.display_name()
                );
                return;
            }
            let projects = load_projects(source, ctx.filter, ctx.timezone, false);
            let rows = rank_by_project(&projects, ctx.pricing_db);
            handle_top(
                &rows,
                dim,
                limit,
                TopRenderOptions {
                    source_label: &label,
                    supports_cache_read: source.capabilities().has_cache_read,
                    codex_scope: scope,
                    cost_mode: CostDisplayMode::Total,
                },
                ctx,
            );
        }
    }
}

fn validate_top_limit(limit: usize) -> Result<usize, String> {
    if limit == 0 {
        Err("--limit must be at least 1".to_string())
    } else if limit > 1000 {
        Err("--limit must be at most 1000".to_string())
    } else {
        Ok(limit)
    }
}

fn handle_tools(source: &dyn Source, ctx: &CommandContext<'_>) {
    let calls = load_tool_calls(source, ctx.filter, ctx.timezone);
    let summary = aggregate_tools(&calls);

    render_tools(&summary, ctx);
}

fn render_tools(summary: &ToolSummary, ctx: &CommandContext<'_>) {
    match ctx.cli.output_format() {
        OutputFormat::Csv => {
            let csv = output_tools_csv(summary);
            print!("{csv}");
        }
        OutputFormat::Json => {
            let json = output_tools_json(summary);
            print_json(&json, ctx.jq_filter);
        }
        OutputFormat::Table => print_tools_table(summary, ctx.cli.use_color()),
    }
}

/// Statusline keeps its compact single-line semantics outside generic output dispatch.
fn handle_statusline(source: &dyn Source, ctx: &CommandContext<'_>) {
    let scope = codex_scope_for_source(source, ctx);
    let label = source_label(source, ctx);
    let result = load_daily(source, ctx.filter, ctx.timezone, true, ctx.cli.debug);
    let captured_at = jiff::Timestamp::now();
    let hook = crate::quota::read_claude_hook_from_stdin().map(|hook| {
        crate::quota::append_claude_snapshot(&hook, captured_at);
        StatuslineHook {
            hook,
            cost_source: ctx.cli.cost_source,
            captured_at,
        }
    });
    if ctx.cli.json {
        let json = print_statusline_json_with_quality(
            &result.day_stats,
            ctx.pricing_db,
            &label,
            ctx.number_format,
            ctx.currency,
            source.capabilities().has_cache_read,
            Some(result.data_quality()),
            CostDisplayMode::Total,
            hook.as_ref(),
        );
        let json = codex_scope::annotate_json(&json, scope);
        print_json(&json, ctx.jq_filter);
    } else {
        print_statusline(
            &result.day_stats,
            ctx.pricing_db,
            &label,
            ctx.number_format,
            ctx.currency,
            source.capabilities().has_cache_read,
            CostDisplayMode::Total,
            hook.as_ref(),
        );
    }
}

#[allow(clippy::too_many_lines)]
fn render_period_result(
    result: &LoadResult,
    period: Period,
    caps: &Capabilities,
    codex_scope: Option<CodexScope>,
    grok_reports: Option<&HashMap<String, GrokCostReport>>,
    ctx: &CommandContext<'_>,
    flags: period_table::PeriodTableFlags,
) {
    let cost_mode = flags.cost_mode;
    let cost_coverage = CostCoverage::from_stats(result.day_stats.values().map(|day| &day.stats));
    let visible_grok_reports = ctx.cli.show_cost().then_some(grok_reports).flatten();
    let selected_grok_report = cost_coverage::selected_grok_report(visible_grok_reports);
    let monthly_budget = (period == Period::Month)
        .then_some(ctx.cli.monthly_budget)
        .flatten();

    match ctx.cli.output_format() {
        OutputFormat::Csv => {
            let csv = if let Some(budget) = monthly_budget {
                let mut csv = output_monthly_budget_csv(
                    &result.day_stats,
                    ctx.pricing_db,
                    MonthlyBudgetOptions {
                        order: ctx.cli.sort_order(),
                        breakdown: ctx.cli.breakdown,
                        show_cost: ctx.cli.show_cost(),
                        supports_cache_read: caps.has_cache_read,
                        limit: budget,
                        as_of: ctx.budget_as_of,
                        currency: ctx.currency,
                        cost_mode,
                    },
                );
                append_data_quality_csv_comment(&mut csv, Some(result.data_quality()));
                csv
            } else {
                output_period_csv_with_quality(
                    &result.day_stats,
                    period,
                    ctx.pricing_db,
                    ctx.cli.sort_order(),
                    ctx.cli.breakdown,
                    ctx.cli.show_cost(),
                    caps.has_cache_read,
                    ctx.currency,
                    Some(result.data_quality()),
                    cost_mode,
                )
            };
            let csv = cost_coverage::annotate_csv(csv, cost_coverage, selected_grok_report);
            print!("{}", codex_scope::annotate_csv(csv, codex_scope));
        }
        OutputFormat::Json => {
            let mut json = output_period_json_with_quality(
                &result.day_stats,
                period,
                ctx.pricing_db,
                ctx.cli.sort_order(),
                ctx.cli.breakdown,
                ctx.cli.show_cost(),
                caps.has_cache_read,
                ctx.currency,
                Some(result.data_quality()),
                cost_mode,
            );
            if let Some(budget) = monthly_budget {
                let reports = monthly_budget_reports(
                    &result.day_stats,
                    ctx.pricing_db,
                    ctx.cli.sort_order(),
                    budget,
                    ctx.budget_as_of,
                    ctx.currency,
                    cost_mode,
                );
                json = add_monthly_budget_to_json(&json, &reports);
            }
            json = cost_coverage::annotate_json(
                &json,
                &result.day_stats,
                period,
                visible_grok_reports,
            );
            json = codex_scope::annotate_json(&json, codex_scope);
            print_json(&json, ctx.jq_filter);
        }
        OutputFormat::Table => period_table::render(
            result,
            period,
            caps,
            codex_scope,
            visible_grok_reports,
            ctx,
            flags,
        ),
    }
}

fn handle_period(
    source: &dyn Source,
    command: SourceCommand,
    caps: &Capabilities,
    ctx: &CommandContext<'_>,
) {
    let period = match command {
        SourceCommand::Daily | SourceCommand::Today => Period::Day,
        SourceCommand::Weekly => ctx.cli.weekly_period(),
        SourceCommand::Monthly => Period::Month,
        _ => return,
    };

    let (result, grok_reports) = if source.name() == "grok" {
        let (result, reports) =
            load_grok_daily_with_cost(ctx.filter, ctx.timezone, false, ctx.cli.debug);
        (result, Some(reports))
    } else {
        let mut result = load_daily(source, ctx.filter, ctx.timezone, false, ctx.cli.debug);
        apply_devices(ctx.devices, source.name(), ctx.filter, &mut result);
        (result, None)
    };
    if result.day_stats.is_empty() && !should_render_empty_structured_result(&result, ctx) {
        print_no_data_hint(&source_label(source, ctx), "usage");
        return;
    }
    render_period_result(
        &result,
        period,
        caps,
        codex_scope_for_source(source, ctx),
        grok_reports.as_ref(),
        ctx,
        period_table::PeriodTableFlags {
            cost_mode: grok_reports
                .as_ref()
                .filter(|reports| !reports.is_empty())
                .map_or(CostDisplayMode::Total, |_| CostDisplayMode::RealOnly),
            is_today: command == SourceCommand::Today,
            source_count: None,
            largest_source: None,
            source_name: Some(source.name()),
        },
    );
}

/// Handle commands for a specific data source
pub(crate) fn handle_source_command(
    source: &dyn Source,
    command: SourceCommand,
    ctx: &CommandContext<'_>,
) {
    let caps = source.capabilities();

    match command {
        SourceCommand::Doctor => return crate::doctor_cmd::handle_doctor(ctx),
        SourceCommand::Sources => return crate::sources_cmd::handle_sources(ctx),
        SourceCommand::Quota => return crate::quota_cmd::handle_quota(ctx),
        SourceCommand::Diagnose => return crate::diagnose_cmd::handle(ctx),
        SourceCommand::Limits => return crate::limits_cmd::handle_limits(ctx),
        SourceCommand::Session => return handle_session(source, ctx),
        SourceCommand::Project => {
            if !caps.has_projects {
                println!(
                    "{} does not support project aggregation.\nHint: try `session`/`daily`, or run `ccstats sources` to inspect capabilities.",
                    source.display_name()
                );
                return;
            }
            return handle_project(source, ctx);
        }
        SourceCommand::Blocks => {
            if !caps.has_billing_blocks {
                println!(
                    "{} does not support estimated session window aggregation.\nHint: try `daily`/`session`, or run `ccstats sources` to inspect capabilities.",
                    source.display_name()
                );
                return;
            }
            return handle_blocks(source, ctx);
        }
        SourceCommand::Endpoints => return crate::endpoints_cmd::handle_endpoints(source, ctx),
        SourceCommand::Statusline => return handle_statusline(source, ctx),
        SourceCommand::Watch { once } => return crate::watch_cmd::handle(once, ctx),
        SourceCommand::Verify => return crate::verify_cmd::handle(ctx),
        SourceCommand::Serve => return crate::serve_cmd::handle(ctx),
        SourceCommand::Mcp => return crate::mcp_cmd::handle(ctx),
        SourceCommand::Tools => {
            if !caps.has_tool_calls {
                println!(
                    "Tool usage analysis is only supported for Claude source.\nHint: switch with `--source claude` (or alias `--source cc`)."
                );
                return;
            }
            return handle_tools(source, ctx);
        }
        SourceCommand::Top { dim, limit } => {
            let limit = match validate_top_limit(limit) {
                Ok(l) => l,
                Err(msg) => {
                    eprintln!("Error: {msg}");
                    std::process::exit(1);
                }
            };
            return handle_top_for_source(source, dim, limit, ctx);
        }
        SourceCommand::Daily
        | SourceCommand::Today
        | SourceCommand::Weekly
        | SourceCommand::Monthly => {}
    }

    // Period-based commands: Daily/Today/Weekly/Monthly
    handle_period(source, command, &caps, ctx);
}

fn load_all_daily(ctx: &CommandContext<'_>, quiet: bool) -> (LoadResult, Capabilities, usize) {
    let loaded = source_breakdown::load_all_sources(ctx, quiet, false);
    (loaded.combined, loaded.caps, loaded.contributing_sources)
}

fn handle_all_period(command: SourceCommand, ctx: &CommandContext<'_>) {
    let period = match command {
        SourceCommand::Daily | SourceCommand::Today => Period::Day,
        SourceCommand::Weekly => ctx.cli.weekly_period(),
        SourceCommand::Monthly => Period::Month,
        _ => return,
    };
    let is_today = command == SourceCommand::Today;

    if ctx
        .cli
        .wants_source_breakdown(crate::source::ALL_SOURCES, command)
    {
        source_breakdown::render(period, is_today, ctx);
        return;
    }

    let (result, caps, contributing_sources) = load_all_daily(ctx, false);
    if result.day_stats.is_empty() && !should_render_empty_structured_result(&result, ctx) {
        print_no_data_hint("All Sources", "usage");
        return;
    }
    render_period_result(
        &result,
        period,
        &caps,
        None,
        None,
        ctx,
        period_table::PeriodTableFlags {
            cost_mode: CostDisplayMode::Total,
            is_today,
            source_count: (contributing_sources > 1).then_some(contributing_sources),
            largest_source: None,
            source_name: None,
        },
    );
}

/// Handle aggregate commands across every registered data source.
#[allow(clippy::too_many_lines)]
pub(crate) fn handle_all_sources_command(command: SourceCommand, ctx: &CommandContext<'_>) {
    match command {
        SourceCommand::Doctor => return crate::doctor_cmd::handle_doctor(ctx),
        SourceCommand::Sources => return crate::sources_cmd::handle_sources(ctx),
        SourceCommand::Quota => {
            eprintln!("Error: quota analysis only supports the Codex source");
            std::process::exit(1);
        }
        SourceCommand::Diagnose => return crate::diagnose_cmd::handle(ctx),
        SourceCommand::Limits => return crate::limits_cmd::handle_limits(ctx),
        SourceCommand::Watch { once } => return crate::watch_cmd::handle(once, ctx),
        SourceCommand::Verify => return crate::verify_cmd::handle(ctx),
        SourceCommand::Serve => return crate::serve_cmd::handle(ctx),
        SourceCommand::Mcp => return crate::mcp_cmd::handle(ctx),
        SourceCommand::Statusline => {
            let (result, caps, _) = load_all_daily(ctx, true);
            let captured_at = jiff::Timestamp::now();
            let hook = crate::quota::read_claude_hook_from_stdin().map(|hook| {
                crate::quota::append_claude_snapshot(&hook, captured_at);
                StatuslineHook {
                    hook,
                    cost_source: ctx.cli.cost_source,
                    captured_at,
                }
            });
            if ctx.cli.json {
                let json = print_statusline_json_with_quality(
                    &result.day_stats,
                    ctx.pricing_db,
                    "All Sources",
                    ctx.number_format,
                    ctx.currency,
                    caps.has_cache_read,
                    Some(result.data_quality()),
                    CostDisplayMode::Total,
                    hook.as_ref(),
                );
                print_json(&json, ctx.jq_filter);
            } else {
                print_statusline(
                    &result.day_stats,
                    ctx.pricing_db,
                    "All Sources",
                    ctx.number_format,
                    ctx.currency,
                    caps.has_cache_read,
                    CostDisplayMode::Total,
                    hook.as_ref(),
                );
            }
            return;
        }
        SourceCommand::Top { dim, limit } => {
            let limit = match validate_top_limit(limit) {
                Ok(l) => l,
                Err(msg) => {
                    eprintln!("Error: {msg}");
                    std::process::exit(1);
                }
            };
            // Project ranking with --source all would require a unified
            // project view across sources, which we do not aggregate today.
            // Fall back to model ranking which works on the merged daily map.
            if dim == TopDimension::Project {
                println!(
                    "`--source all` does not support `top --dim project`.\nHint: pick a specific --source (e.g. claude) for project ranking."
                );
                return;
            }
            let (result, caps, _) = load_all_daily(ctx, false);
            let rows = rank_by_model_with_cost_mode(
                &result.day_stats,
                ctx.pricing_db,
                CostDisplayMode::Total,
            );
            handle_top(
                &rows,
                dim,
                limit,
                TopRenderOptions {
                    source_label: "All Sources",
                    supports_cache_read: caps.has_cache_read,
                    codex_scope: None,
                    cost_mode: CostDisplayMode::Total,
                },
                ctx,
            );
            return;
        }
        SourceCommand::Session
        | SourceCommand::Project
        | SourceCommand::Blocks
        | SourceCommand::Endpoints
        | SourceCommand::Tools => {
            println!(
                "`--source all` supports daily, weekly, monthly, today, statusline, and top views.\nHint: use a specific --source for {command:?}."
            );
            return;
        }
        SourceCommand::Daily
        | SourceCommand::Today
        | SourceCommand::Weekly
        | SourceCommand::Monthly => {}
    }

    handle_all_period(command, ctx);
}
