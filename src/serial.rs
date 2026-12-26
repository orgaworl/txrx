//! Cross-platform serial port discovery, single-handle background I/O worker, and virtual loopback device.

use crate::config::SerialConfig;
use chrono::{DateTime, Local};
use serialport::{SerialPort, SerialPortType};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Built-in virtual loopback port URI available on all platforms for hardware-free testing.
pub const VIRTUAL_LOOPBACK_PORT: &str = "loopback://virtual";

const IO_POLL_TIMEOUT: Duration = Duration::from_millis(12);
const MODEM_POLL_INTERVAL: Duration = Duration::from_millis(200);

/// Metadata describing an available serial port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortInfoEntry {
    pub name: String,
    pub subtitle: String,
    pub is_virtual: bool,
}

impl PortInfoEntry {
    pub fn display_label(&self) -> String {
        if self.subtitle.is_empty() {
            self.name.clone()
        } else {
            format!("{} — {}", self.name, self.subtitle)
        }
    }
}

/// Modem input status lines polled from the UART driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModemLines {
    pub cts: bool,
    pub dsr: bool,
    pub cd: bool,
    pub ri: bool,
}

/// Commands sent from the UI thread to the background serial I/O thread.
#[derive(Debug)]
pub enum IoCommand {
    Write {
        bytes: Vec<u8>,
        note: Option<String>,
    },
    SendFile {
        file_name: String,
        data: Vec<u8>,
        chunk_size: usize,
        chunk_delay_ms: u64,
    },
    CancelFile,
    SetDtr(bool),
    SetRts(bool),
    SendBreak,
    Close,
}

/// Events streamed from the background serial I/O thread back to the UI.
#[derive(Debug, Clone)]
pub enum IoEvent {
    Connected {
        port_name: String,
        dtr: bool,
        rts: bool,
    },
    OpenFailed {
        port_name: String,
        error: String,
    },
    Rx {
        bytes: Vec<u8>,
        timestamp: DateTime<Local>,
    },
    Tx {
        bytes: Vec<u8>,
        timestamp: DateTime<Local>,
        note: Option<String>,
    },
    FileProgress {
        file_name: String,
        sent_bytes: usize,
        total_bytes: usize,
    },
    FileDone {
        file_name: String,
        total_bytes: usize,
        cancelled: bool,
    },
    ModemStatus(ModemLines),
    Warning(String),
    Disconnected {
        port_name: String,
        reason: Option<String>,
        unexpected: bool,
    },
}

///Enumerates available hardware serial ports across macOS, Linux, and Windows,
/// sorted naturally with the built-in virtual loopback port appended last.
pub fn discover_ports() -> Vec<PortInfoEntry> {
    let mut list = Vec::new();

    if let Ok(ports) = serialport::available_ports() {
        for p in ports {
            let subtitle = describe_port_type(&p.port_type);
            list.push(PortInfoEntry {
                name: p.port_name,
                subtitle,
                is_virtual: false,
            });
        }
    }

    list.sort_by(|a, b| port_sort_key(&a.name).cmp(&port_sort_key(&b.name)));
    list.dedup_by(|a, b| a.name == b.name);

    list.push(PortInfoEntry {
        name: VIRTUAL_LOOPBACK_PORT.to_string(),
        subtitle: "Built-in Echo & AT Simulator".to_string(),
        is_virtual: true,
    });

    list
}

fn describe_port_type(port_type: &SerialPortType) -> String {
    match port_type {
        SerialPortType::UsbPort(usb) => {
            let mut parts = Vec::new();
            if let Some(product) = usb
                .product
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                parts.push(product.to_string());
            } else if let Some(mfg) = usb
                .manufacturer
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                parts.push(mfg.to_string());
            }
            parts.push(format!("USB {:04X}:{:04X}", usb.vid, usb.pid));
            parts.join(" · ")
        }
        SerialPortType::BluetoothPort => "Bluetooth Serial".to_string(),
        SerialPortType::PciPort => "PCI/Onboard UART".to_string(),
        SerialPortType::Unknown => String::new(),
    }
}

