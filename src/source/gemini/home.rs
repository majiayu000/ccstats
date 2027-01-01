//! Resolve the Gemini CLI home, including the historical ccstats override.

use crate::utils::paths as dirs;
use std::{env, fs, path::PathBuf};

const GEMINI_HOME_ENV: &str = "GEMINI_CLI_HOME";
const DEFAULT_GEMINI_HOME: &str = ".gemini";

pub(super) fn gemini_home() -> Option<PathBuf> {
    match env::var(GEMINI_HOME_ENV) {
        Ok(value) if !value.trim().is_empty() => {
            let profile = PathBuf::from(value);
            let preferred = profile.join(DEFAULT_GEMINI_HOME);
            // Gemini CLI treats the override as HOME. Older ccstats versions
            // treated it as the config directory itself. Never scan both.
            match fs::symlink_metadata(preferred.join("tmp")) {
                Err(err)
                    if err.kind() == std::io::ErrorKind::NotFound
                        && (!preferred.is_symlink() || preferred.is_dir()) =>
                {
                    Some(profile)
                }
                _ => Some(preferred),
            }
        }
        Ok(_) | Err(_) => dirs::home_dir().map(|home| home.join(DEFAULT_GEMINI_HOME)),
    }
}
