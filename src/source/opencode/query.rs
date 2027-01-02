use super::{MessageSchema, ParseProfile, table_exists};
use rusqlite::Connection;

const V1: &str = "SELECT m.id, m.session_id, m.data, NULLIF(s.directory, '')
             FROM message m LEFT JOIN session s ON s.id = m.session_id
             WHERE json_valid(m.data) AND json_extract(m.data, '$.role') = 'assistant'";

// A shared session ID alone is not evidence of a migrated session. Require
// one copied message identity in the same session with the same creation
// time. Its type can change during migration (e.g. assistant -> compaction).
// Materialize the sets once per scan, rather than searching all messages
// separately for every legacy row. An ambiguous or missing current directory
// cannot override the legacy/payload fallback.
const MIGRATED_V1: &str = "WITH migrated AS (
    SELECT DISTINCT legacy.session_id
    FROM message legacy JOIN session_message modern
      ON modern.id = legacy.id AND modern.session_id = legacy.session_id
      AND modern.time_created = legacy.time_created
), canonical AS (
    SELECT current.id, MIN(current.directory) AS directory
    FROM session_v2 current JOIN migrated ON migrated.session_id = current.id
    GROUP BY current.id
    HAVING COUNT(*) = 1 AND typeof(MIN(current.directory)) = 'text'
      AND MIN(current.directory) <> ''
)
SELECT m.id, m.session_id, m.data, COALESCE(canonical.directory, NULLIF(s.directory, ''))
FROM message m LEFT JOIN session s ON s.id = m.session_id
LEFT JOIN canonical ON canonical.id = m.session_id
WHERE json_valid(m.data) AND json_extract(m.data, '$.role') = 'assistant'";

pub(super) fn select(
    connection: &Connection,
    schema: MessageSchema,
    profile: ParseProfile,
) -> rusqlite::Result<String> {
    Ok(match schema {
        MessageSchema::V1 => {
            let migrated = profile.source == "opencode"
                && table_exists(connection, "session_v2")?
                && table_exists(connection, "session_message")?
                // Old or unsupported layouts can lack the identity columns.
                // Never lose otherwise readable V1 rows for optional attribution.
                && connection.prepare(MIGRATED_V1).is_ok();
            if migrated { MIGRATED_V1 } else { V1 }.to_owned()
        }
        MessageSchema::V2 => {
            // Current OpenCode messages reference session_v2, never a legacy row
            // with the same ID. Older layouts and forks keep their existing join.
            let session_table =
                if profile.source == "opencode" && table_exists(connection, "session_v2")? {
                    "session_v2"
                } else {
                    "session"
                };
            format!(
                "SELECT sm.id, sm.session_id, sm.data, NULLIF(s.directory, '')
             FROM session_message sm LEFT JOIN {session_table} s ON s.id = sm.session_id
             WHERE sm.type = 'assistant'"
            )
        }
    })
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
