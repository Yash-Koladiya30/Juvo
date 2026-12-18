//! Resumable, verified model downloads.
//!
//! Files download to `<name>.part`, resume with HTTP Range, are hashed while
//! streaming, and are moved into place only when size and SHA-256 match.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::manifest::{ModelEntry, ModelFile};
use crate::stop::StopToken;

/// Free space kept on top of what a download needs.
const DISK_MARGIN: u64 = 512 * 1024 * 1024;
const CHUNK: usize = 256 * 1024;
/// Failed attempts in a row, without any new data, before giving up.
const MAX_ATTEMPTS: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub file_index: usize,
    pub file_count: usize,
    pub downloaded: u64,
    pub total: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("not enough disk space: need {needed} bytes, {available} available")]
    DiskSpace { needed: u64, available: u64 },
    #[error("only https downloads are allowed")]
    InsecureUrl,
    #[error("download failed: {0}")]
    Http(String),
    #[error("download failed: the server answered {0}")]
    Status(u16),
    #[error("{file}: checksum does not match; the file was deleted")]
    Checksum { file: String },
    #[error("{file}: size does not match")]
    Size { file: String },
    #[error("{file}: the archive does not hold the expected files")]
    Unpack { file: String },
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl DownloadError {
    /// Worth trying again: the connection failed, not the request or the disk.
    fn is_transient(&self) -> bool {
        use io::ErrorKind as K;
        match self {
            DownloadError::Http(_) => true,
            DownloadError::Status(s) => *s == 408 || *s == 429 || *s >= 500,
            DownloadError::Io(e) => !matches!(
                e.kind(),
                K::StorageFull
                    | K::QuotaExceeded
                    | K::PermissionDenied
                    | K::ReadOnlyFilesystem
                    | K::NotFound
            ),
            _ => false,
        }
    }
}

/// Downloads model files into `<root>/<model id>/`.
pub struct Downloader {
    root: PathBuf,
    agent: ureq::Agent,
    stop: StopToken,
    retry_delay: Duration,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// HTTPS everywhere; plain HTTP only to the local machine (tests).
fn url_allowed(url: &str) -> bool {
    url.starts_with("https://")
        || url.starts_with("http://127.0.0.1:")
        || url.starts_with("http://localhost:")
}

impl Downloader {
    pub fn new(root: impl Into<PathBuf>, stop: StopToken) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(20)))
            .max_redirects(10)
            .user_agent("Juvo")
            // The OS's own TLS and certificate store (Security.framework / SChannel).
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .new_agent();
        Self {
            root: root.into(),
            agent,
            stop,
            retry_delay: Duration::from_secs(2),
        }
    }

    /// Pause after the first failed attempt; later ones wait longer.
    pub fn with_retry_delay(mut self, delay: Duration) -> Self {
        self.retry_delay = delay;
        self
    }

    pub fn model_dir(&self, model: &ModelEntry) -> PathBuf {
        self.root.join(&model.id)
    }

    /// Whether every file is present with the right size (checksums are
    /// verified at download time).
    pub fn is_installed(&self, model: &ModelEntry) -> bool {
        let dir = self.model_dir(model);
        model.files.iter().all(|f| present(&dir, f))
    }

    /// Bytes still to fetch (counting partial files).
    pub fn remaining(&self, model: &ModelEntry) -> u64 {
        let dir = self.model_dir(model);
        model
            .files
            .iter()
            .map(|f| {
                if present(&dir, f) {
                    0
                } else {
                    let part = fs::metadata(part_path(&dir, f))
                        .map(|m| m.len())
                        .unwrap_or(0);
                    f.size.saturating_sub(part)
                }
            })
            .sum()
    }

    pub fn download(
        &self,
        model: &ModelEntry,
        on_progress: &mut dyn FnMut(Progress),
    ) -> Result<(), DownloadError> {
        if model.files.iter().any(|f| !url_allowed(&f.url)) {
            return Err(DownloadError::InsecureUrl);
        }
        let dir = self.model_dir(model);
        fs::create_dir_all(&dir)?;
        let needed = self.remaining(model);
        let available = fs4::available_space(&dir)?;
        if needed + DISK_MARGIN > available {
            return Err(DownloadError::DiskSpace {
                needed: needed + DISK_MARGIN,
                available,
            });
        }
        let total = model.total_size();
        let mut done_before = 0;
        for (i, f) in model.files.iter().enumerate() {
            if !present(&dir, f) {
                self.fetch_resuming(f, &dir, &mut |n| {
                    on_progress(Progress {
                        file_index: i,
                        file_count: model.files.len(),
                        downloaded: done_before + n,
                        total,
                    })
                })?;
                if !f.unpack.is_empty() {
                    unpack(&dir, f)?;
                }
            }
            done_before += f.size;
            on_progress(Progress {
                file_index: i,
                file_count: model.files.len(),
                downloaded: done_before,
                total,
            });
        }
        Ok(())
    }

    /// Deletes a model's folder (Settings → delete / redownload).
    pub fn remove(&self, model: &ModelEntry) -> io::Result<()> {
        match fs::remove_dir_all(self.model_dir(model)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            r => r,
        }
    }

    /// Fetches a file, picking up where it stopped when the connection drops.
    fn fetch_resuming(
        &self,
        f: &ModelFile,
        dir: &Path,
        on_bytes: &mut dyn FnMut(u64),
    ) -> Result<(), DownloadError> {
        let part = part_path(dir, f);
        let have = || fs::metadata(&part).map_or(0, |m| m.len());
        let mut failures = 0;
        loop {
            let before = have();
            match self.fetch(f, dir, on_bytes) {
                Err(e) if e.is_transient() => {
                    failures = if have() > before { 1 } else { failures + 1 };
                    if failures >= MAX_ATTEMPTS {
                        return Err(e);
                    }
                    self.pause(self.retry_delay * failures)?;
                }
                r => return r,
            }
        }
    }

    /// Sleeps in short slices so a cancel is noticed quickly.
    fn pause(&self, total: Duration) -> Result<(), DownloadError> {
        let end = Instant::now() + total;
        loop {
            if self.stop.is_stopped() {
                return Err(DownloadError::Cancelled);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
    }

    fn fetch(
        &self,
        f: &ModelFile,
        dir: &Path,
        on_bytes: &mut dyn FnMut(u64),
    ) -> Result<(), DownloadError> {
        let part = part_path(dir, f);
        let mut hasher = Sha256::new();
        let mut have = 0u64;
        if let Ok(mut existing) = fs::File::open(&part) {
            let mut buf = vec![0u8; CHUNK];
            loop {
                let n = existing.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                have += n as u64;
            }
        }
        if have > f.size {
            fs::remove_file(&part)?;
            return self.fetch(f, dir, on_bytes);
        }
        if have < f.size {
            let mut req = self.agent.get(&f.url);
            if have > 0 {
                req = req.header("Range", format!("bytes={have}-"));
            }
            let resp = req.call().map_err(|e| DownloadError::Http(e.to_string()))?;
            let status = resp.status().as_u16();
            let mut out = match status {
                206 if have > 0 => fs::OpenOptions::new().append(true).open(&part)?,
                200 => {
                    // A new download, or the server ignored the range: start
                    // over. (Windows cannot shorten a file opened to append.)
                    hasher = Sha256::new();
                    have = 0;
                    fs::File::create(&part)?
                }
                s => return Err(DownloadError::Status(s)),
            };
            let mut body = resp.into_body().into_reader();
            let mut buf = vec![0u8; CHUNK];
            loop {
                if self.stop.is_stopped() {
                    return Err(DownloadError::Cancelled);
                }
                let n = body.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                if have + n as u64 > f.size {
                    drop(out);
                    fs::remove_file(&part)?;
                    return Err(DownloadError::Size {
                        file: f.name.clone(),
                    });
                }
                out.write_all(&buf[..n])?;
                hasher.update(&buf[..n]);
                have += n as u64;
                on_bytes(have);
            }
            out.sync_all()?;
        }
        if have != f.size {
            return Err(DownloadError::Size {
                file: f.name.clone(),
            });
        }
        if hex(&hasher.finalize()) != f.sha256 {
            fs::remove_file(&part)?;
            return Err(DownloadError::Checksum {
                file: f.name.clone(),
            });
        }
        fs::rename(&part, dir.join(&f.name))?;
        Ok(())
    }
}

/// Whether a manifest file is on disk: the file itself with the right size
/// or, for an archive, every file taken out of it (checksums are verified
/// at download time).
fn present(dir: &Path, f: &ModelFile) -> bool {
    if f.unpack.is_empty() {
        fs::metadata(dir.join(&f.name)).is_ok_and(|m| m.len() == f.size)
    } else {
        f.unpack
            .iter()
            .all(|n| fs::metadata(dir.join(n)).is_ok_and(|m| m.len() > 0))
    }
}

/// Renames or deletes can fail for a moment on Windows while a virus scanner
/// holds a file that was just written. A few short retries get past that.
fn settle<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut tries = 0;
    loop {
        match op() {
            Err(e) if tries < 8 && e.kind() != io::ErrorKind::NotFound => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(40 * tries));
            }
            r => return r,
        }
    }
}

