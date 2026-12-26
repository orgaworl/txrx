//! Stream packet framing and memory-bounded ring buffer for serial logs.

use crate::protocol::{CharEncoding, DisplayMode, format_bytes_encoded};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Maximum bytes accumulated in a single in-flight frame before forced flush.
pub const MAX_FRAME_BYTES: usize = 4096;

/// Default maximum number of log entries retained in memory.
pub const DEFAULT_MAX_LOG_ENTRIES: usize = 10_000;

/// Maximum total raw payload bytes retained across the log buffer (16 MiB).
pub const MAX_TOTAL_BUFFERED_BYTES: usize = 16 * 1024 * 1024;

/// Direction or category of a terminal log entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryKind {
    Rx,
    Tx,
    System,
}

impl EntryKind {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Rx => "RX",
            Self::Tx => "TX",
            Self::System => "SYS",
        }
    }
}

/// Strategy used to segment incoming byte streams into discrete log entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FramingMode {
    /// Split immediately on `\n` (including `\r\n`), and flush trailing partial lines after idle timeout.
    NewlineWithIdle { idle_ms: u64 },
    /// Group bytes that arrive within `timeout_ms` of each other into one packet frame.
    PacketTimeout { timeout_ms: u64 },
    /// Emit each OS read chunk immediately with zero buffering delay.
    Immediate,
}

impl Default for FramingMode {
    fn default() -> Self {
        Self::NewlineWithIdle { idle_ms: 40 }
    }
}

impl FramingMode {
    pub const PRESETS: [Self; 5] = [
        Self::NewlineWithIdle { idle_ms: 40 },
        Self::PacketTimeout { timeout_ms: 10 },
        Self::PacketTimeout { timeout_ms: 20 },
        Self::PacketTimeout { timeout_ms: 50 },
        Self::Immediate,
    ];

    pub fn label(self) -> String {
        match self {
            Self::NewlineWithIdle { .. } => "Line (\\n + 40ms idle)".to_string(),
            Self::PacketTimeout { timeout_ms } => format!("Timeout ({timeout_ms} ms)"),
            Self::Immediate => "Raw Chunks (0 ms)".to_string(),
        }
    }

    pub fn short_label(self) -> String {
        match self {
            Self::NewlineWithIdle { .. } => "Frame: Line".to_string(),
            Self::PacketTimeout { timeout_ms } => format!("Frame: {timeout_ms}ms"),
            Self::Immediate => "Frame: Raw".to_string(),
        }
    }

    pub fn idle_duration(self) -> Option<Duration> {
        match self {
            Self::NewlineWithIdle { idle_ms } => Some(Duration::from_millis(idle_ms.max(5))),
            Self::PacketTimeout { timeout_ms } => Some(Duration::from_millis(timeout_ms.max(2))),
            Self::Immediate => None,
        }
    }
}

/// A single timestamped entry in the serial monitor log.
#[derive(Debug, Clone)]
pub struct LogEntry {
    pub id: u64,
    pub timestamp: DateTime<Local>,
    pub kind: EntryKind,
    pub bytes: Vec<u8>,
    pub note: Option<String>,
}

impl LogEntry {
    pub fn format_time(&self) -> String {
        self.timestamp.format("%H:%M:%S%.3f").to_string()
    }

    pub fn render_body(&self, mode: DisplayMode, show_control_tokens: bool) -> String {
        self.render_body_encoded(mode, CharEncoding::Utf8, show_control_tokens)
    }

    pub fn render_body_encoded(
        &self,
        mode: DisplayMode,
        encoding: CharEncoding,
        show_control_tokens: bool,
    ) -> String {
        if let Some(note) = &self.note {
            if self.bytes.is_empty() {
                return note.clone();
            }
            return format!(
                "{note} ({})",
                format_bytes_encoded(&self.bytes, mode, encoding, show_control_tokens)
            );
        }
        format_bytes_encoded(&self.bytes, mode, encoding, show_control_tokens)
    }

