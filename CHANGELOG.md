# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

## [0.14.0] - 2026-12-28

### Added
- Codex usage and session reports read native `.jsonl.zst` logs in both active and archive directories. The weekly quota reader still uses plain logs.
- Warn on stderr when opening an OpenCode database in WAL mode with missing sidecars. The status line can still write JSON to stdout if the warning cannot be delivered.

### Changed
- History CSV appends `cache_creation_1h_tokens` and `reported_total_adjustment`, so the exported token columns reconcile with `total_tokens`. The existing columns keep their order.

### Fixed
- Clarify that usage reports may omit entire files when a read fails. The warning counts errors, not lost records.
- Count an active Codex rollout and its exact archived copy once. The canonical name, session identity and decoded contents must agree. Distinct sessions with identical token counts still count separately.
- Give CLI and desktop third-party notices distinct filenames on GitHub Releases.
- Keep Codex weekly quota and usage estimates available when a session file contains records whose payload is not an object.
- Count a Cursor event whose provider ID is a small number separately from events without an ID.
- Desktop Live: offer Pause and a guarded retry before the first snapshot, keep the last warning during a manual retry, and do not record a drop to zero when the scan reported errors.
- Desktop Turns & tools: separate incomplete scans from empty activity, count model calls in grouped rows, and stop rounding partial tool shares to 0% or 100%.
- Desktop Top consumers: show estimated and lower-bound amounts with their marks, rank by tokens when every cost is zero, state how many rows are shown, label project costs in their own currency, and name each failed or incomplete read.
- Desktop Overview and Cost evidence: use the same `≈` and `≥` marks, stop rounding partial model shares to 0% or 100%, show unknown source readiness as unknown, and match the footer to the open view. All Sources now leads to the source picker instead of an empty activity page.
- Desktop Limits: hide weekly quota figures once their window has reset, keep near-limit percentages from rounding onto a limit, accept budgets in cents from 0.01, and keep typed budgets separate by currency.
- Desktop History and Projects: keep calendar spacing for days without records and stop assigning undated scan errors to the selected period.
- Desktop Machines: show missing snapshots as unavailable instead of zero, refresh the sidebar readiness after a capture, and keep the saved snapshot when a source returns only scan errors.

## [0.13.0] - 2026-12-19

### Added
- Release archives include `LICENSE` and `THIRD_PARTY_NOTICES.md`, generated from the dependency tree with `cargo about`.
- Desktop installers ship `LICENSE` and `THIRD_PARTY_NOTICES.md` as app resources, covering the desktop Rust crates and the bundled npm packages and fonts.

### Changed
- `--jq` without jq on PATH now says how to fix it: install jq or run without `--jq`.
- **Breaking SDK change.** Replace the unmaintained `chrono` (RUSTSEC-2026-0543) with `jiff` 0.2 and adopt `agent-sessions` 0.5. The SDK's public times are now `jiff::Timestamp` and its dates `jiff::civil::Date`. Usage timestamps keep the previous `+00:00` RFC 3339 form; serialized SDK and sync times drop trailing zeros in fractional seconds (`.120Z` is now `.12Z`), which both libraries read as the same instant.
- Rebuild usage facts once in `usage-facts-v4.sqlite3` so timestamps before the Unix epoch use the corrected millisecond and timezone boundaries.

### Fixed
- Keep usable exchange rates when a quote is missing or invalid, and avoid repeated refresh requests for stale rates.
- Mark estimated costs in budget CSV exports and round cache hit rates consistently in CSV and JSON.
- Keep project rankings stable when costs are hidden. Reset the Live baseline on scope changes and reject mixed date windows in All Sources.
- Preserve Codex weekly quota samples across concurrent sessions and keep weekly usage visible if the monthly read fails.

## [0.12.0] - 2026-11-05

### Added
- Session drilldowns report `output_speed`: median output tokens per second per session and per model, with measured and excluded response counts, for Claude, Codex, Grok, Qwen, Copilot, Pi, Senpi and Kimchi. Other sources report `unsupported_source`, and sessions without trustworthy timing report `no_timing` instead of 0.

### Changed
- The usage-facts cache moves to `usage-facts-v3.sqlite3` and is rebuilt once.
- Raise the minimum supported Rust version to 1.89 (CLI and desktop) for `rusqlite` 0.41.
- Update `comfy-table` to 8, `dirs` to 7 and `rusqlite` to 0.41. Table rendering is unchanged.

## [0.11.1] - 2026-11-02

