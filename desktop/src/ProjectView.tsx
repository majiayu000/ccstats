import { useState } from "react";
import { hasExactCost, type ProjectDrilldownSummary } from "./bridge";
import { formatCost, formatTokens } from "./format";
import { SessionTitle, sessionTitleKey } from "./SessionTitle";
import { AnalysisQualityNotice, EmptyState, projectLabel } from "./shared";

export function ProjectView({ data }: { data: ProjectDrilldownSummary }) {
  const [selectedPath, setSelectedPath] = useState<string | null>(null);
  const selected = data.projects.find((project) => project.project_path === selectedPath) ?? null;

  if (data.projects.length === 0 && data.quality.parse_error_entries > 0) return <AnalysisQualityNotice quality={data.quality} />;
  if (data.projects.length === 0) return <EmptyState source={data.display_name} range={data.range.replaceAll("_", " ")} parseErrors={0} />;
  return (
    <><AnalysisQualityNotice quality={data.quality} />
    {data.session_titles_error && <aside role="alert" className="quality-notice quality-notice-error">
      <strong>Source titles could not be loaded.</strong>
      <span>{data.session_titles_error} Usage totals are still available. Refresh to retry.</span>
    </aside>}
    <section className="project-workbench" aria-labelledby="projects-title">
      <div className="work-pane project-master">
        <header className="pane-heading">
          <div><h2 id="projects-title">Projects &amp; sessions</h2><p>Select a project to inspect its sessions.</p></div>
          <span>{data.projects.length} projects</span>
        </header>
        <div className="table-scroll">
          <table>
            <thead><tr><th>Project</th><th>Sessions</th><th>Tokens</th><th>Cost</th></tr></thead>
            <tbody>
              {data.projects.map((project) => (
                <tr className={selectedPath === project.project_path ? "selected-row" : ""} key={project.project_path}>
                  <td className="project-cell">
                    <button type="button" aria-pressed={selectedPath === project.project_path} onClick={() => setSelectedPath(project.project_path)}>{projectLabel(project.project_name, project.project_path)}</button>
                    <small>{project.project_path}</small>
                  </td>
                  <td>{formatTokens(project.session_count)}</td>
                  <td>{formatTokens(project.metrics.tokens.total_tokens)}</td>
                  <td className={hasExactCost(project.metrics) ? "known-cost" : "unknown-cost"}>{project.metrics.api_equivalent_cost_coverage?.cost_is_lower_bound ? "≥ " : project.metrics.cost !== null && !hasExactCost(project.metrics) ? "≈ " : ""}{formatCost(project.metrics.cost, data.currency)}<small>{project.metrics.pricing_source}</small></td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      <aside className="work-pane session-inspector">
        {selected ? (
          <>
            <header className="pane-heading">
              <div><h2>{projectLabel(selected.project_name, selected.project_path)}</h2><p className="mono-detail">{selected.project_path}</p></div>
              <span>{selected.session_count} sessions</span>
            </header>
            <div className="session-list">
              {selected.sessions.map((session) => (
                <article key={sessionTitleKey(data.source_name, session)}>
                  <SessionTitle source={data.source_name} projectName={selected.project_name} session={session} sourceTitle={data.session_titles[session.session_id]} />
                  <dl><div><dt>Tokens</dt><dd>{formatTokens(session.metrics.tokens.total_tokens)}</dd></div><div><dt>Cost</dt><dd className={hasExactCost(session.metrics) ? "known-cost" : "unknown-cost"}>{session.metrics.api_equivalent_cost_coverage?.cost_is_lower_bound ? "≥ " : session.metrics.cost !== null && !hasExactCost(session.metrics) ? "≈ " : ""}{formatCost(session.metrics.cost, data.currency)}<small>{session.metrics.pricing_source}</small></dd></div></dl>
                </article>
              ))}
            </div>
          </>
        ) : (
          <div className="inspector-empty"><span aria-hidden="true">↳</span><h2>Select a project</h2><p>Its session titles, IDs, last activity, tokens, and cost will appear here.</p></div>
        )}
      </aside>
    </section></>
  );
}