    pub fn format_export_line(
        &self,
        mode: DisplayMode,
        show_timestamps: bool,
        show_direction: bool,
        show_control_tokens: bool,
    ) -> String {
        self.format_export_line_encoded(
            mode,
            CharEncoding::Utf8,
            show_timestamps,
            show_direction,
            show_control_tokens,
        )
    }

    pub fn format_export_line_encoded(
        &self,
        mode: DisplayMode,
        encoding: CharEncoding,
        show_timestamps: bool,
        show_direction: bool,
        show_control_tokens: bool,
    ) -> String {
        let mut line = String::new();
        if show_timestamps {
            line.push('[');
            line.push_str(&self.format_time());
            line.push_str("] ");
        }
        if show_direction {
            line.push_str(self.kind.tag());
            line.push_str(": ");
        }
        line.push_str(&self.render_body_encoded(mode, encoding, show_control_tokens));
        line
    }
}

/// Accumulates raw incoming RX bytes and segments them into complete frames.
#[derive(Debug)]
pub struct FrameAccumulator {
    mode: FramingMode,
    buffer: Vec<u8>,
    first_byte_time: Option<DateTime<Local>>,
    last_byte_instant: Option<Instant>,
}

impl FrameAccumulator {
    pub fn new(mode: FramingMode) -> Self {
        Self {
            mode,
            buffer: Vec::with_capacity(512),
            first_byte_time: None,
            last_byte_instant: None,
        }
    }

    pub fn set_mode(&mut self, mode: FramingMode) -> Option<(DateTime<Local>, Vec<u8>)> {
        self.mode = mode;
        self.flush_all()
    }

    pub fn mode(&self) -> FramingMode {
        self.mode
    }

    pub fn has_pending(&self) -> bool {
        !self.buffer.is_empty()
    }

    /// Pushes a newly arrived chunk of bytes and returns zero or more completed `(timestamp, bytes)` frames.
    pub fn push_chunk(
        &mut self,
        chunk: &[u8],
        arrived_at: DateTime<Local>,
        now: Instant,
    ) -> Vec<(DateTime<Local>, Vec<u8>)> {
        if chunk.is_empty() {
            return Vec::new();
        }

        let mut completed = Vec::new();

        match self.mode {
            FramingMode::Immediate => {
                if let Some(prev) = self.flush_all() {
                    completed.push(prev);
                }
                for sub in chunk.chunks(MAX_FRAME_BYTES) {
                    completed.push((arrived_at, sub.to_vec()));
                }
            }
            FramingMode::PacketTimeout { timeout_ms } => {
                let timeout = Duration::from_millis(timeout_ms.max(2));
                if let Some(last) = self.last_byte_instant
                    && now.saturating_duration_since(last) >= timeout
                    && let Some(prev) = self.flush_all()
                {
                    completed.push(prev);
                }

                for &byte in chunk {
                    if self.buffer.is_empty() {
                        self.first_byte_time = Some(arrived_at);
                    }
                    self.buffer.push(byte);
                    if self.buffer.len() >= MAX_FRAME_BYTES
                        && let Some(frame) = self.flush_all()
                    {
                        completed.push(frame);
                    }
                }
                self.last_byte_instant = Some(now);
            }
            FramingMode::NewlineWithIdle { .. } => {
                for &byte in chunk {
                    if self.buffer.is_empty() {
                        self.first_byte_time = Some(arrived_at);
                    }
                    self.buffer.push(byte);
                    if (byte == b'\n' || self.buffer.len() >= MAX_FRAME_BYTES)
                        && let Some(frame) = self.flush_all()
                    {
                        completed.push(frame);
                    }
                }
                if !self.buffer.is_empty() {
                    self.last_byte_instant = Some(now);
                }
            }
        }

        completed
    }