/// No single unpacked file may be larger than this.
const MAX_UNPACKED: u64 = 4 * 1024 * 1024 * 1024;

/// Takes the wanted files out of a verified `.tar.bz2` and removes the
/// archive. Paths inside the archive are never used to decide where a
/// file is written: only the listed names, flat in the model's folder.
fn unpack(dir: &Path, f: &ModelFile) -> Result<(), DownloadError> {
    let failed = || DownloadError::Unpack {
        file: f.name.clone(),
    };
    let archive_path = dir.join(&f.name);
    let reader = bzip2_rs::DecoderReader::new(io::BufReader::new(fs::File::open(&archive_path)?));
    let mut archive = tar::Archive::new(reader);
    let mut found: Vec<&str> = Vec::new();
    for entry in archive.entries()? {
        let mut entry = entry.map_err(|_| failed())?;
        if entry.header().entry_type() != tar::EntryType::Regular {
            continue;
        }
        let path = entry.path().map_err(|_| failed())?;
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(wanted) = f.unpack.iter().find(|u| u.as_str() == name) else {
            continue;
        };
        if found.contains(&wanted.as_str()) || entry.size() > MAX_UNPACKED {
            return Err(failed());
        }
        let part = dir.join(format!("{wanted}.part"));
        {
            let mut out = fs::File::create(&part)?;
            io::copy(&mut entry, &mut out)?;
            out.sync_all()?;
            // Closed here, before the rename.
        }
        settle(|| fs::rename(&part, dir.join(wanted)))?;
        found.push(wanted);
    }
    // Close the archive before touching it: Windows cannot delete an open file.
    drop(archive);
    if found.len() != f.unpack.len() {
        for name in found {
            let _ = fs::remove_file(dir.join(name));
        }
        return Err(failed());
    }
    settle(|| fs::remove_file(&archive_path))?;
    Ok(())
}

fn part_path(dir: &Path, f: &ModelFile) -> PathBuf {
    dir.join(format!("{}.part", f.name))
}

#[cfg(test)]
mod tests;
