//! Bounded reader and native storage discovery for Codex .jsonl.zst rollouts.
use agent_sessions::{
    Agent, DiscoverError, DiscoverOperation, Discovery, FileKind, Roots, SessionFile,
};
use std::{
    fs::{self, File},
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
};

pub(crate) const MAX_BYTES: u64 = 200 * 1024 * 1024;
pub(crate) const MAX_LINE: usize = 8 * 1024 * 1024;

pub(crate) fn compressed(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(".jsonl.zst"))
}

// A metadata check alone is insufficient for growing rollouts: non-output
// frames can consume compressed bytes without spending the decoded budget.
// At the boundary, probe one byte to distinguish true EOF from excess input.
pub(crate) struct CompressedLimit<R> {
    inner: R,
    remaining: u64,
    exceeded: bool,
}

impl<R> CompressedLimit<R> {
    fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            remaining: limit,
            exceeded: false,
        }
    }
}

fn input_limit_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "compressed Codex rollout exceeds input safety limit",
    )
}

impl<R: Read> Read for CompressedLimit<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.exceeded {
            return Err(input_limit_error());
        }
        if self.remaining == 0 {
            if self.inner.read(&mut [0])? == 0 {
                return Ok(0);
            }
            self.exceeded = true;
            return Err(input_limit_error());
        }
        let len = buf.len().min(self.remaining as usize);
        let n = self.inner.read(&mut buf[..len])?;
        self.remaining -= n as u64;
        Ok(n)
    }
}

pub(crate) enum Input {
    Plain(File),
    Compressed {
        decoder: zstd::stream::read::Decoder<'static, BufReader<CompressedLimit<File>>>,
        remaining: u64,
    },
}
impl Read for Input {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(file) => file.read(buf),
            Self::Compressed { decoder, remaining } => {
                if buf.is_empty() {
                    return Ok(0);
                }
                if *remaining == 0 {
                    return if decoder.read(&mut [0])? == 0 {
                        Ok(0)
                    } else {
                        Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "decompressed Codex rollout exceeds safety limit",
                        ))
                    };
                }
                let len = buf.len().min(*remaining as usize);
                let n = decoder.read(&mut buf[..len])?;
                *remaining -= n as u64;
                Ok(n)
            }
        }
    }
}
pub(crate) fn open(agent: Agent, path: &Path) -> io::Result<Input> {
    let file = File::open(path)?;
    if agent != Agent::Codex || !compressed(path) {
        return Ok(Input::Plain(file));
    }
    open_compressed(file, MAX_BYTES)
}

fn open_compressed(file: File, compressed_limit: u64) -> io::Result<Input> {
    if file.metadata()?.len() > compressed_limit {
        return Err(input_limit_error());
    }
    let mut decoder =
        zstd::stream::read::Decoder::new(CompressedLimit::new(file, compressed_limit))?;
    decoder.window_log_max(27)?;
    Ok(Input::Compressed {
        decoder,
        remaining: MAX_BYTES,
    })
}

fn error(
    discovery: &mut Discovery,
    path: PathBuf,
    source: io::Error,
    operation: DiscoverOperation,
) {
    if !discovery
        .errors
        .iter()
        .any(|e| e.agent == Agent::Codex && e.path == path && e.operation == operation)
    {
        discovery.errors.push(DiscoverError {
            agent: Agent::Codex,
            path,
            source,
            operation,
        });
    }
}