    /// Flushes pending bytes if the idle duration has elapsed.
    pub fn flush_if_expired(&mut self, now: Instant) -> Option<(DateTime<Local>, Vec<u8>)> {
        let idle = self.mode.idle_duration()?;
        let last = self.last_byte_instant?;
        if !self.buffer.is_empty() && now.saturating_duration_since(last) >= idle {
            self.flush_all()
        } else {
            None
        }
    }

    /// Unconditionally flushes any buffered bytes.
    pub fn flush_all(&mut self) -> Option<(DateTime<Local>, Vec<u8>)> {
        if self.buffer.is_empty() {
            self.first_byte_time = None;
            self.last_byte_instant = None;
            return None;
        }
        let ts = self.first_byte_time.take().unwrap_or_else(Local::now);
        self.last_byte_instant = None;
        let bytes = std::mem::take(&mut self.buffer);
        Some((ts, bytes))
    }
}

/// Memory-bounded ring buffer storing serial monitor entries and traffic counters.
#[derive(Debug)]
pub struct LogBuffer {
    entries: VecDeque<LogEntry>,
    max_entries: usize,
    buffered_bytes: usize,
    next_id: u64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_frames: u64,
    pub tx_frames: u64,
}

impl Default for LogBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_LOG_ENTRIES)
    }
}

