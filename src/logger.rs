//! Continuous streaming session logger with buffered I/O and automatic file rotation.
//!
//! Unlike the in-memory `16 MiB` ring buffer, [`SessionLogger`] streams every RX/TX/SYS
//! event straight to disk so multi-day burn-in captures never lose data or exhaust RAM.

use crate::framing::EntryKind;
use crate::protocol::{CharEncoding, DisplayMode, format_bytes_encoded};
use chrono::Local;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

/// Default file size cap before rotating to a numbered sibling file (`64 MiB`).
pub const DEFAULT_ROTATE_BYTES: u64 = 64 * 1024 * 1024;

/// Streaming session log writer with automatic size-based rotation.
pub struct SessionLogger {
    base_path: PathBuf,
    active_path: PathBuf,
    writer: BufWriter<File>,
    rotate_limit_bytes: u64,
    current_file_bytes: u64,
    total_bytes_written: u64,
    rotation_index: u32,
}

impl SessionLogger {
    /// Opens (or creates) `path` for streaming append-only session logging.
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        Self::open_with_limit(path, DEFAULT_ROTATE_BYTES)
    }

    /// Opens `path` with a custom rotation threshold (useful for tests or tight disk quotas).
    pub fn open_with_limit(path: impl Into<PathBuf>, rotate_limit_bytes: u64) -> io::Result<Self> {
        let base_path = path.into();
        if let Some(parent) = base_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&base_path)?;
        let initial_len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let mut logger = Self {
            active_path: base_path.clone(),
            base_path,
            writer: BufWriter::with_capacity(16 * 1024, file),
            rotate_limit_bytes: rotate_limit_bytes.max(1024),
            current_file_bytes: initial_len,
            total_bytes_written: 0,
            rotation_index: 0,
        };
        let banner = format!(
            "--- txrx live session log started at {} ---\n",
            Local::now().format("%Y-%m-%d %H:%M:%S")
        );
        logger.write_raw_line(&banner)?;
        logger.flush()?;
        Ok(logger)
    }

    /// Appends a timestamped RX / TX / SYS payload line to the active log file.
    pub fn log_chunk(
        &mut self,
        kind: EntryKind,
        bytes: &[u8],
        display_mode: DisplayMode,
        encoding: CharEncoding,
    ) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let ts = Local::now().format("%H:%M:%S%.3f");
        let body = format_bytes_encoded(bytes, display_mode, encoding, false);
        let line = format!("[{ts}] {} {body}\n", kind.tag());
        self.write_raw_line(&line)
    }

    /// Appends a timestamped system event message (`SYS`).
    pub fn log_system(&mut self, msg: &str) -> io::Result<()> {
        let ts = Local::now().format("%H:%M:%S%.3f");
        let line = format!("[{ts}] SYS {msg}\n");
        self.write_raw_line(&line)
    }

    /// Flushes buffered writes to the operating system.
    pub fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }

    /// Returns the path of the currently active log file.
    pub fn active_path(&self) -> &Path {
        &self.active_path
    }

    /// Returns the base path chosen when logging began.
    pub fn base_path(&self) -> &Path {
        &self.base_path
    }

    /// Total bytes written across all rotated segments in this logging session.
    pub fn total_bytes_written(&self) -> u64 {
        self.total_bytes_written
    }

    /// Number of rotations performed so far.
    pub fn rotation_count(&self) -> u32 {
        self.rotation_index
    }

    fn write_raw_line(&mut self, text: &str) -> io::Result<()> {
        let bytes = text.as_bytes();
        if self.current_file_bytes > 0
            && self.current_file_bytes.saturating_add(bytes.len() as u64) > self.rotate_limit_bytes
        {
            self.rotate()?;
        }
        self.writer.write_all(bytes)?;
        self.current_file_bytes = self.current_file_bytes.saturating_add(bytes.len() as u64);
        self.total_bytes_written = self.total_bytes_written.saturating_add(bytes.len() as u64);
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.writer.flush()?;
        self.rotation_index = self.rotation_index.saturating_add(1);
        let next_path = rotated_path(&self.base_path, self.rotation_index);
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&next_path)?;
        self.writer = BufWriter::with_capacity(16 * 1024, file);
        self.active_path = next_path;
        self.current_file_bytes = 0;
        Ok(())
    }
}

impl Drop for SessionLogger {
    fn drop(&mut self) {
        let _ = self.writer.flush();
    }
}

fn rotated_path(base: &Path, index: u32) -> PathBuf {
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("txrx-session");
    let ext = base.extension().and_then(|s| s.to_str());
    let file_name = match ext {
        Some(ext) if !ext.is_empty() => format!("{stem}.{index}.{ext}"),
        _ => format!("{stem}.{index}"),
    };
    base.with_file_name(file_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn streams_chunks_and_rotates_when_exceeding_limit() {
        let dir = tempdir().unwrap();
        let base = dir.path().join("burnin.log");
        let mut logger = SessionLogger::open_with_limit(&base, 1024).unwrap();

        let payload = vec![b'A'; 300];
        for _ in 0..8 {
            logger
                .log_chunk(
                    EntryKind::Rx,
                    &payload,
                    DisplayMode::Ascii,
                    CharEncoding::Utf8,
                )
                .unwrap();
        }
        logger.flush().unwrap();

        assert!(logger.rotation_count() >= 1);
        assert!(logger.total_bytes_written() > 2400);
        assert!(base.exists());
        let first_rotated = dir.path().join("burnin.1.log");
        assert!(first_rotated.exists());
        let content = fs::read_to_string(&first_rotated).unwrap();
        assert!(content.contains("RX "));
    }
}