/// Computes a cross-platform natural ordering key for serial device names:
/// - Prioritizes USB call-out devices (`/dev/cu.usb*`, `/dev/ttyUSB*`, `/dev/ttyACM*`, `COM*`).
/// - Sorts Windows `COM1..COM256` numerically (`COM2` before `COM10`).
/// - Places macOS blocking `/dev/tty.*` entries after non-blocking `/dev/cu.*` entries.
pub fn port_sort_key(name: &str) -> (u8, u32, String) {
    let lower = name.to_ascii_lowercase();

    if name == VIRTUAL_LOOPBACK_PORT {
        return (9, u32::MAX, lower);
    }

    // Windows COMn numerical sorting
    if let Some(num_str) = lower.strip_prefix("com")
        && let Ok(num) = num_str.parse::<u32>()
    {
        return (0, num, lower);
    }

    // macOS preferred callout USB devices
    if lower.starts_with("/dev/cu.usb")
        || lower.starts_with("/dev/cu.slab")
        || lower.starts_with("/dev/cu.wch")
        || lower.starts_with("/dev/cu.modem")
    {
        return (0, 0, lower);
    }

    // Linux USB/ACM devices
    if lower.starts_with("/dev/ttyusb") || lower.starts_with("/dev/ttyacm") {
        let trailing_num = lower
            .trim_start_matches("/dev/ttyusb")
            .trim_start_matches("/dev/ttyacm")
            .parse::<u32>()
            .unwrap_or(0);
        return (0, trailing_num, lower);
    }

    // Other macOS /dev/cu.* callout devices
    if lower.starts_with("/dev/cu.") {
        return (1, 0, lower);
    }

    // Other Linux UARTs
    if lower.starts_with("/dev/ttyama") || lower.starts_with("/dev/ttys") {
        return (2, 0, lower);
    }

    // macOS /dev/tty.* dial-in devices (deprioritized below /dev/cu.*)
    if lower.starts_with("/dev/tty.") {
        return (3, 0, lower);
    }

    (2, 0, lower)
}

/// Trait abstracting hardware `serialport::SerialPort` and virtual/mock devices.
pub trait SerialEndpoint: Send {
    fn read_bytes(&mut self, buf: &mut [u8]) -> io::Result<usize>;
    fn write_bytes(&mut self, buf: &[u8]) -> io::Result<()>;
    fn set_dtr(&mut self, level: bool) -> Result<(), String>;
    fn set_rts(&mut self, level: bool) -> Result<(), String>;
    fn send_break(&mut self) -> Result<(), String>;
    fn read_modem_lines(&mut self) -> ModemLines;
}

struct HardwareEndpoint {
    port: Box<dyn SerialPort>,
}

impl SerialEndpoint for HardwareEndpoint {
    fn read_bytes(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.port.read(buf)
    }

    fn write_bytes(&mut self, buf: &[u8]) -> io::Result<()> {
        self.port.write_all(buf)?;
        let _ = self.port.flush();
        Ok(())
    }

    fn set_dtr(&mut self, level: bool) -> Result<(), String> {
        self.port
            .write_data_terminal_ready(level)
            .map_err(|e| format!("Failed to set DTR: {e}"))
    }

    fn set_rts(&mut self, level: bool) -> Result<(), String> {
        self.port
            .write_request_to_send(level)
            .map_err(|e| format!("Failed to set RTS: {e}"))
    }

    fn send_break(&mut self) -> Result<(), String> {
        self.port
            .set_break()
            .map_err(|e| format!("Break not supported: {e}"))?;
        thread::sleep(Duration::from_millis(50));
        self.port
            .clear_break()
            .map_err(|e| format!("Failed to clear break: {e}"))
    }

