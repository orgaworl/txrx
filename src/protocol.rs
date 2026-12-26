//! Data encoding, hex parsing, line endings, and checksum/CRC calculations.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Display format for the receive/transmit terminal view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DisplayMode {
    #[default]
    Ascii,
    Hex,
    Mixed,
}

impl DisplayMode {
    pub const ALL: [Self; 3] = [Self::Ascii, Self::Hex, Self::Mixed];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ascii => "ASCII",
            Self::Hex => "HEX",
            Self::Mixed => "HEX+ASCII",
        }
    }
}

/// Input encoding mode for outgoing payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TxMode {
    #[default]
    Ascii,
    Hex,
}

impl TxMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ascii => "ASCII",
            Self::Hex => "HEX",
        }
    }
}

/// Line ending appended to outgoing ASCII payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LineEnding {
    None,
    Lf,
    Cr,
    #[default]
    CrLf,
}

impl LineEnding {
    pub const ALL: [Self; 4] = [Self::None, Self::Lf, Self::Cr, Self::CrLf];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Lf => "LF (\\n)",
            Self::Cr => "CR (\\r)",
            Self::CrLf => "CRLF (\\r\\n)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Lf => "LF",
            Self::Cr => "CR",
            Self::CrLf => "CRLF",
        }
    }

    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::None => b"",
            Self::Lf => b"\n",
            Self::Cr => b"\r",
            Self::CrLf => b"\r\n",
        }
    }
}

/// Optional checksum or CRC appended to outgoing frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ChecksumAlgo {
    #[default]
    None,
    Sum8,
    Xor8,
    Lrc8,
    Crc8,
    Crc16Modbus,
    Crc16Ccitt,
    Crc32,
}

impl ChecksumAlgo {
    pub const ALL: [Self; 8] = [
        Self::None,
        Self::Sum8,
        Self::Xor8,
        Self::Lrc8,
        Self::Crc8,
        Self::Crc16Modbus,
        Self::Crc16Ccitt,
        Self::Crc32,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "No CRC",
            Self::Sum8 => "SUM-8",
            Self::Xor8 => "XOR-8 (BCC)",
            Self::Lrc8 => "LRC-8",
            Self::Crc8 => "CRC-8",
            Self::Crc16Modbus => "CRC-16/MODBUS (LE)",
            Self::Crc16Ccitt => "CRC-16/CCITT (BE)",
            Self::Crc32 => "CRC-32 (LE)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::None => "No CRC",
            Self::Sum8 => "SUM-8",
            Self::Xor8 => "XOR-8",
            Self::Lrc8 => "LRC-8",
            Self::Crc8 => "CRC-8",
            Self::Crc16Modbus => "CRC16-MODBUS",
            Self::Crc16Ccitt => "CRC16-CCITT",
            Self::Crc32 => "CRC-32",
        }
    }

    pub fn compute(self, data: &[u8]) -> Vec<u8> {
        match self {
            Self::None => Vec::new(),
            Self::Sum8 => {
                let sum = data.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
                vec![sum]
            }
            Self::Xor8 => {
                let xor = data.iter().fold(0u8, |acc, &b| acc ^ b);
                vec![xor]
            }
            Self::Lrc8 => {
                let sum = data.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
                vec![(!sum).wrapping_add(1)]
            }
            Self::Crc8 => {
                let mut crc = 0u8;
                for &byte in data {
                    crc ^= byte;
                    for _ in 0..8 {
                        if (crc & 0x80) != 0 {
                            crc = (crc << 1) ^ 0x07;
                        } else {
                            crc <<= 1;
                        }
                    }
                }
                vec![crc]
            }
            Self::Crc16Modbus => {
                let mut crc = 0xFFFFu16;
                for &byte in data {
                    crc ^= u16::from(byte);
                    for _ in 0..8 {
                        if (crc & 0x0001) != 0 {
                            crc = (crc >> 1) ^ 0xA001;
                        } else {
                            crc >>= 1;
                        }
                    }
                }
                crc.to_le_bytes().to_vec()
            }
            Self::Crc16Ccitt => {
                let mut crc = 0xFFFFu16;
                for &byte in data {
                    crc ^= u16::from(byte) << 8;
                    for _ in 0..8 {
                        if (crc & 0x8000) != 0 {
                            crc = (crc << 1) ^ 0x1021;
                        } else {
                            crc <<= 1;
                        }
                    }
                }
                crc.to_be_bytes().to_vec()
            }
            Self::Crc32 => {
                let mut crc = 0xFFFF_FFFFu32;
                for &byte in data {
                    crc ^= u32::from(byte);
                    for _ in 0..8 {
                        if (crc & 1) != 0 {
                            crc = (crc >> 1) ^ 0xEDB8_8320;
                        } else {
                            crc >>= 1;
                        }
                    }
                }
                (!crc).to_le_bytes().to_vec()
            }
        }
    }
}

