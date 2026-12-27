//! Advisory only: never alter SQLite's locking or journal behavior.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

pub(super) fn warn_before_read(path: &Path) {
    // The header is merely a best-effort diagnostic. Concurrent writers may
    // change journal mode or create/remove sidecars after these checks.
    let Ok(path) = fs::canonicalize(path) else {
        return;
    };
    if !path.is_file() {
        return;
    }
    let mut header = [0; 20];
    if File::open(&path)
        .and_then(|mut file| file.read_exact(&mut header))
        .is_err()
        || &header[..16] != b"SQLite format 3\0"
        || header[18..20] != [2, 2]
    {
        return;
    }

    let missing_sidecar = ["-wal", "-shm"].iter().any(|suffix| {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        matches!(Path::new(&sidecar).try_exists(), Ok(false))
    });
    if missing_sidecar {
        // A closed diagnostics pipe must not interrupt the report.
        let _ = writeln!(
            io::stderr(),
            "Warning: OpenCode SQLite read-only mode may create WAL/SHM files beside the database. To avoid touching the original source, point OPENCODE_DB at a private, stable, checkpointed snapshot in DELETE journal mode."
        );
    }
}