    fn read_modem_lines(&mut self) -> ModemLines {
        ModemLines {
            cts: self.port.read_clear_to_send().unwrap_or(false),
            dsr: self.port.read_data_set_ready().unwrap_or(false),
            cd: self.port.read_carrier_detect().unwrap_or(false),
            ri: self.port.read_ring_indicator().unwrap_or(false),
        }
    }
}

/// Built-in deterministic loopback UART simulator for testing and demos without hardware.
#[derive(Default)]
pub struct VirtualLoopbackEndpoint {
    rx_queue: VecDeque<u8>,
    line_accumulator: Vec<u8>,
    dtr: bool,
    rts: bool,
}

impl VirtualLoopbackEndpoint {
    pub fn new(dtr: bool, rts: bool) -> Self {
        Self {
            rx_queue: VecDeque::new(),
            line_accumulator: Vec::new(),
            dtr,
            rts,
        }
    }

    fn process_written_bytes(&mut self, data: &[u8]) {
        // Fast path: single-write complete ASCII command frame (e.g. Direct Mode "AT\r\n")
        if self.line_accumulator.is_empty()
            && data.ends_with(b"\n")
            && let Ok(s) = std::str::from_utf8(data)
            && let Some(resp) = Self::match_virtual_command(s.trim())
        {
            self.rx_queue.extend(resp);
            return;
        }

        // Character-by-character path: supports interactive Terminal Mode typing + binary loopback
        for &b in data {
            match b {
                0x08 | 0x7f => {
                    self.line_accumulator.pop();
                    self.rx_queue.extend(b"\x08 \x08");
                }
                b'\r' => {
                    self.rx_queue.push_back(b'\r');
                }
                b'\n' => {
                    self.rx_queue.push_back(b'\n');
                    if let Ok(s) = std::str::from_utf8(&self.line_accumulator) {
                        let trimmed = s.trim();
                        if let Some(resp) = Self::match_virtual_command(trimmed) {
                            self.rx_queue.extend(resp);
                        }
                    }
                    self.line_accumulator.clear();
                }
                byte => {
                    self.rx_queue.push_back(byte);
                    if byte.is_ascii_graphic() || byte == b' ' {
                        if self.line_accumulator.len() < 256 {
                            self.line_accumulator.push(byte);
                        }
                    } else {
                        self.line_accumulator.clear();
                    }
                }
            }
        }
    }

    fn match_virtual_command(trimmed: &str) -> Option<&'static [u8]> {
        if trimmed.eq_ignore_ascii_case("AT") {
            Some(b"OK\r\n")
        } else if trimmed.eq_ignore_ascii_case("AT+GMR") {
            Some(b"GPUI-SERIAL VIRTUAL UART v0.1.0\r\nOK\r\n")
        } else if trimmed.eq_ignore_ascii_case("PING") {
            Some(b"PONG\r\n")
        } else if trimmed.eq_ignore_ascii_case("HELP") {
            Some(b"Commands: AT, AT+GMR, PING, HELP\r\n")
        } else {
            None
        }
    }
}

impl SerialEndpoint for VirtualLoopbackEndpoint {
    fn read_bytes(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.rx_queue.is_empty() {
            thread::sleep(IO_POLL_TIMEOUT);
            return Err(io::Error::new(io::ErrorKind::TimedOut, "virtual idle"));
        }
        let count = buf.len().min(self.rx_queue.len());
        for slot in &mut buf[..count] {
            *slot = self.rx_queue.pop_front().expect("non-empty queue");
        }
        Ok(count)
    }

    fn write_bytes(&mut self, buf: &[u8]) -> io::Result<()> {
        self.process_written_bytes(buf);
        Ok(())
    }

    fn set_dtr(&mut self, level: bool) -> Result<(), String> {
        self.dtr = level;
        Ok(())
    }

    fn set_rts(&mut self, level: bool) -> Result<(), String> {
        self.rts = level;
        Ok(())
    }

    fn send_break(&mut self) -> Result<(), String> {
        self.rx_queue.extend(b"[BREAK]\r\n");
        Ok(())
    }

