use super::{MessageSchema, ParseProfile, table_exists};
use rusqlite::Connection;

pub(super) fn select(
    connection: &Connection,
    schema: MessageSchema,
    profile: ParseProfile,
) -> rusqlite::Result<String> {
    Ok(match schema {
        MessageSchema::V1 => "SELECT m.id, m.session_id, m.data, NULLIF(s.directory, '')
             FROM message m LEFT JOIN session s ON s.id = m.session_id
             WHERE json_valid(m.data) AND json_extract(m.data, '$.role') = 'assistant'"
            .to_owned(),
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
