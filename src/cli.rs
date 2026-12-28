//! Lightweight, zero-dependency CLI argument parser for `txrx`.

use std::path::PathBuf;

/// Parsed command-line launch options.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliOptions {
    /// Optional serial port path to pre-select and auto-connect on startup.
    pub port: Option<String>,
    /// Optional baud rate override (`50..=20_000_000`).
    pub baud: Option<u32>,
    /// Start in HEX display mode (`--hex`).
    pub hex_mode: bool,
    /// Start in Framed Log Mode (`--framed`).
    pub framed_mode: bool,
    /// Optional path for automatic live streaming disk logging (`--log <PATH>`).
    pub log_path: Option<PathBuf>,
    /// Optional smoke-test duration in milliseconds (`--smoke-test` or `TXRX_SMOKE_TEST_MS`).
    pub smoke_test_ms: Option<u64>,
    /// Print `--help` text and exit.
    pub show_help: bool,
    /// Print `--version` text and exit.
    pub show_version: bool,
}

impl CliOptions {
    /// Parses CLI options from `std::env::args()` and `TXRX_SMOKE_TEST_MS`.
    pub fn parse_env() -> Result<Self, String> {
        let mut opts = Self::parse_from(std::env::args().skip(1))?;
        if opts.smoke_test_ms.is_none() {
            opts.smoke_test_ms = std::env::var("TXRX_SMOKE_TEST_MS")
                .ok()
                .and_then(|s| s.parse::<u64>().ok());
        }
        Ok(opts)
    }

    /// Parses CLI options from an iterator of argument strings (excluding argv[0]).
    pub fn parse_from<I, S>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut opts = Self::default();
        let mut iter = args.into_iter();
        while let Some(raw) = iter.next() {
            let arg = raw.as_ref();
            match arg {
                "-h" | "--help" => {
                    opts.show_help = true;
                    return Ok(opts);
                }
                "-V" | "--version" => {
                    opts.show_version = true;
                    return Ok(opts);
                }
                "--hex" => opts.hex_mode = true,
                "--framed" => opts.framed_mode = true,
                "--smoke-test" => opts.smoke_test_ms = Some(800),
                "-b" | "--baud" => {
                    let val = iter
                        .next()
                        .ok_or_else(|| "missing value after --baud".to_string())?;
                    opts.baud = Some(parse_baud(val.as_ref())?);
                }
                "-p" | "--port" => {
                    let val = iter
                        .next()
                        .ok_or_else(|| "missing value after --port".to_string())?;
                    opts.port = Some(val.as_ref().to_string());
                }
                "-l" | "--log" => {
                    let val = iter
                        .next()
                        .ok_or_else(|| "missing value after --log".to_string())?;
                    opts.log_path = Some(PathBuf::from(val.as_ref()));
                }
                other if other.starts_with("--baud=") => {
                    opts.baud = Some(parse_baud(&other["--baud=".len()..])?);
                }
                other if other.starts_with("--port=") => {
                    opts.port = Some(other["--port=".len()..].to_string());
                }
                other if other.starts_with("--log=") => {
                    opts.log_path = Some(PathBuf::from(&other["--log=".len()..]));
                }
                // macOS Finder sometimes passes `-psn_0_...`; ignore safely.
                other if other.starts_with("-psn_") => {}
                other if other.starts_with('-') => {
                    return Err(format!("unknown option: {other}"));
                }
                positional => {
                    if opts.port.is_none() {
                        opts.port = Some(positional.to_string());
                    } else {
                        return Err(format!("unexpected positional argument: {positional}"));
                    }
                }
            }
        }
        Ok(opts)
    }

    pub fn help_text() -> String {
        format!(
            "txrx v{} — Cross-platform, GPU-accelerated serial debugging workbench\n\n\
             USAGE:\n\
               txrx [OPTIONS] [PORT]\n\n\
             ARGS:\n\
               [PORT]                  Serial device path to open and connect immediately\n\
                                       (e.g. /dev/cu.usbserial-10, COM3, loopback://virtual)\n\n\
             OPTIONS:\n\
               -b, --baud <RATE>       Baud rate (50..=20000000, default: saved config)\n\
               -p, --port <PORT>       Explicit serial port path\n\
               -l, --log <PATH>        Enable live streaming disk logging to <PATH>\n\
                   --hex               Start with HEX display enabled\n\
                   --framed            Start in Framed Log Mode\n\
               -V, --version           Print version information\n\
               -h, --help              Print help information\n",
            env!("CARGO_PKG_VERSION")
        )
    }

    pub fn version_text() -> String {
        format!("txrx {}", env!("CARGO_PKG_VERSION"))
    }
}

fn parse_baud(raw: &str) -> Result<u32, String> {
    let rate = raw
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("invalid baud rate '{raw}'"))?;
    if !(50..=20_000_000).contains(&rate) {
        return Err(format!(
            "baud rate {rate} out of supported range (50..=20000000)"
        ));
    }
    Ok(rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_positional_port_baud_flags_and_log_path() {
        let opts = CliOptions::parse_from([
            "/dev/cu.usbserial-10",
            "-b",
            "921600",
            "--hex",
            "--framed",
            "--log",
            "capture.log",
        ])
        .unwrap();
        assert_eq!(opts.port.as_deref(), Some("/dev/cu.usbserial-10"));
        assert_eq!(opts.baud, Some(921_600));
        assert!(opts.hex_mode);
        assert!(opts.framed_mode);
        assert_eq!(opts.log_path, Some(PathBuf::from("capture.log")));
    }

    #[test]
    fn parses_equals_syntax_and_rejects_invalid_baud() {
        let opts = CliOptions::parse_from(["--port=COM4", "--baud=115200", "--log=a.log"]).unwrap();
        assert_eq!(opts.port.as_deref(), Some("COM4"));
        assert_eq!(opts.baud, Some(115_200));
        assert_eq!(opts.log_path, Some(PathBuf::from("a.log")));

        assert!(CliOptions::parse_from(["-b", "10"]).is_err());
        assert!(CliOptions::parse_from(["--unknown"]).is_err());
    }
}