    fn read_modem_lines(&mut self) -> ModemLines {
        // Loopback wires DTR -> DSR and RTS -> CTS so signal indicators can be verified live.
        ModemLines {
            cts: self.rts,
            dsr: self.dtr,
            cd: self.dtr && self.rts,
            ri: false,
        }
    }
}

struct ActiveFileTransfer {
    file_name: String,
    data: Vec<u8>,
    offset: usize,
    chunk_size: usize,
    chunk_delay: Duration,
    next_send_at: Instant,
}

/// Handle controlling a running serial session worker thread.
pub struct SerialSession {
    cmd_tx: Sender<IoCommand>,
    shutdown: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
}

impl SerialSession {
    /// Spawns a non-blocking background serial session for `config`, streaming [`IoEvent`]s to `event_rx`.
    pub fn spawn(config: SerialConfig) -> (Self, async_channel::Receiver<IoEvent>) {
        let (cmd_tx, cmd_rx) = mpsc::channel::<IoCommand>();
        let (event_tx, event_rx) = async_channel::bounded::<IoEvent>(2048);
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_flag = Arc::clone(&shutdown);

        let handle = thread::Builder::new()
            .name("gpui-serial-io".to_string())
            .spawn(move || {
                run_worker(config, cmd_rx, event_tx, shutdown_flag);
            })
            .expect("failed to spawn serial I/O worker thread");

        (
            Self {
                cmd_tx,
                shutdown,
                join_handle: Some(handle),
            },
            event_rx,
        )
    }

    /// Spawns a session over a custom [`SerialEndpoint`] (used for deterministic unit/integration tests).
    pub fn spawn_with_endpoint(
        port_name: impl Into<String>,
        dtr: bool,
        rts: bool,
        endpoint: Box<dyn SerialEndpoint>,
    ) -> (Self, async_channel::Receiver<IoEvent>) {
        let (cmd_tx, cmd_rx) = mpsc::channel::<IoCommand>();
        let (event_tx, event_rx) = async_channel::bounded::<IoEvent>(2048);
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_flag = Arc::clone(&shutdown);
        let port_name = port_name.into();

        let handle = thread::Builder::new()
            .name("gpui-serial-mock-io".to_string())
            .spawn(move || {
                let _ = event_tx.send_blocking(IoEvent::Connected {
                    port_name: port_name.clone(),
                    dtr,
                    rts,
                });
                io_loop(port_name, endpoint, cmd_rx, event_tx, shutdown_flag);
            })
            .expect("failed to spawn mock serial I/O thread");

        (
            Self {
                cmd_tx,
                shutdown,
                join_handle: Some(handle),
            },
            event_rx,
        )
    }

    pub fn send_command(&self, cmd: IoCommand) -> bool {
        self.cmd_tx.send(cmd).is_ok()
    }