/// Error returned when a user TX payload cannot be encoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayloadParseError(pub String);

impl fmt::Display for PayloadParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PayloadParseError {}

/// Parses flexible hexadecimal input such as `"AA 55 01"`, `"0xAA, 0x55"`, or `"aa5501"`.
pub fn parse_hex_input(input: &str) -> Result<Vec<u8>, PayloadParseError> {
    let mut cleaned = String::with_capacity(input.len());
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut idx = 0;

    while idx < chars.len() {
        let (byte_pos, ch) = chars[idx];
        if ch.is_whitespace() || matches!(ch, ',' | ';' | ':' | '-' | '_') {
            if !cleaned.len().is_multiple_of(2) {
                return Err(PayloadParseError(format!(
                    "Incomplete hex byte before separator at index {byte_pos}"
                )));
            }
            idx += 1;
            continue;
        }

        // Strip optional 0x / 0X prefix at a byte boundary.
        if ch == '0'
            && idx + 1 < chars.len()
            && matches!(chars[idx + 1].1, 'x' | 'X')
            && cleaned.len().is_multiple_of(2)
        {
            idx += 2;
            if idx >= chars.len() || !chars[idx].1.is_ascii_hexdigit() {
                return Err(PayloadParseError(format!(
                    "Expected hex digits after '0x' prefix at index {byte_pos}"
                )));
            }
            continue;
        }

        if ch.is_ascii_hexdigit() {
            cleaned.push(ch);
            idx += 1;
        } else {
            return Err(PayloadParseError(format!(
                "Invalid hex character '{ch}' at index {byte_pos}"
            )));
        }
    }

    if !cleaned.len().is_multiple_of(2) {
        return Err(PayloadParseError(format!(
            "Odd number of hex digits ({}); each byte requires 2 digits",
            cleaned.len()
        )));
    }

    let mut out = Vec::with_capacity(cleaned.len() / 2);
    let raw = cleaned.as_bytes();
    for pair in raw.chunks_exact(2) {
        let text = std::str::from_utf8(pair).expect("validated ASCII hex digits");
        let byte = u8::from_str_radix(text, 16).expect("validated hex pair");
        out.push(byte);
    }
    Ok(out)
}

/// Expands C-style escape sequences (`\n`, `\r`, `\t`, `\0`, `\\`, `\xHH`) in ASCII mode.
pub fn expand_ascii_escapes(input: &str) -> Result<Vec<u8>, PayloadParseError> {
    let mut out = Vec::with_capacity(input.len());
    let mut chars = input.char_indices().peekable();

    while let Some((pos, ch)) = chars.next() {
        if ch != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            continue;
        }

        let Some((_, esc)) = chars.next() else {
            return Err(PayloadParseError(format!(
                "Trailing backslash at end of input (index {pos})"
            )));
        };

        match esc {
            'n' => out.push(b'\n'),
            'r' => out.push(b'\r'),
            't' => out.push(b'\t'),
            '0' => out.push(0),
            '\\' => out.push(b'\\'),
            '"' => out.push(b'"'),
            '\'' => out.push(b'\''),
            'x' => {
                let hi = chars.next().map(|(_, c)| c);
                let lo = chars.next().map(|(_, c)| c);
                match (hi, lo) {
                    (Some(h), Some(l)) if h.is_ascii_hexdigit() && l.is_ascii_hexdigit() => {
                        let hex = [h as u8, l as u8];
                        let s = std::str::from_utf8(&hex).expect("ascii hex");
                        out.push(u8::from_str_radix(s, 16).expect("ascii hex"));
                    }
                    _ => {
                        return Err(PayloadParseError(format!(
                            "Invalid \\xHH escape sequence at index {pos}"
                        )));
                    }
                }
            }
            other => {
                return Err(PayloadParseError(format!(
                    "Unknown escape '\\{other}' at index {pos}"
                )));
            }
        }
    }

    Ok(out)
}