// Supplement pinned native discovery without replacing plain-file policy.
pub(crate) fn supplement(roots: &Roots, discovery: &mut Discovery) {
    let Some(root) = roots.codex.as_ref() else {
        return;
    };
    for name in ["sessions", "archived_sessions"] {
        let base = root.join(name);
        let mut pending = vec![base.clone()];
        while let Some(dir) = pending.pop() {
            match fs::symlink_metadata(&dir) {
                Ok(m) if m.is_symlink() => continue,
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound && dir == base => continue,
                Err(e) => {
                    error(discovery, dir, e, DiscoverOperation::DirectoryMetadata);
                    continue;
                }
            }
            let entries = match fs::read_dir(&dir) {
                Ok(e) => e,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => {
                    error(discovery, dir, e, DiscoverOperation::ReadDirectory);
                    continue;
                }
            };
            for entry in entries {
                let entry = match entry {
                    Ok(e) => e,
                    Err(e) => {
                        error(discovery, dir.clone(), e, DiscoverOperation::ReadEntry);
                        continue;
                    }
                };
                let path = entry.path();
                let ty = match entry.file_type() {
                    Ok(t) => t,
                    Err(e) => {
                        error(discovery, path, e, DiscoverOperation::FileType);
                        continue;
                    }
                };
                if ty.is_dir() {
                    pending.push(path);
                    continue;
                }
                if !ty.is_file() || !compressed(&path) {
                    continue;
                }
                // Official native precedence: the same-directory plain sibling
                // wins even when the compressed copy has a newer mtime.
                let plain = path.with_extension("");
                match fs::symlink_metadata(&plain) {
                    Ok(m) if m.is_file() => continue,
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => {
                        error(discovery, plain, e, DiscoverOperation::InspectFile);
                        continue;
                    }
                }
                match SessionFile::inspect(Agent::Codex, path.clone()) {
                    Ok(mut file) => {
                        file.kind = if path
                            .strip_prefix(&base)
                            .unwrap_or(&path)
                            .components()
                            .any(|p| p.as_os_str() == "subagents")
                        {
                            FileKind::Subagent
                        } else {
                            FileKind::Main
                        };
                        discovery.files.push(file);
                    }
                    Err(e) => error(discovery, path, e, DiscoverOperation::InspectFile),
                }
            }
        }
    }
    discovery.files.sort_by(|a, b| a.path.cmp(&b.path));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compressed_budget_distinguishes_exact_eof_and_excess() {
        let mut input = CompressedLimit::new(&b"1234567890"[..], 8);
        let mut out = Vec::new();
        assert_eq!(input.read(&mut []).unwrap(), 0);
        assert_eq!(
            input.read_to_end(&mut out).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(out, b"12345678");
        assert_eq!(
            input.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(input.inner, b"0"); // one probe byte, even on retry
        let mut exact = CompressedLimit::new(&b"12345678"[..], 8);
        out.clear();
        assert_eq!(exact.read_to_end(&mut out).unwrap(), 8);
        assert_eq!(out, b"12345678");
    }

    #[test]
    fn compressed_budget_applies_after_open_to_appended_non_output_frames() {
        use std::io::Write;
        let frame = zstd::stream::encode_all(b"token event".as_slice(), 1).unwrap();
        // Zstandard skippable frame: magic, payload size, then payload.
        let skipped = [0x50, 0x2a, 0x4d, 0x18, 4, 0, 0, 0, 1, 2, 3, 4];
        for exceeds in [false, true] {
            let tmp = tempfile::NamedTempFile::new().unwrap();
            fs::write(tmp.path(), &frame).unwrap();
            let limit = (frame.len() + skipped.len() - usize::from(exceeds)) as u64;
            let file = File::open(tmp.path()).unwrap();
            assert!(file.metadata().unwrap().len() <= limit);
            let mut input = open_compressed(file, limit).unwrap();
            fs::OpenOptions::new()
                .append(true)
                .open(tmp.path())
                .unwrap()
                .write_all(&skipped)
                .unwrap();
            let mut decoded = Vec::new();
            let result = input.read_to_end(&mut decoded);
            assert_eq!(result.is_err(), exceeds);
            if exceeds {
                let error = result.unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::InvalidData);
                assert!(error.to_string().contains("input safety limit"));
            }
            assert_eq!(decoded, b"token event");
            let reopened = open_compressed(File::open(tmp.path()).unwrap(), limit);
            assert_eq!(reopened.is_err(), exceeds);
        }
    }

    #[test]
    fn decoded_budget_distinguishes_exact_eof_and_excess() {
        for (text, exceeds) in [
            (b"12345678".as_slice(), false),
            (b"123456789".as_slice(), true),
        ] {
            let tmp = tempfile::NamedTempFile::new().unwrap();
            fs::write(tmp.path(), zstd::stream::encode_all(text, 1).unwrap()).unwrap();
            let decoder = zstd::stream::read::Decoder::new(CompressedLimit::new(
                File::open(tmp.path()).unwrap(),
                MAX_BYTES,
            ))
            .unwrap();
            let mut input = Input::Compressed {
                decoder,
                remaining: 8,
            };
            let mut bytes = Vec::new();
            assert_eq!(input.read_to_end(&mut bytes).is_err(), exceeds);
            assert_eq!(bytes, b"12345678");
        }
    }
}