    pub fn close(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.send(IoCommand::Close);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SerialSession {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.send(IoCommand::Close);
        // Detach instead of blocking UI frame if dropped asynchronously; thread exits within <=12ms.
    }
}

fn open_endpoint(config: &SerialConfig) -> Result<Box<dyn SerialEndpoint>, String> {
    let port_name = config.port_name.trim();
    if port_name.is_empty() {
        return Err("No serial port selected.".to_string());
    }

    if port_name == VIRTUAL_LOOPBACK_PORT {
        return Ok(Box::new(VirtualLoopbackEndpoint::new(
            config.dtr_on_open,
            config.rts_on_open,
        )));
    }

    let builder = serialport::new(port_name, config.baud_rate)
        .data_bits(config.data_bits.to_serialport())
        .stop_bits(config.stop_bits.to_serialport())
        .parity(config.parity.to_serialport())
        .flow_control(config.flow_control.to_serialport())
        .timeout(IO_POLL_TIMEOUT);

    let mut port = match builder.open() {
        Ok(port) => port,
        #[cfg(target_os = "macos")]
        Err(primary_err) => {
            // macOS pseudo-terminals (/dev/ttys* from socat, QEMU, or TTYPort::pair) reject
            // Apple's IOSSIOSPEED ioctl with ENOTTY unless opened with baud_rate = 0.
            serialport::new(port_name, 0)
                .data_bits(config.data_bits.to_serialport())
                .stop_bits(config.stop_bits.to_serialport())
                .parity(config.parity.to_serialport())
                .flow_control(config.flow_control.to_serialport())
                .timeout(IO_POLL_TIMEOUT)
                .open_native()
                .map(|mut tty| {
                    let _ = tty.set_exclusive(false);
                    Box::new(tty) as Box<dyn SerialPort>
                })
                .map_err(|_| format!("Failed to open {port_name}: {primary_err}"))?
        }
        #[cfg(not(target_os = "macos"))]
        Err(err) => return Err(format!("Failed to open {port_name}: {err}")),
    };

    let _ = port.write_data_terminal_ready(config.dtr_on_open);
    let _ = port.write_request_to_send(config.rts_on_open);

    Ok(Box::new(HardwareEndpoint { port }))
}

fn run_worker(
    config: SerialConfig,
    cmd_rx: Receiver<IoCommand>,
    event_tx: async_channel::Sender<IoEvent>,
    shutdown: Arc<AtomicBool>,
) {
    let port_name = config.port_name.clone();
    let mut endpoint = match open_endpoint(&config) {
        Ok(ep) => ep,
        Err(error) => {
            let _ = event_tx.send_blocking(IoEvent::OpenFailed { port_name, error });
            return;
        }
    };

    let initial_lines = endpoint.read_modem_lines();
    let _ = event_tx.send_blocking(IoEvent::Connected {
        port_name: port_name.clone(),
        dtr: config.dtr_on_open,
        rts: config.rts_on_open,
    });
    let _ = event_tx.send_blocking(IoEvent::ModemStatus(initial_lines));

    io_loop(port_name, endpoint, cmd_rx, event_tx, shutdown);
}

fn io_loop(
    port_name: String,
    mut endpoint: Box<dyn SerialEndpoint>,
    cmd_rx: Receiver<IoCommand>,
    event_tx: async_channel::Sender<IoEvent>,
    shutdown: Arc<AtomicBool>,
) {
    let mut read_buf = [0u8; 4096];
    let mut last_modem = endpoint.read_modem_lines();
    let mut last_modem_check = Instant::now();
    let mut file_tx: Option<ActiveFileTransfer> = None;

    while !shutdown.load(Ordering::Relaxed) {
        // 1. Drain pending UI commands first for low-latency TX and pin control.
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                IoCommand::Write { bytes, note } => {
                    if bytes.is_empty() {
                        continue;
                    }
                    match endpoint.write_bytes(&bytes) {
                        Ok(()) => {
                            let _ = event_tx.send_blocking(IoEvent::Tx {
                                bytes,
                                timestamp: Local::now(),
                                note,
                            });
                        }
                        Err(e) => {
                            let _ = event_tx.send_blocking(IoEvent::Disconnected {
                                port_name,
                                reason: Some(format!("Write error: {e}")),
                                unexpected: true,
                            });
                            return;
                        }
                    }
                }
                IoCommand::SendFile {
                    file_name,
                    data,
                    chunk_size,
                    chunk_delay_ms,
                } => {
                    if data.is_empty() {
                        let _ = event_tx.send_blocking(IoEvent::Warning(format!(
                            "File '{file_name}' is empty (0 bytes)."
                        )));
                        continue;
                    }
                    file_tx = Some(ActiveFileTransfer {
                        file_name,
                        data,
                        offset: 0,
                        chunk_size: chunk_size.clamp(16, 16_384),
                        chunk_delay: Duration::from_millis(chunk_delay_ms),
                        next_send_at: Instant::now(),
                    });
                }
                IoCommand::CancelFile => {
                    if let Some(active) = file_tx.take() {
                        let _ = event_tx.send_blocking(IoEvent::FileDone {
                            file_name: active.file_name,
                            total_bytes: active.offset,
                            cancelled: true,
                        });
                    }
                }
                IoCommand::SetDtr(level) => {
                    if let Err(err) = endpoint.set_dtr(level) {
                        let _ = event_tx.send_blocking(IoEvent::Warning(err));
                    }
                }
                IoCommand::SetRts(level) => {
                    if let Err(err) = endpoint.set_rts(level) {
                        let _ = event_tx.send_blocking(IoEvent::Warning(err));
                    }
                }
                IoCommand::SendBreak => {
                    if let Err(err) = endpoint.send_break() {
                        let _ = event_tx.send_blocking(IoEvent::Warning(err));
                    } else {
                        let _ = event_tx.send_blocking(IoEvent::Tx {
                            bytes: Vec::new(),
                            timestamp: Local::now(),
                            note: Some("UART BREAK (50 ms)".to_string()),
                        });
                    }
                }
                IoCommand::Close => {
                    let _ = event_tx.send_blocking(IoEvent::Disconnected {
                        port_name,
                        reason: None,
                        unexpected: false,
                    });
                    return;
                }
            }
        }