### Fixed
- Price Claude Sonnet 5.5, Claude Haiku 5.5 and GPT-6.1 Sol with their own rates. Haiku 5.5 short requests were overestimated about 8x, and its >100K-token request tier is now kept through aggregation and external LiteLLM prices.
- `verify` reports `tiered_pricing` for requests above a model's 100K or 272K price tier, and explicit external 1-hour cache-write prices (including zero) are used as given.

### Security
- Update `rustls-webpki` (RUSTSEC-2026-0382), `webpki-roots` (RUSTSEC-2026-0381) and `zstd` 0.14 (RUSTSEC-2026-0391).

## [0.11.0] - 2026-10-08

### Added
- Expose filtered contributing Claude/Codex source files in session drilldowns and opt-in session detail JSON. Other sources explicitly report unavailable file provenance.

### Fixed
- Keep native discovery errors visible instead of reporting a missing source.
- Compare native source file identity portably in the Windows session-details test.

### Changed
- Restore desktop CI, five-platform installers, checksums and macOS signing/notarization until the QuotaBar handover is verified.
- Add `SessionDrilldown.source_paths` to the public SDK struct; callers constructing it must supply the field. This is a breaking SDK change from 0.10.x.

## [0.10.0] - 2026-10-07

### Changed
- Move the window `burn_pct_per_hour` field into `forecast`, and remove the Claude time-to-exhaustion note from `limits` notes.
- Deprecate the ccstats desktop app: the release workflow no longer builds, signs, notarizes, or attaches desktop installers, and CI no longer builds or tests `desktop/`. QuotaBar (https://github.com/majiayu000/quotabar) is the GUI/tray surface; ccstats stays CLI + `watch` + SDK + `serve`. The `desktop/` code stays in the repository.

### Added
- `ccstats diagnose` and the read-only MCP `diagnose` tool explain locally observed Claude tokens with 14-day window baselines, exact model/endpoint version comparisons, completed-turn sample counts, subagent files, compaction times, and missing-cache-field evidence. Subscription quota weighting remains unknown. Usage-facts cache advances to v2.
- Add a burn-rate and run-out forecast to each limit window. `limits` prints a `Limit forecast (est.)` table, `watch` shows the pace and warns when a window is projected to run out before reset, and JSON and `serve` add a `forecast` object. Claude uses quota snapshots, Codex uses session snapshots, and Cursor uses the billing-cycle average. When there is too little history, the forecast is `null` with a `reason`. The SDK exports `LimitForecast` and `forecast_limit`.
- `ccstats mcp`: a read-only Model Context Protocol server on stdio with `get_limits`, `get_usage_summary`, and `doctor` tools, so coding agents can check remaining quota before heavy work. See `docs/mcp.md`.
- `ccstats sync push|status` and `--devices all|this|<label>` combine usage from several machines through a user-chosen sync directory (`--sync-dir`, `CCSTATS_SYNC_DIR`, or config `sync_dir`). Files hold only per-day source/model token facts; ccstats makes no network request for sync.

## [0.9.1] - 2026-09-26

### Fixed
- Resolve conflicting LiteLLM model aliases in a stable order so the same Claude usage and price table produce the same cost on repeated runs.

## [0.9.0]

### Added
- Opt-in `session --json --details` schema with native prompt/workdir context, per-model USD usage, request counts, and parse diagnostics for external consumers.
- Shared Claude/Codex parsing through agent-sessions, including response-only Codex usage logs.
- SDK model capacity samples, reserve-pool filtering, Astra-equivalent estimates, and the exact SDK `VERSION` constant.

### Fixed
- Include IDE-origin Codex sessions in the existing interactive scope.
- Version Claude/Codex usage-cache partitions with the shared parser version.

## [0.8.1] - 2026-09-25

### Fixed
- Refresh Claude and GPT fallback API-equivalent rates when LiteLLM pricing is unavailable, including GPT-6 cache and long-context tiers.
- Price Grok 4.7 API-equivalent usage and normalize its `grok-4.7-build` alias so recent sessions are not left unpriced.

### Changed
- Clarify that Windows desktop GitHub Releases ship an unsigned MSI. SmartScreen may prompt More info → Run anyway.

## [0.8.0] - 2026-09-18

### Added
- Shared usage-facts cache (`usage-facts-v1.sqlite3`) so Claude, Codex, and other local sources skip unchanged files. `--no-cache` rebuilds; `--debug` prints hit/miss.
- `ccstats statusline` reads Claude Code hook JSON on stdin (2.1.80+ Pro/Max `rate_limits`), with `--cost-source auto|ccstats|cc|both` and `confidence` / `captured_at` in JSON.
- Opt-in Claude quota snapshots, unified `limits` windows for Claude / Codex / Cursor, and `ccstats watch` (refreshing one-screen view, `--once`, `--warn-pct`).
- `ccstats verify` compares ccstats estimates to source-recorded costs; `ccstats serve` exposes the same JSON types on 127.0.0.1.
- `--source all` period views default to per-source subtotals; `--no-source-breakdown` keeps a combined table.

### Changed
- README is a 30-second path plus seven core sources; the full 29-source env table lives in `docs/sources.md`.
- Phase 4 presentation is CLI/`watch` first. macOS desktop GitHub Releases are fail-closed: Developer ID + App Store Connect API-key notarization required. Bundle id is `com.starlight.ccstats`.
- Release workflow notarizes and staples the desktop DMG after Tauri notarizes the `.app`, so Gatekeeper validation can succeed.

### Security
- Stop accepting Cursor secrets on `ccstats login cursor --api-key` / `--session-token` argv. Non-interactive login imports from `CURSOR_API_KEY` / `CURSOR_SESSION_TOKEN`, or from `--api-key-file` / `--session-token-file`.
- Bump `rustls` to 0.23.45 (`RUSTSEC-2026-0285`).

## [0.7.1] - 2026-09-06

### Fixed
- Keep the selected source, period, and refresh timestamp visible for empty desktop reports. The existing native IPC test continues to verify the real SDK source identity.

## [0.7.0] - 2026-09-06

### Added
- Expose unified filtered workspace analytics: summaries, projects, sessions, daily and hourly usage, with cancellation support.
- Read existing Codex and Claude session titles separately from usage totals; support local manual titles in the desktop session list without changing transcripts.
- Attribute Codex sessions to metadata IDs and recorded project directories while retaining file-scoped deduplication.

### Fixed
- Preserve both cache-write usage and session/project attribution when reusing Codex facts across restarts. Cache v3 rebuilds once from source logs because stored fields changed.

### Changed
- Refresh the desktop workspace presentation while preserving existing source diagnostics and unavailable-feature explanations.

## [0.6.0] - 2026-09-05

### Added
- Add `ccstats limits` for Codex weekly quota snapshots and Claude estimated activity windows; unavailable data stays null.
- Add `ccstats login cursor` to store a Cursor API key or session token in a local `credentials.toml`. Environment variables still take precedence. ccstats still does not read Cursor SQLite.
- Print a one-line human conclusion before table-mode daily, today, weekly, and monthly reports. The amounts reuse the table footer; JSON and CSV stdout stay structured.
### Changed
- Default CLI usage commands auto-detect ready sources instead of assuming Claude. Zero ready sources print the same output as `ccstats doctor` (statusline stays a quiet empty line); one ready source uses that provider; two or more use the existing `--source all` path. Explicit `--source`, source subcommands, and config `source` still win. The Rust SDK still defaults to Claude.

### Fixed
- Preserve Codex cache-write tokens and request-level long-context price tiers, including when reading cached usage.
- Report malformed credentials as errors and hide interactive credential input on Unix and Windows.

### Performance
- Cache unchanged Codex usage files and filter stored date ranges before expanding records. Cache format v2 rebuilds usage from source logs and stores no conversation text.

## [0.5.2] - 2026-09-03

### Added
- Desktop DMG, MSI, and AppImage installers on the existing `v*` GitHub Release workflow. Without certificates, macOS packages use an ad-hoc signature and Windows packages are unsigned.
- `--source-breakdown` for `--source all` (per-source subtotals + combined total). Default combined output unchanged. Monthly `--monthly-budget --csv` keeps budget columns.
- Expose `cache_creation_1h_tokens` in JSON, CSV, and SDK `TokenBreakdown`. `cache_creation_tokens` remains the inclusive cache-creation total; the 1-hour figure is a billed subset, not a sixth token bucket.
- Expose provider-authoritative Codex weekly quota reports through the Rust SDK with typed data and errors.
- Expand local usage support from 5 to 29 sources across nine provider batches: Gemini CLI, Amp, Qwen Code, Cline, Roo Code, and Kilo Code; OpenCode, MiMo Code, and Kilo CLI; Pi, Senpi, and Kimchi; Gajae Code, Prime Agent, and Oh My Pi; GitHub Copilot CLI and Goose; OpenClaw, Xum, and Hermes Agent; Reasonix and Vercel Fx; Unsloth Studio; and DeepSeek Harness.
- Add `ccstats doctor` for read-only, machine-readable diagnostics across all 29 registered sources.
- Document privacy boundaries, network access, and the release process.

### Changed
- `blocks` uses activity-driven 5-hour estimated session windows, not clock-aligned 00/05/10/15/20 buckets. Not an official billing reset.
- Rewrite `ARCHITECTURE.md` against the source inventory and current runtime.
- Register sources and `UsageSource` from one inventory so adding a source is a single table edit.
- `--source all` default token totals no longer include estimated-proxy rows (for example Grok context snapshots). Cost remains real-only. Estimated-proxy token counts are omitted from those default totals; they are still priced separately as `estimated_cost` when present.
- Calculate Grok 4.5 and 4.6 USD cost from per-inference `unified.jsonl` token records, including prompt-cache rates and the 200k-token whole-request pricing tier, instead of using `turn_completed.costUsdTicks` as the Grok Build weekly-allowance value.
- Improve the README first-run path, positioning, installation maintenance, and package metadata.

### Fixed
- Include the Windows ICO resource required to build the desktop MSI.
- Cline counts a session once when canonical `*.messages.json` and legacy `ui_messages.json` share an ID; legacy-only tasks still count.
- Gemini session JSON last-writes on message id like the JSONL path.
- Gemini/Google models now load from LiteLLM / fallback instead of N/A.
- Preserve Grok inference records in an atomic ccstats ledger so upstream head trimming does not remove usage that ccstats has already observed.
- Publish crates.io through short-lived OIDC credentials before creating GitHub Releases or updating Homebrew.

### Documentation
- Distinguish CLI `weekly`/`monthly` grouping of filtered history from SDK `UsageRange::ThisWeek`/`ThisMonth` current-period date ranges.

## [0.5.0] - 2026-08-20

### Changed
- Read Cursor usage from the official Admin API or dashboard usage-events API instead of local SQLite `state.vscdb` files. Token counts, cache tokens, and billed `chargedCents` come from usage events; set `CURSOR_API_KEY` or `CURSOR_SESSION_TOKEN` (no local session-token discovery).

## [0.4.1] - 2026-08-20

### Added
- Report each resolved model's pricing lookup key and source in `--debug` output without changing structured stdout.

### Changed
- Read Grok `turn_completed.usage` from `updates.jsonl` as real per-turn token, call, and server-cost statistics. Context-token snapshots remain only as `estimated_proxy` fallback.

### Fixed
- Stop treating Grok `contextTokensUsed` session snapshots as cumulative input tokens, model calls, or billed cost.

## [0.4.0] - 2026-07-17

### Added
- Add Kimi Code usage and cost statistics from `~/.kimi-code/sessions` wire logs, available through `ccstats kimi`, `--source kimi`, and alias `km`.
- Add Kimi Code daily, weekly, monthly, today, session, project, and statusline views using the existing output formats, including sub-agent usage and cache token fields.
- Add Moonshot/Kimi fallback pricing for `kimi-code/*` subscription models based on official `kimi-k2.6` API reference rates.
- Add Rust SDK source selection for Kimi Code usage summaries.
- Report prompt cache hit rate as `cache_read / (input + cache_creation + cache_read)` across table, JSON, CSV, statusline, top, session, project, and block outputs, and in Rust SDK summaries.

### Fixed
- Report cache hit rate as unavailable instead of zero for sources without a cache-read metric (Cursor, Grok, and mixed `--source all` output).

## [0.3.0] - 2026-07-16

### Added
- Add the `endpoints` subcommand for native-versus-proxy traffic and cost breakdowns.
- Add multi-range cost summaries to the Rust SDK with `summarize_cost_ranges`, `MultiSummaryOptions`, and `MultiCostSummary`.
- Add fallback pricing for GLM, DeepSeek, Qwen, and Moonshot model families.
- Expose parse data-quality metadata and pricing-source provenance in structured CLI and SDK output.

### Changed
- Separate observed proxy costs from estimated token-based proxy costs and report their provenance explicitly.
- Use the platform-appropriate pricing cache directory and honor `CLAUDE_CONFIG_DIR` when discovering Claude data.
- Make pricing model matching more conservative and surface invalid configuration instead of silently falling back.
- Align source capability discovery and structured output dispatch across the CLI and Rust SDK.

### Fixed
- Count Claude subagent (sidechain) usage and price one-hour cache creation tokens correctly.
- Honor the requested currency consistently across output modes.
- Deduplicate replayed Codex usage and repeated Claude messages across files without dropping distinct usage.
- Clamp invalid negative Claude and Cursor token counts and keep merged daily totals consistent.
- Make pricing cache writes atomic and report corrupted cache data instead of silently degrading.
- Harden Cursor database parsing and preserve parse failures in data-quality metadata.
- Exclude records outside requested SDK summary ranges.

## [0.2.65] - 2026-05-31

### Fixed
- Deduplicate repeated Claude tool-use records in `ccstats tools` so streaming progress entries with the same tool identity count once.

## [0.2.64] - 2026-05-26

### Added
- Add Grok local context-token statistics from `~/.grok/sessions`, available through `ccstats grok`, `--source grok`, and alias `gx`.
- Add Grok daily, weekly, monthly, today, session, project, and statusline views using the existing output formats.
- Add xAI/Grok pricing resolution for `grok-build` and `grok-*` models.
- Add Rust SDK source selection for Grok usage summaries.

### Changed
- Document Grok support as local context-token trend reporting, not exact provider input/output billing or Grok account quota usage.
- Track exact Grok usage support separately until Grok exposes stable `usage`, `cost_in_usd_ticks`, `input_tokens`, `output_tokens`, `cached_tokens`, and `reasoning_tokens` fields.

## [0.2.63] - 2026-05-09

### Added
- Expose a reusable Rust SDK entry point with `summarize_cost`, `SummaryOptions`, `UsageSource`, and `UsageRange`.
- Return structured cost summaries with token totals, model breakdowns, source metadata, date bounds, and pricing/currency fields.

### Changed
- Move CLI startup behind `ccstats::run_cli()` so the binary is a thin caller of the library crate.

## [0.2.62] - 2026-04-27

### Added
- `--source all` overview support for registered sources.
- Monthly budget forecasting for monthly reports.
- Experimental Cursor usage source support.

### Fixed
- Harden release metadata checks and align release preflight with the current dependency MSRV.
- Scope session and message deduplication by source file to avoid cross-file collisions.
- Add GPT-5.4 pricing fallback and fall back to USD when currency conversion cannot be loaded.

## [0.2.61] - 2026-04-02

### Added
- `sources` command for discovering available data sources and aliases.

### Changed
- Improve unsupported-command guidance with actionable source hints.
- Refresh README landing visuals and crate documentation.
- Reduce parser, loader, aggregation, JSON serialization, and no-cost execution overhead.

## [0.2.15] - 2026-02-12

### Changed
- Refactor `output/table.rs`: extract shared rendering logic into `print_period_table` with helpers, reducing 1097 lines to 404 (63% reduction)

## [0.2.14] - 2026-02-12

### Added
- Unit tests for `core/dedup.rs`: empty input, single entry, all-completed duplicates, multiple distinct IDs, no-id-without-stop, mixed entries
- Unit tests for `pricing/resolver.rs`: LiteLLM parsing, model name resolution (exact/prefix/partial/no-match), fallback pricing for all model families

## [0.2.13] - 2026-02-12

### Fixed
- Replace `panic!()` in main.rs with graceful `eprintln` + `process::exit(1)`

## [0.1.20] - 2026-02-03

### Added
- Multi-platform release automation (GitHub Actions)
  - macOS (Intel + Apple Silicon)
  - Linux (x86_64 + ARM64)
  - Windows (x86_64)
- Install script for quick installation
- cargo-binstall support for prebuilt binaries
- README with installation instructions

### Fixed
- Correct rust-toolchain action name in CI

## [0.1.18] - 2026-02-03

### Changed
- Upgrade to Rust 2024 edition
- Update all dependencies to latest versions
- Replace `atty` with `std::io::IsTerminal`
- Remove unused dependencies (chrono-tz, num-format)

## [0.1.17] - 2026-02-03

### Fixed
- Improve deduplication by preferring entries with `stop_reason`
- Streaming responses now correctly use completed message token counts

## [0.1.16] - 2026-02-02

### Added
- Timezone support (`--timezone`)
- Locale support (`--locale`)

### Fixed
- Normalize model names by removing date suffix dynamically

## [0.1.15] - 2026-02-01

### Added
- Cost control options (`--cost`, `--no-cost`)
- Config file support (`~/.config/ccstats/config.toml`)
- jq filter support (`--jq`)

## [0.1.14] - 2026-01-31

### Added
- `blocks` command for 5-hour billing window reports
- `project` command for per-project usage reports
- `session` command for per-session usage reports

## [0.1.13] - 2026-01-30

### Added
- `statusline` command for tmux/statusbar integration
- Compact mode (`-c`/`--compact`)
- Debug mode (`--debug`)
- Color output control (`--color`/`--no-color`)
- Sort order option (`--order asc/desc`)

## [0.1.12] - 2026-01-29

### Added
- Weekly and monthly report commands
- JSON output with breakdown support
- Per-model breakdown (`-b`/`--breakdown`)

## [0.1.0] - 2026-01-28

### Added
- Initial release
- Daily token usage statistics
- Cost calculation from LiteLLM pricing
- Date filtering (`--since`, `--until`)
