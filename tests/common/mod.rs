use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const SOURCE_ENV_VARS: &[&str] = &[
    "CCSTATS_SYNC_DIR",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "CURSOR_HOME",
    "CURSOR_USAGE_FILE",
    "CURSOR_API_KEY",
    "CURSOR_SESSION_TOKEN",
    "COPILOT_OTEL_FILE_EXPORTER_PATH",
    "DSH_HOME",
    "GROK_HOME",
    "GOOSE_PATH_ROOT",
    "GEMINI_CLI_HOME",
    "GJC_CODING_AGENT_DIR",
    "GJC_CONFIG_DIR",
    "KIMI_CODE_HOME",
    "KILO_DB",
    "MIMOCODE_DB",
    "MIMOCODE_HOME",
    "OPENCODE_DB",
    "OPENCLAW_CONFIG_PATH",
    "OPENCLAW_HOME",
    "OPENCLAW_STATE_DIR",
    "PI_CODING_AGENT_DIR",
    "PI_CODING_AGENT_SESSION_DIR",
    "PI_CONFIG_DIR",
    "PI_PROFILE",
    "PRIME_AGENT_CODING_AGENT_DIR",
    "PRIME_AGENT_CODING_AGENT_SESSION_DIR",
    "PRIME_AGENT_SESSION_DIR",
    "REASONIX_HOME",
    "REASONIX_STATE_HOME",
    "OMP_PROFILE",
    "SENPI_CODING_AGENT_DIR",
    "SENPI_CODING_AGENT_SESSION_DIR",
    "STUDIO_HOME",
    "HERMES_HOME",
    "UNSLOTH_STUDIO_HOME",
    "XUM_ROOT",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
];

pub(crate) fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("ccstats-{prefix}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[allow(dead_code)]
pub(crate) fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write test file");
}

fn resolve_ccstats_binary() -> PathBuf {
    if let Some(bin) = std::env::var_os("CARGO_BIN_EXE_ccstats") {
        return PathBuf::from(bin);
    }

    let bin_name = if cfg!(windows) {
        "ccstats.exe"
    } else {
        "ccstats"
    };
    let mut candidates = Vec::new();

    if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR") {
        candidates.push(PathBuf::from(target_dir).join("debug").join(bin_name));
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(
        manifest_dir
            .join("target")
            .join("llvm-cov-target")
            .join("debug")
            .join(bin_name),
    );
    candidates.push(manifest_dir.join("target").join("debug").join(bin_name));

    if let Some(bin) = candidates.iter().find(|path| path.is_file()) {
        return bin.clone();
    }

    panic!(
        "unable to locate ccstats binary; checked: {}",
        candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
}

pub(crate) fn run_ccstats(args: &[&str], envs: &[(&str, &Path)]) -> (bool, Vec<u8>, Vec<u8>) {
    run_ccstats_with_isolation(args, envs, true)
}

#[allow(dead_code)]
pub(crate) fn run_ccstats_with_isolation(
    args: &[&str],
    envs: &[(&str, &Path)],
    isolate_unset_xdg: bool,
) -> (bool, Vec<u8>, Vec<u8>) {
    let mut cmd = Command::new(resolve_ccstats_binary());
    cmd.args(args);
    for key in SOURCE_ENV_VARS {
        cmd.env_remove(key);
    }
    let isolation_root = isolate_unset_xdg.then(|| unique_temp_dir("test-xdg"));
    if let Some(root) = isolation_root.as_ref() {
        let has = |name: &str| envs.iter().any(|(key, _)| *key == name);
        if !has("XDG_CONFIG_HOME") {
            cmd.env("XDG_CONFIG_HOME", root.join("config"));
        }
        if !has("XDG_DATA_HOME") {
            cmd.env("XDG_DATA_HOME", root.join("data"));
        }
        if !has("XDG_CACHE_HOME") {
            cmd.env("XDG_CACHE_HOME", root.join("cache"));
        }
    }
    for (k, v) in envs {
        if *k == "CCSTATS_TEST_CWD" {
            cmd.current_dir(v);
        } else {
            cmd.env(k, v);
        }
    }
    let output = cmd.output().expect("run ccstats");
    (output.status.success(), output.stdout, output.stderr)
}

#[allow(dead_code)]
pub(crate) fn run_ccstats_with_stdin(
    args: &[&str],
    envs: &[(&str, &Path)],
    stdin: &str,
) -> (bool, Vec<u8>, Vec<u8>) {
    use std::io::Write;
    use std::process::Stdio;

    let mut cmd = Command::new(resolve_ccstats_binary());
    cmd.args(args);
    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    for key in SOURCE_ENV_VARS {
        cmd.env_remove(key);
    }
    let isolation_root = unique_temp_dir("test-xdg");
    let has = |name: &str| envs.iter().any(|(key, _)| *key == name);
    if !has("XDG_CONFIG_HOME") {
        cmd.env("XDG_CONFIG_HOME", isolation_root.join("config"));
    }
    if !has("XDG_DATA_HOME") {
        cmd.env("XDG_DATA_HOME", isolation_root.join("data"));
    }
    if !has("XDG_CACHE_HOME") {
        cmd.env("XDG_CACHE_HOME", isolation_root.join("cache"));
    }
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("spawn ccstats");
    if let Some(mut pipe) = child.stdin.take() {
        pipe.write_all(stdin.as_bytes()).expect("write stdin");
    }
    let output = child.wait_with_output().expect("wait ccstats");
    (output.status.success(), output.stdout, output.stderr)
}