impl LogBuffer {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: VecDeque::with_capacity(max_entries.min(2048)),
            max_entries: max_entries.max(100),
            buffered_bytes: 0,
            next_id: 1,
            rx_bytes: 0,
            tx_bytes: 0,
            rx_frames: 0,
            tx_frames: 0,
        }
    }

    pub fn entries(&self) -> &VecDeque<LogEntry> {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn push_rx(&mut self, timestamp: DateTime<Local>, bytes: Vec<u8>) -> u64 {
        self.record_wire_rx(bytes.len());
        self.push_entry(EntryKind::Rx, timestamp, bytes, None)
    }

    pub fn push_tx(
        &mut self,
        timestamp: DateTime<Local>,
        bytes: Vec<u8>,
        note: Option<String>,
    ) -> u64 {
        self.record_wire_tx(bytes.len());
        self.push_entry(EntryKind::Tx, timestamp, bytes, note)
    }

    pub fn record_wire_rx(&mut self, byte_len: usize) {
        self.rx_bytes = self.rx_bytes.saturating_add(byte_len as u64);
        self.rx_frames = self.rx_frames.saturating_add(1);
    }

    pub fn record_wire_tx(&mut self, byte_len: usize) {
        self.tx_bytes = self.tx_bytes.saturating_add(byte_len as u64);
        self.tx_frames = self.tx_frames.saturating_add(1);
    }

    pub fn push_uncounted(
        &mut self,
        kind: EntryKind,
        timestamp: DateTime<Local>,
        bytes: Vec<u8>,
        note: Option<String>,
    ) -> u64 {
        self.push_entry(kind, timestamp, bytes, note)
    }

    pub fn push_system(&mut self, message: impl Into<String>) -> u64 {
        self.push_entry(
            EntryKind::System,
            Local::now(),
            Vec::new(),
            Some(message.into()),
        )
    }

    fn push_entry(
        &mut self,
        kind: EntryKind,
        timestamp: DateTime<Local>,
        bytes: Vec<u8>,
        note: Option<String>,
    ) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.buffered_bytes = self.buffered_bytes.saturating_add(bytes.len());

        self.entries.push_back(LogEntry {
            id,
            timestamp,
            kind,
            bytes,
            note,
        });

        while self.entries.len() > self.max_entries
            || (self.buffered_bytes > MAX_TOTAL_BUFFERED_BYTES && self.entries.len() > 1)
        {
            if let Some(evicted) = self.entries.pop_front() {
                self.buffered_bytes = self.buffered_bytes.saturating_sub(evicted.bytes.len());
            }
        }

        id
    }

    pub fn clear_entries(&mut self) {
        self.entries.clear();
        self.buffered_bytes = 0;
    }

    pub fn reset_counters(&mut self) {
        self.rx_bytes = 0;
        self.tx_bytes = 0;
        self.rx_frames = 0;
        self.tx_frames = 0;
    }

    /// Exports all retained log entries as formatted UTF-8 text.
    pub fn export_text(
        &self,
        mode: DisplayMode,
        show_timestamps: bool,
        show_direction: bool,
        show_control_tokens: bool,
    ) -> String {
        self.export_text_encoded(
            mode,
            CharEncoding::Utf8,
            show_timestamps,
            show_direction,
            show_control_tokens,
        )
    }

    /// Exports all retained log entries decoded with `encoding`.
    pub fn export_text_encoded(
        &self,
        mode: DisplayMode,
        encoding: CharEncoding,
        show_timestamps: bool,
        show_direction: bool,
        show_control_tokens: bool,
    ) -> String {
        let mut out = String::with_capacity(self.entries.len() * 48);
        for entry in &self.entries {
            out.push_str(&entry.format_export_line_encoded(
                mode,
                encoding,
                show_timestamps,
                show_direction,
                show_control_tokens,
            ));
            out.push('\n');
        }
        out
    }

    /// Exports raw received bytes concatenated in arrival order.
    pub fn export_raw_rx(&self) -> Vec<u8> {
        let mut raw = Vec::new();
        for entry in &self.entries {
            if entry.kind == EntryKind::Rx {
                raw.extend_from_slice(&entry.bytes);
            }
        }
        raw
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newline_framing_splits_lines_and_flushes_idle_prompt() {
        let mut acc = FrameAccumulator::new(FramingMode::NewlineWithIdle { idle_ms: 40 });
        let ts = Local::now();
        let t0 = Instant::now();

        let frames = acc.push_chunk(b"booting...\r\nready\r\nlogin: ", ts, t0);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].1, b"booting...\r\n");
        assert_eq!(frames[1].1, b"ready\r\n");
        assert!(acc.has_pending());

        // Not expired yet at +20ms
        assert!(
            acc.flush_if_expired(t0 + Duration::from_millis(20))
                .is_none()
        );

        // Flushes trailing prompt at +45ms
        let prompt = acc
            .flush_if_expired(t0 + Duration::from_millis(45))
            .expect("should flush prompt");
        assert_eq!(prompt.1, b"login: ");
        assert!(!acc.has_pending());
    }

    #[test]
    fn packet_timeout_groups_burst_and_splits_after_gap() {
        let mut acc = FrameAccumulator::new(FramingMode::PacketTimeout { timeout_ms: 20 });
        let ts = Local::now();
        let t0 = Instant::now();

        assert!(acc.push_chunk(&[0x01, 0x03], ts, t0).is_empty());
        assert!(
            acc.push_chunk(&[0x00, 0x00, 0x00, 0x02], ts, t0 + Duration::from_millis(5))
                .is_empty()
        );

        // Next burst arrives 30ms later -> previous packet flushes automatically
        let frames = acc.push_chunk(&[0xAA, 0x55], ts, t0 + Duration::from_millis(36));
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].1, vec![0x01, 0x03, 0x00, 0x00, 0x00, 0x02]);

        let last = acc
            .flush_if_expired(t0 + Duration::from_millis(60))
            .unwrap();
        assert_eq!(last.1, vec![0xAA, 0x55]);
    }

    #[test]
    fn ring_buffer_enforces_entry_and_memory_caps() {
        let mut buf = LogBuffer::new(100);
        let ts = Local::now();
        for i in 0..250u8 {
            buf.push_rx(ts, vec![i; 10]);
        }
        assert_eq!(buf.len(), 100);
        assert_eq!(buf.rx_frames, 250);
        assert_eq!(buf.rx_bytes, 2500);
        assert_eq!(buf.entries().front().unwrap().bytes[0], 150);
    }
}
