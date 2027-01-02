# ccstats

[中文](README.zh-CN.md)

[![CI](https://github.com/majiayu000/ccstats/actions/workflows/ci.yml/badge.svg)](https://github.com/majiayu000/ccstats/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/ccstats.svg)](https://crates.io/crates/ccstats)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://github.com/majiayu000/ccstats/blob/main/LICENSE)

![ccstats token and cost analytics card](docs/branding/readme-card.png)

Local-first token and cost analytics for 29 AI coding-agent data sources. One binary turns
usage metadata you already have into terminal reports and JSON/CSV. Unknown
cost is never printed as `$0`. Estimates are labeled. No ccstats account.

## 30-second start

```bash
brew install majiayu000/tap/ccstats
ccstats
```

With no arguments, `ccstats` uses sources detected on this machine. If none
are ready, it shows `doctor` instead of an empty report.

[Choose a report by task](docs/USAGE.md) — date ranges, quota versus cost, and export privacy.

## Why is my Claude Code quota going so fast?

```bash
ccstats diagnose
ccstats diagnose --window 7d --json
```

See where the **locally recorded tokens** went: cache writes and reads, model/endpoint
cohorts, largest sessions, subagent files, and explicit compaction times. Compare
completed turns between Claude Code versions only within the same exact model
and endpoint. Missing cache fields and samples below 100 turns stay explicit.
Official percentages appear separately when `statusline` has saved them; token
volume does **not** explain Anthropic's subscription billing formula.

This command is available in **[v0.10.0](https://github.com/majiayu000/ccstats/releases/tag/v0.10.0)**. [Window definitions, limitations,
JSON and demonstration](docs/diagnose.md).

**额度为什么用得这么快？** `ccstats diagnose` 把本地记录中的 token 构成、
子 agent、压缩时间和版本变化放在一起。版本比较限定同一完整模型 ID、同一端点；
缺字段不当成零，样本不足不下判断。它看不到 Anthropic 的订阅计费规则。

## Machine session details

`ccstats session --json --details --source claude` (or `codex`) exports a versioned envelope with per-model USD usage, request counts, exact native working directory, subagent tag, and first user prompt. This is an opt-in export of local prompt text. Use repeatable `--details-workdir PATH` and `--details-exclude-subagents` to scope parsing before errors are counted. `unattributed_files` reports Codex files whose cwd cannot be recovered. Add `--strict-pricing` to disable pricing fallbacks. [Schema and accounting contract](docs/architecture/session-details-json.md).

## Core sources

| Source | Usage input | Start here |
|--------|-------------|------------|
| Claude Code | `~/.claude/projects/` | `ccstats today --source claude` |
| OpenAI Codex | `~/.codex/sessions/` | `ccstats today --source codex` |
| Cursor | Usage API or `CURSOR_USAGE_FILE` | `ccstats today --source cursor` |
| Gemini CLI | `~/.gemini/tmp/` | `ccstats today --source gemini` |
| Grok | `~/.grok/` sessions + unified log | `ccstats today --source grok` |
| Kimi Code | `~/.kimi-code/sessions/` | `ccstats today --source kimi` |
| OpenCode | `opencode/opencode*.db` | `ccstats today --source opencode` |

All 29 sources, including Unsloth Studio and DeepSeek Harness. Env overrides
and per-source notes: [docs/sources.md](docs/sources.md). `ccstats sources`
lists aliases. Grok and Kimi cost semantics:
[docs/sources/grok.md](docs/sources/grok.md),
[docs/sources/kimi.md](docs/sources/kimi.md).

## Why ccstats

- **Accurate** — source-aware dedup, cache/reasoning buckets, and provenance
  (`Real` / `EstimatedProxy` / unknown). Unknown is `N/A` or `unknown`, not `0`.
- **Fast** — Rust CLI; usage-facts cache so `weekly` / `monthly` do not
  reparse unchanged files. `--no-cache` forces a rebuild; `--debug` shows
  cache hit/miss.
- **Live remaining** — `statusline` reads Claude Code hook JSON on stdin
  (Pro/Max `rate_limits` from 2.1.80+). `limits` and `watch` show official
  windows when present and mark estimates otherwise.
- **Burn rate** — each official window gets an `est.` pace (%/hour) and
  run-out time. Claude uses saved statusline snapshots, Codex uses the newest
  snapshot of each recent session, and Cursor uses the billing-cycle average.
  If there is too little history, the run-out time stays `unknown` with a
  reason. ccstats does not make one up.
- **Local-first** — no telemetry. Network is pricing refresh, FX, and
  Cursor API. See [docs/PRIVACY.md](docs/PRIVACY.md).

## Install

```bash
brew install majiayu000/tap/ccstats
cargo binstall ccstats
cargo install ccstats
curl -fsSL https://raw.githubusercontent.com/majiayu000/ccstats/main/install.sh | sh
```

The supported real-time surface is the CLI (`ccstats watch`). For a
menu-bar GUI, use [QuotaBar](https://github.com/majiayu000/quotabar), a
separate app built on the ccstats SDK. The ccstats desktop under
`desktop/` remains maintained until its diagnostics, investigation and device
workflows have a [verified handover](docs/desktop-handover.md). Packaging notes:
[docs/RELEASING.md](docs/RELEASING.md).

## Usage

```bash
ccstats today
ccstats daily --since 20260901 --until 20260915
ccstats weekly --source all
ccstats weekly --source all --start-of-week sunday
ccstats monthly --source all --no-cache
ccstats statusline                 # tmux / Claude Code status line
ccstats limits                     # Codex + Claude (+ Cursor when available)
ccstats watch --once               # one frame; non-zero if a window is hot
ccstats verify                     # ccstats estimate vs source-recorded cost
ccstats serve                      # 127.0.0.1 JSON for the same types as --json
ccstats mcp                        # MCP server on stdio for coding agents
ccstats doctor
ccstats login cursor               # never pass secrets on argv
```

Claude Code status line (hook JSON on stdin, Claude Code 2.1.80+):

```json
{ "statusLine": { "type": "command", "command": "ccstats statusline --source claude" } }
```

`--cost-source auto|ccstats|cc|both` chooses local vs Claude Code session
cost. Official percentages have no suffix; estimates use `est.`.

Agents can query their own limits and usage over MCP (stdio, read-only):

```bash
claude mcp add ccstats -- ccstats mcp
codex mcp add ccstats -- ccstats mcp
```

Tools: `get_limits`, `get_usage_summary`, `diagnose`, `doctor`. Setup, tool schemas, and a
Claude Code hook that warns when a window is hot: [docs/mcp.md](docs/mcp.md).

`weekly` / `monthly` group already-filtered history. They do not default to
"this week". Bound dates with `--since` / `--until`.
Weekly reports start on Monday by default. Use `--start-of-week sunday` (or any
weekday, Monday through Sunday) to choose another civil week boundary in the
selected timezone. This changes grouping and the week-start date labels, not
the selected date range or quota reset windows.

Config file (first existing path wins): `~/.config/ccstats/config.toml`, the
platform config dir, or `~/.ccstats.toml`. CLI flags override the file.
Keys and source-root env vars: [docs/sources.md](docs/sources.md).

Common flags: `--json`, `--csv`, `--offline` / `-O`, `--strict-pricing`,
`--debug`, `--no-cache`, `--timezone`, `--currency`, `--source all`.
When using built-in fallback estimates, standard short `gpt-5.6-luna`
single requests from July 9 (public launch) through July 29, 2026 (UTC) use the earlier published
input, cache-read and output rates. The July 30 [price change](https://developers.openai.com/api/docs/changelog)
does not specify an exact transition instant, so that day, missing dates,
long-context and cache-write requests retain the ordinary estimate. This is a
limited historical estimate, not an invoice or a complete historical price
catalogue. Source-recorded costs and live/cached price tables still take
precedence; `--strict-pricing` still disables built-in fallback. Existing local
usage-facts caches retain event timestamps and do not need to be cleared.
Older cross-device snapshots contain aggregated token totals only; they keep
ordinary estimates until refreshed from the original device after upgrading.

`--source all` includes per-source subtotals; `--no-source-breakdown`
keeps a single combined table/array.

## Multiple devices

Choose a sync folder whose readers may see your usage and costs. Each snapshot
includes a persistent device ID, device label, export time and UTC offset, plus
daily token and record counts and any source-recorded USD costs by source and
model. ccstats writes the file; your sync service decides where it travels.

`sync push` loads all registered sources without a date filter. If Cursor
credentials are configured, it can fetch usage from Cursor unless you supply a
local `CURSOR_USAGE_FILE`. See [what leaves the device](docs/PRIVACY.md#device-sync).

```bash
# on each device (or set sync_dir / device_label in config.toml)
ccstats sync push --sync-dir ~/Dropbox/ccstats-sync
ccstats sync status --sync-dir ~/Dropbox/ccstats-sync
ccstats daily --devices all --sync-dir ~/Dropbox/ccstats-sync
```

`push` is explicit: reports never write to the sync folder, so rerun it (or
schedule it) to refresh a device's file. `--devices` accepts `this` (default),
`all`, or a device label and applies to `daily`, `weekly`, `monthly`, and
`today`.

## Rust SDK

Claude Code and Codex native parsing is shared through `agent-sessions`.
The SDK retains ccstats pricing, model normalization and deduplication policies.
`ccstats::VERSION` exposes the resolved SDK version for dependent application caches.
Codex interactive scope includes CLI and IDE sessions; response-only logs are
supported without adding their usage to a coexisting legacy ledger.

[docs.rs/ccstats](https://docs.rs/ccstats/latest/ccstats/). Same parsers and
pricing as the CLI. Local HTTP (`ccstats serve`) and CLI `--json` share the
types documented in [docs/api.md](docs/api.md).

```rust
use ccstats::{SummaryOptions, UsageRange, UsageSource, summarize_cost_with_cli_config};

let summary = summarize_cost_with_cli_config(SummaryOptions {
    source: UsageSource::Codex,
    range: UsageRange::Today,
    ..SummaryOptions::default()
})?;
```

## Architecture

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — sources, pipeline, cache
- [docs/algorithm/authoritative-token-accounting.md](docs/algorithm/authoritative-token-accounting.md)
- [docs/ROADMAP.md](docs/ROADMAP.md) — product sequence
- [CONTRIBUTING.md](CONTRIBUTING.md) — new sources need a fixture + upstream link

## License

MIT. See [LICENSE](LICENSE).