        // 2. Advance active chunked file transmission if due.
        let now = Instant::now();
        if let Some(active) = &mut file_tx
            && now >= active.next_send_at
        {
            let end = (active.offset + active.chunk_size).min(active.data.len());
            let chunk = &active.data[active.offset..end];
            match endpoint.write_bytes(chunk) {
                Ok(()) => {
                    active.offset = end;
                    active.next_send_at = Instant::now() + active.chunk_delay;
                    let total = active.data.len();
                    let sent = active.offset;
                    let _ = event_tx.send_blocking(IoEvent::Tx {
                        bytes: chunk.to_vec(),
                        timestamp: Local::now(),
                        note: Some(format!("File {} ({sent}/{total} B)", active.file_name)),
                    });
                    let _ = event_tx.send_blocking(IoEvent::FileProgress {
                        file_name: active.file_name.clone(),
                        sent_bytes: sent,
                        total_bytes: total,
                    });
                    if sent >= total {
                        let done = file_tx.take().expect("active file tx");
                        let _ = event_tx.send_blocking(IoEvent::FileDone {
                            file_name: done.file_name,
                            total_bytes: total,
                            cancelled: false,
                        });
                    }
                }
                Err(e) => {
                    let _ = event_tx.send_blocking(IoEvent::Disconnected {
                        port_name,
                        reason: Some(format!("File write error: {e}")),
                        unexpected: true,
                    });
                    return;
                }
            }
        }

