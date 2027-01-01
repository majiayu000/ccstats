# Choose a ccstats report

Use ccstats to answer a usage question from the data available on your machine.
[Install the CLI](../README.md#install) first. These examples use an illustrative
date range; replace it with the period you want to inspect.

## How much did Claude Code and Codex use in a date range?

```sh
ccstats daily --source claude --since 20260901 --until 20260915
ccstats daily --source codex --since 20260901 --until 20260915
ccstats weekly --source all --since 20260901 --until 20260915
```

`weekly` groups the filtered history; it does not mean “this week” unless you
bound the dates. `--source all` includes source subtotals. Start with one source
when investigating a missing or unexpected total, then compare the combined
report. [Source paths and overrides](sources.md) explain where each input comes
from; `ccstats doctor` checks availability without parsing conversations.

### What if my Claude gateway always emits the same message ID?

Only if you know the gateway reuses a fixed `message.id`, set its exact value
for one command. For example:

```sh
CCSTATS_CLAUDE_GATEWAY_ID=ocgo ccstats daily --source claude --offline --no-cost
```

The default still deduplicates by message ID across all transcripts. For the
selected ID, distinct nonblank `requestId` values identify separate calls.
For completed responses without a request ID but with a nonblank `sessionId`,
the opt-in assumes each call has one stable completion time and set of token
counts. It counts the same millisecond and token breakdown once, even in
another session or alongside a matching request. Rows without either ID and
unidentified stream fragments are fallback evidence, not additional calls.

This estimate can miss simultaneous identical calls or incomplete streams.
Do **not** enable it if your logs rewrite completion timestamps or token counts:
those copies could count twice. It skips the Claude usage cache and omits
speed measurements for the reused ID. Other message IDs keep the default rule.

## Is an estimated dollar total the bill or remaining quota?

No. Usage cost, source-recorded cost, and provider quota are different evidence.
Missing pricing stays `unknown` / `N/A`, rather than becoming zero.
`--strict-pricing` disables pricing fallbacks. To see the local estimate alongside
Claude Code's session cost, use `ccstats statusline --cost-source both` with
Claude Code's statusline hook JSON on stdin. Daily, weekly, and monthly reports
ignore `--cost-source`. Use `ccstats verify` to compare estimates with costs
recorded in source data.

```sh
ccstats limits
ccstats watch --once
```

These commands show available quota windows and label estimates. `watch --once`
can exit non-zero when a window is hot; do not interpret that alone as a parser
failure. For a desktop menu-bar view backed by this SDK, see
[QuotaBar](https://github.com/majiayu000/quotabar). It is a separate application.

## How do I export a report without opting into prompt text?

```sh
ccstats daily --source codex --since 20260901 --until 20260915 --json
ccstats daily --source claude --since 20260901 --until 20260915 --csv
```

Ordinary usage reports export accounting metadata. Session IDs, project paths
and model names can still be sensitive. The separate opt-in
`session --json --details` envelope includes the first user prompt; inspect its
[schema and scoping flags](architecture/session-details-json.md) before sharing.
See the [privacy and network boundary](PRIVACY.md), including the distinction
between offline local sources and Cursor's API-backed source.

### How do I reprice Codex usage without counting cached input twice?

Use `--breakdown` to keep model IDs. With `jq` installed, this writes only
the model and token counts for each model on each day. The parent day totals already
include those rows, so leave them out.

```sh
ccstats daily --source codex --offline --no-cost --timezone UTC \
  --since 20260901 --until 20260907 --breakdown --json \
  --jq '[.[].breakdown[] | {
    model, input: .input_tokens, cache_read: .cache_read_tokens,
    cache_write: .cache_creation_tokens,
    output: (.output_tokens + .reasoning_tokens), total_tokens
  }]' > codex-tokens.json
```

In this report, `input_tokens` already excludes cache reads and writes.
Codex reasoning is separate from `output_tokens`, so add it once for a
calculator that expects all output together. Check that input, both cache
counts and output sum to `total_tokens` in each row.

For an offline comparison of API list prices with Cheaper Inference rates,
run the [Reduce AI Costs](https://github.com/cheaper-inference/reduce-ai-costs)
CLI in a directory containing only the export and a
[local price catalog](https://github.com/cheaper-inference/reduce-ai-costs/blob/v1.4.0/skills/reduce-ai-costs/references/usage.md).

```sh
reduce-ai-costs --usage codex-tokens.json --catalog catalog.json --days 7
```

This projects seven complete days to 30 days. Check coverage for missing
models or rates before using the estimate. It does not measure subscription
charges or quota.

[All commands and flags](../README.md#usage) ·
[Rust SDK and local HTTP API](api.md) ·
[Report a reproducible issue](../CONTRIBUTING.md#reporting-issues)

## Why did Claude Code usage increase?

Run `ccstats diagnose` for a rolling five hours, `--window today` for the elapsed
local day, or `--window 7d`. Add `--session ID` to include one session and its
encoded child files. `--versions` limits text output to version comparisons;
`--json` always returns the whole evidence report. This command uses Claude
logs and saved statusline observations, and does not fetch pricing.
[Diagnosis contract and limitations](diagnose.md).
