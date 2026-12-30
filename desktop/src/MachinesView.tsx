import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ChangeEvent } from "react";
import type { DesktopBridge, MachineRollup, SourceDescriptor, SourceDiagnosticDescriptor } from "./bridge";
import { readySourcesForAggregation } from "./bridge";
import { errorMessage, formatCost, formatTokens } from "./format";

const MAX_BUNDLE_BYTES = 10 * 1024 * 1024;

export function MachinesView({ bridge, sources, onDiagnostics }: {
  bridge: DesktopBridge;
  sources: SourceDescriptor[];
  onDiagnostics: (rows: SourceDiagnosticDescriptor[] | null) => void;
}) {
  // A capture may finish after navigation. Its discovery must not replace newer sidebar data.
  const mounted = useRef(false);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  const [rollup, setRollup] = useState<MachineRollup | null>(null);
  const [machineName, setMachineName] = useState("This machine");
  const nameBytes = new TextEncoder().encode(machineName.trim()).length;
  const nameTooLong = nameBytes > 128;
  const [loading, setLoading] = useState(true);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const next = await bridge.machineRollup();
      setRollup(next);
      setMachineName(next.local_machine_name ?? "This machine");
    } catch (nextError) {
      setError(errorMessage(nextError));
    } finally {
      setLoading(false);
    }
  }, [bridge]);

  useEffect(() => { void load(); }, [load]);

  async function capture() {
    if (nameBytes === 0 || nameTooLong) return;
    setWorking(true);
    setError(null);
    try {
      const findings = await bridge.sourceDiagnostics().catch((discoveryError: unknown) => {
        if (mounted.current) onDiagnostics(null);
        throw discoveryError;
      });
      if (mounted.current) onDiagnostics(findings);
      const names = readySourcesForAggregation(sources, findings);
      if (names.length === 0) throw new Error("No registered sources are available to capture.");
      const snapshots = await bridge.usageOverviews(names);
      // A successful scan can still have no usable data for an entire source.
      // Do not replace the local snapshot with unconfirmed zeros in that case.
      const unconfirmed = snapshots.find((source) =>
        source.summaries.some((row) => row.parse_error_entries > 0)
        && source.summaries.every((row) => row.valid_entries === 0 && row.tokens.total_tokens === 0),
      );
      if (unconfirmed) {
        throw new Error(`Snapshot not saved. ${unconfirmed.display_name} reported scan errors with no usable records in any captured period. Check the source and try again.`);
      }
      setRollup(await bridge.saveMachineSnapshot(machineName, snapshots));
    } catch (nextError) {
      setError(errorMessage(nextError));
    } finally {
      setWorking(false);
    }
  }

  async function exportBundle() {
    setWorking(true);
    setError(null);
    try {
      const content = await bridge.exportMachineBundle();
      const url = URL.createObjectURL(new Blob([content], { type: "application/json" }));
      const link = document.createElement("a");
      link.href = url;
      link.download = "ccstats-machine-snapshots.json";
      link.click();
      URL.revokeObjectURL(url);
    } catch (nextError) {
      setError(errorMessage(nextError));
    } finally {
      setWorking(false);
    }
  }

  async function importBundle(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    setWorking(true);
    setError(null);
    try {
      if (file.size > MAX_BUNDLE_BYTES) throw new Error("Machine snapshot bundle must be 10 MB or smaller.");
      setRollup(await bridge.importMachineBundle(await file.text()));
    } catch (nextError) {
      setError(errorMessage(nextError));
    } finally {
      setWorking(false);
    }
  }

  if (loading) return <section className="loading-state" aria-live="polite"><div><i /><i /><i /></div><strong>Opening machine snapshots…</strong><span>Local SQLite store</span></section>;
  if (!rollup && error) return <section className="state-pane error-state" role="alert"><span aria-hidden="true">!</span><div><h2>Could not open machine snapshots.</h2><p>{error}</p><button type="button" onClick={() => void load()}>Try again</button></div></section>;
  if (!rollup) return null;

  const currency = rollup.currency ?? "USD";
  const periods = [
    { id: "today", label: "Today", current: rollup.today_current_machines, tokens: rollup.totals.today_tokens, cost: rollup.totals.today_cost },
    { id: "week", label: "This week", current: rollup.week_current_machines, tokens: rollup.totals.week_tokens, cost: rollup.totals.week_cost },
    { id: "month", label: "This month", current: rollup.month_current_machines, tokens: rollup.totals.month_tokens, cost: rollup.totals.month_cost },
  ];
  const hasStaleRange = periods.some(({ current }) => current < rollup.machines.length);
  return (
    <section className="machines-workbench" aria-labelledby="machines-title">
      <header className="work-pane pane-heading machines-heading"><div><h2 id="machines-title">Machine rollup</h2><p>Persist aggregate snapshots locally, then exchange one JSON file between devices.</p></div><span>T {rollup.today_current_machines}/{rollup.machines.length} · W {rollup.week_current_machines}/{rollup.machines.length} · M {rollup.month_current_machines}/{rollup.machines.length}</span></header>
      {error ? <p className="inline-warning" role="alert">{error}</p> : null}
      {hasStaleRange ? <p className="inline-warning" role="status">Stale ranges remain visible below but are excluded from their current totals. Capture and exchange a fresh snapshot to include them.</p> : null}
      <div className="machine-totals">
        {periods.map(({ id, label, current, tokens, cost }) => (
          <article className="work-pane" key={id}>
            <span>{label}</span>
            <strong data-testid={`machines-${id}`}>{current > 0 ? formatTokens(tokens) : "—"}</strong>
            <small>{current > 0 ? formatCost(cost, currency) : "No current snapshot"}</small>
          </article>
        ))}
      </div>
      <section className="work-pane machine-actions" aria-label="Machine snapshot controls"><label>Local machine name<input value={machineName} maxLength={128} aria-invalid={nameTooLong} aria-describedby={nameTooLong ? "machine-name-length" : undefined} onChange={(event) => setMachineName(event.target.value)} /></label><button type="button" disabled={working || nameBytes === 0 || nameTooLong} onClick={() => void capture()}>Capture this machine</button><button type="button" disabled={working} onClick={() => void exportBundle()}>Export snapshots</button><label className="file-action">Import snapshots<input type="file" accept="application/json,.json" disabled={working} aria-label="Import machine snapshots" onChange={(event) => void importBundle(event)} /></label></section>
      {nameTooLong && <p id="machine-name-length" className="inline-warning" role="status">Machine name uses {nameBytes} UTF-8 bytes. Use 128 or fewer.</p>}
      <p className="limit-note">Machine costs are combined in canonical USD. Only complete costs backed by recorded, live, or current cached pricing contribute; lower bounds and review-only prices remain unknown.</p>
      {rollup.machines.length === 0 ? <section className="state-pane empty-state"><span aria-hidden="true">○</span><div><h2>No machine snapshots yet.</h2><p>Capture this machine first, then import snapshot files from your other devices.</p></div></section> : <section className="work-pane table-pane machine-table"><div className="table-scroll"><table><thead><tr><th>Machine</th><th>Current ranges</th><th>Captured</th><th>Sources</th><th>Month tokens</th><th>Month cost</th></tr></thead><tbody>{rollup.machines.map((machine) => <tr key={machine.machine_id}><td className="identity-cell">{machine.machine_name}{machine.is_local ? <small>Local</small> : null}</td><td><span className={`diagnostic-status status-${machine.today_current && machine.week_current && machine.month_current ? "detected" : "missing"}`}>T {machine.today_current ? "✓" : "—"} · W {machine.week_current ? "✓" : "—"} · M {machine.month_current ? "✓" : "—"}</span></td><td>{new Date(machine.captured_at_ms).toLocaleString()}</td><td>{machine.source_count}</td><td>{formatTokens(machine.totals.month_tokens)}</td><td className={machine.totals.month_cost === null ? "unknown-cost" : "known-cost"}>{formatCost(machine.totals.month_cost, machine.currency ?? currency)}</td></tr>)}</tbody></table></div></section>}
    </section>
  );
}