        // 3. Poll incoming RX bytes with short timeout so commands remain responsive.
        match endpoint.read_bytes(&mut read_buf) {
            Ok(n) if n > 0 => {
                if event_tx
                    .send_blocking(IoEvent::Rx {
                        bytes: read_buf[..n].to_vec(),
                        timestamp: Local::now(),
                    })
                    .is_err()
                {
                    return;
                }
            }
            Ok(_) => {
                // EOF (0 bytes read without timeout) commonly signals USB serial unplug on Unix.
                if port_name != VIRTUAL_LOOPBACK_PORT && !port_still_present(&port_name) {
                    let _ = event_tx.send_blocking(IoEvent::Disconnected {
                        port_name,
                        reason: Some("Device disconnected".to_string()),
                        unexpected: true,
                    });
                    return;
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(err) => {
                let _ = event_tx.send_blocking(IoEvent::Disconnected {
                    port_name,
                    reason: Some(format!("Read error: {err}")),
                    unexpected: true,
                });
                return;
            }
        }

        // 4. Periodically sample modem status lines (CTS, DSR, CD, RI).
        if last_modem_check.elapsed() >= MODEM_POLL_INTERVAL {
            last_modem_check = Instant::now();
            let current = endpoint.read_modem_lines();
            if current != last_modem {
                last_modem = current;
                let _ = event_tx.send_blocking(IoEvent::ModemStatus(current));
            }
        }
    }

    let _ = event_tx.send_blocking(IoEvent::Disconnected {
        port_name,
        reason: None,
        unexpected: false,
    });
}

fn port_still_present(port_name: &str) -> bool {
    if port_name == VIRTUAL_LOOPBACK_PORT {
        return true;
    }
    #[cfg(unix)]
    {
        if port_name.starts_with('/') && !std::path::Path::new(port_name).exists() {
            return false;
        }
    }
    serialport::available_ports()
        .map(|ports| ports.iter().any(|p| p.port_name == port_name))
        .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_port_sorting_works_across_macos_linux_windows() {
        let mut names = vec![
            "loopback://virtual",
            "COM10",
            "COM2",
            "COM1",
            "/dev/tty.usbserial-1410",
            "/dev/cu.Bluetooth-Incoming-Port",
            "/dev/cu.usbserial-1410",
            "/dev/ttyUSB2",
            "/dev/ttyUSB0",
        ];
        names.sort_by_key(|n| port_sort_key(n));

        assert_eq!(names[0], "/dev/cu.usbserial-1410");
        // COM1 < COM2 < COM10
        let com1 = names.iter().position(|&n| n == "COM1").unwrap();
        let com2 = names.iter().position(|&n| n == "COM2").unwrap();
        let com10 = names.iter().position(|&n| n == "COM10").unwrap();
        assert!(com1 < com2 && com2 < com10);

        // /dev/cu.* comes before /dev/tty.* on macOS
        let cu = names
            .iter()
            .position(|&n| n == "/dev/cu.usbserial-1410")
            .unwrap();
        let tty = names
            .iter()
            .position(|&n| n == "/dev/tty.usbserial-1410")
            .unwrap();
        assert!(cu < tty);

        // Virtual loopback is always last
        assert_eq!(*names.last().unwrap(), VIRTUAL_LOOPBACK_PORT);
    }

    #[test]
    fn virtual_loopback_session_handles_at_echo_pins_and_file_stream() {
        let cfg = SerialConfig {
            port_name: VIRTUAL_LOOPBACK_PORT.to_string(),
            dtr_on_open: true,
            rts_on_open: false,
            ..Default::default()
        };

        let (mut session, rx) = SerialSession::spawn(cfg);

        // Should receive Connected & initial ModemStatus
        let ev1 = rx.recv_blocking().unwrap();
        assert!(matches!(
            ev1,
            IoEvent::Connected {
                dtr: true,
                rts: false,
                ..
            }
        ));
        let ev2 = rx.recv_blocking().unwrap();
        assert!(matches!(
            ev2,
            IoEvent::ModemStatus(ModemLines {
                cts: false,
                dsr: true,
                ..
            })
        ));

        // Send AT command -> should get Tx then Rx "OK\r\n"
        assert!(session.send_command(IoCommand::Write {
            bytes: b"AT\r\n".to_vec(),
            note: None,
        }));

        let mut got_ok = false;
        for _ in 0..5 {
            if let Ok(IoEvent::Rx { bytes, .. }) = rx.recv_blocking()
                && bytes == b"OK\r\n"
            {
                got_ok = true;
                break;
            }
        }
        assert!(got_ok, "expected OK\\r\\n response from virtual UART");

        // Send binary Modbus packet -> echoed intact
        let modbus = vec![0x01, 0x03, 0x00, 0x00, 0x00, 0x02, 0xC4, 0x0B];
        session.send_command(IoCommand::Write {
            bytes: modbus.clone(),
            note: None,
        });
        let mut echoed = Vec::new();
        for _ in 0..5 {
            if let Ok(IoEvent::Rx { bytes, .. }) = rx.recv_blocking() {
                echoed.extend_from_slice(&bytes);
                if echoed == modbus {
                    break;
                }
            }
        }
        assert_eq!(echoed, modbus);

        session.close();
    }
}