/// Builds the complete outgoing byte buffer from user input and transmit options.
///
/// In `Hex` mode, `line_ending` is intentionally not appended so binary frames
/// (e.g. Modbus RTU) remain exact. In `Ascii` mode, any configured checksum is
/// calculated over the payload before appending `line_ending`.
pub fn build_tx_payload(
    input: &str,
    mode: TxMode,
    line_ending: LineEnding,
    checksum: ChecksumAlgo,
    unescape_ascii: bool,
) -> Result<Vec<u8>, PayloadParseError> {
    let mut bytes = match mode {
        TxMode::Hex => parse_hex_input(input)?,
        TxMode::Ascii => {
            if unescape_ascii {
                expand_ascii_escapes(input)?
            } else {
                input.as_bytes().to_vec()
            }
        }
    };

    if checksum != ChecksumAlgo::None {
        let crc = checksum.compute(&bytes);
        bytes.extend_from_slice(&crc);
    }

    if mode == TxMode::Ascii {
        bytes.extend_from_slice(line_ending.bytes());
    }

    Ok(bytes)
}

/// Formats a byte slice as space-separated uppercase hexadecimal bytes.
pub fn format_hex_upper(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    const LUT: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 3 - 1);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push(LUT[(b >> 4) as usize] as char);
        out.push(LUT[(b & 0x0F) as usize] as char);
    }
    out
}

/// Formats a byte slice into a single-line human-readable UTF-8/ASCII representation.
///
/// Valid printable UTF-8 text is preserved intact. Control characters (`\r`, `\n`, `\t`)
/// are rendered cleanly or stripped when trailing, and non-UTF8 bytes are rendered as `·`
/// or `\xHH` without ever panicking on multi-byte boundaries.
pub fn format_ascii_clean(bytes: &[u8], show_control_tokens: bool) -> String {
    // Strip a single trailing \r\n or \n for clean single-row display unless tokens are requested.
    let trimmed = if show_control_tokens {
        bytes
    } else if let Some(stripped) = bytes.strip_suffix(b"\r\n") {
        stripped
    } else if let Some(stripped) = bytes.strip_suffix(b"\n") {
        stripped
    } else if let Some(stripped) = bytes.strip_suffix(b"\r") {
        stripped
    } else {
        bytes
    };

    let mut out = String::with_capacity(trimmed.len());
    let mut slice = trimmed;

    while !slice.is_empty() {
        match std::str::from_utf8(slice) {
            Ok(valid) => {
                append_printable_str(&mut out, valid, show_control_tokens);
                break;
            }
            Err(err) => {
                let valid_up_to = err.valid_up_to();
                if valid_up_to > 0 {
                    let valid =
                        std::str::from_utf8(&slice[..valid_up_to]).expect("valid utf8 prefix");
                    append_printable_str(&mut out, valid, show_control_tokens);
                }
                let invalid_len = err.error_len().unwrap_or(1);
                for &bad in &slice[valid_up_to..valid_up_to + invalid_len] {
                    if show_control_tokens {
                        out.push_str(&format!("\\x{bad:02X}"));
                    } else {
                        out.push('·');
                    }
                }
                slice = &slice[valid_up_to + invalid_len..];
            }
        }
    }

    out
}

fn append_printable_str(out: &mut String, text: &str, show_control_tokens: bool) {
    for ch in text.chars() {
        match ch {
            '\r' => {
                if show_control_tokens {
                    out.push('␍');
                }
            }
            '\n' => {
                if show_control_tokens {
                    out.push('␊');
                } else {
                    out.push('↵');
                }
            }
            '\t' => {
                if show_control_tokens {
                    out.push('␉');
                } else {
                    out.push_str("    ");
                }
            }
            '\0' => {
                if show_control_tokens {
                    out.push('␀');
                } else {
                    out.push('·');
                }
            }
            c if c.is_control() => {
                if show_control_tokens {
                    out.push_str(&format!("\\x{:02X}", c as u32));
                } else {
                    out.push('·');
                }
            }
            c => out.push(c),
        }
    }
}

/// Formats bytes according to the active [`DisplayMode`].
pub fn format_bytes(bytes: &[u8], mode: DisplayMode, show_control_tokens: bool) -> String {
    match mode {
        DisplayMode::Ascii => format_ascii_clean(bytes, show_control_tokens),
        DisplayMode::Hex => format_hex_upper(bytes),
        DisplayMode::Mixed => {
            let hex = format_hex_upper(bytes);
            let ascii = format_ascii_clean(bytes, show_control_tokens);
            format!("{hex}  |  {ascii}")
        }
    }
}

