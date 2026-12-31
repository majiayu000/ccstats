import { type SourceDiagnosticDescriptor } from "./bridge";
import { formatTokens } from "./format";

export function DiagnosticsView({ rows }: { rows: SourceDiagnosticDescriptor[] }) {
  const detected = rows.filter((row) => row.status === "detected").length;
  const configured = rows.filter((row) => row.status === "configured").length;
  const missing = rows.filter((row) => row.status === "missing").length;
  const errors = rows.filter((row) => row.status === "error").length;

  return (
    <section className="work-pane table-pane diagnostics-pane" aria-labelledby="diagnostics-title">
      <header className="pane-heading">
        <div><h2 id="diagnostics-title">Source diagnostics</h2><p>Read-only discovery; remote providers are not contacted.</p></div>
        <span>{rows.length} registered</span>
      </header>
      <div className="diagnostic-summary" aria-label="Diagnostic totals">
        <strong>{`${detected} detected`}</strong>
        <strong>{`${configured} configured`}</strong>
        <strong>{`${missing} missing`}</strong>
        <strong>{`${errors} ${errors === 1 ? "error" : "errors"}`}</strong>
      </div>
      <div className="table-scroll">
        <table>
          <thead><tr><th>Source</th><th>Status</th><th>Files</th><th>Detail and next step</th></tr></thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.name}>
                <td className="identity-cell">{row.display_name}</td>
                <td><span className={`diagnostic-status status-${row.status}`}>{row.status}</span></td>
                <td>{row.status === "error" ? "Unknown" : formatTokens(row.files)}</td>
                <td className="diagnostic-detail"><span>{row.detail}</span>{row.status === "missing" ? <small>{row.setup}</small> : null}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}