/// Formats a byte counter into compact human-readable form (e.g., `1.42 KB/s`).
pub fn format_rate(bytes_per_sec: f64) -> String {
    if bytes_per_sec < 1024.0 {
        format!("{bytes_per_sec:.0} B/s")
    } else if bytes_per_sec < 1024.0 * 1024.0 {
        format!("{:.1} KB/s", bytes_per_sec / 1024.0)
    } else {
        format!("{:.2} MB/s", bytes_per_sec / (1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flexible_hex_formats() {
        assert_eq!(parse_hex_input("").unwrap(), Vec::<u8>::new());
        assert_eq!(
            parse_hex_input("AA 55 01 ff").unwrap(),
            vec![0xAA, 0x55, 0x01, 0xFF]
        );
        assert_eq!(
            parse_hex_input("aa5501ff").unwrap(),
            vec![0xAA, 0x55, 0x01, 0xFF]
        );
        assert_eq!(
            parse_hex_input("0x01, 0x03, 0x00, 0x00, 0x00, 0x02").unwrap(),
            vec![0x01, 0x03, 0x00, 0x00, 0x00, 0x02]
        );
    }

    #[test]
    fn rejects_malformed_hex_safely() {
        assert!(parse_hex_input("AAB").is_err());
        assert!(parse_hex_input("AA 5 01").is_err());
        assert!(parse_hex_input("AA GG").is_err());
        assert!(parse_hex_input("0x").is_err());
        assert!(parse_hex_input("A0x12").is_err());
    }

    #[test]
    fn computes_standard_checksums_and_modbus_crc16() {
        // Standard Modbus RTU Read Holding Registers: 01 03 00 00 00 02 -> CRC16 LE = C4 0B
        let payload = [0x01, 0x03, 0x00, 0x00, 0x00, 0x02];
        assert_eq!(
            ChecksumAlgo::Crc16Modbus.compute(&payload),
            vec![0xC4, 0x0B]
        );

        // Standard "123456789" test vectors:
        let test_vec = b"123456789";
        // CRC-16/CCITT-FALSE = 0x29B1 (BE: 29 B1)
        assert_eq!(ChecksumAlgo::Crc16Ccitt.compute(test_vec), vec![0x29, 0xB1]);
        // CRC-32 = 0xCBF43926 (LE: 26 39 F4 CB)
        assert_eq!(
            ChecksumAlgo::Crc32.compute(test_vec),
            vec![0x26, 0x39, 0xF4, 0xCB]
        );
        // CRC-8/ATM = 0xF4
        assert_eq!(ChecksumAlgo::Crc8.compute(test_vec), vec![0xF4]);
        // Sum8 & Xor8 & Lrc8
        assert_eq!(ChecksumAlgo::Sum8.compute(&[0x10, 0x20, 0x30]), vec![0x60]);
        assert_eq!(ChecksumAlgo::Xor8.compute(&[0xAA, 0x55, 0x0F]), vec![0xF0]);
        assert_eq!(
            ChecksumAlgo::Lrc8.compute(&[0x01, 0x03, 0x00, 0x00, 0x00, 0x02]),
            vec![0xFA]
        );
    }

    #[test]
    fn hex_mode_does_not_append_ascii_line_ending() {
        let packet = build_tx_payload(
            "01 03 00 00 00 02",
            TxMode::Hex,
            LineEnding::CrLf,
            ChecksumAlgo::Crc16Modbus,
            false,
        )
        .unwrap();
        assert_eq!(packet, vec![0x01, 0x03, 0x00, 0x00, 0x00, 0x02, 0xC4, 0x0B]);
    }

    #[test]
    fn ascii_mode_handles_escapes_and_line_endings() {
        let packet = build_tx_payload(
            "AT+RST\\x00",
            TxMode::Ascii,
            LineEnding::CrLf,
            ChecksumAlgo::None,
            true,
        )
        .unwrap();
        assert_eq!(packet, b"AT+RST\x00\r\n");
    }

    #[test]
    fn handles_arbitrary_invalid_utf8_without_panicking() {
        let mixed_bytes = [0xE2, 0x82, 0xAC, 0xFF, 0xFE, b'O', b'K', b'\r', b'\n'];
        let text = format_ascii_clean(&mixed_bytes, false);
        assert_eq!(text, "€··OK");
        let with_tokens = format_ascii_clean(&mixed_bytes, true);
        assert_eq!(with_tokens, "€\\xFF\\xFEOK␍␊");
    }
}
