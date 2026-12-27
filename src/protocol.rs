//! Data encoding, hex parsing, line endings, and checksum/CRC calculations.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Character encoding used for text decoding (RX) and text encoding (TX).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CharEncoding {
    #[default]
    Utf8,
    Gbk,
    Gb18030,
    Big5,
    ShiftJis,
    EucKr,
    Latin1,
    AsciiStrict,
    Utf16Le,
    Utf16Be,
}

impl CharEncoding {
    pub const ALL: [Self; 10] = [
        Self::Utf8,
        Self::Gbk,
        Self::Gb18030,
        Self::Big5,
        Self::ShiftJis,
        Self::EucKr,
        Self::Latin1,
        Self::AsciiStrict,
        Self::Utf16Le,
        Self::Utf16Be,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Gbk => "GBK",
            Self::Gb18030 => "GB18030",
            Self::Big5 => "Big5",
            Self::ShiftJis => "Shift_JIS",
            Self::EucKr => "EUC-KR",
            Self::Latin1 => "Latin-1",
            Self::AsciiStrict => "ASCII",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Utf8 => "Unicode (Default)",
            Self::Gbk => "Simplified Chinese",
            Self::Gb18030 => "Chinese National Std",
            Self::Big5 => "Traditional Chinese",
            Self::ShiftJis => "Japanese",
            Self::EucKr => "Korean",
            Self::Latin1 => "ISO-8859-1 Western",
            Self::AsciiStrict => "7-bit Strict",
            Self::Utf16Le => "16-bit Little-Endian",
            Self::Utf16Be => "16-bit Big-Endian",
        }
    }
}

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
    for pair in raw.as_chunks::<2>().0 {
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

/// Decodes raw bytes using the specified [`CharEncoding`] without ever panicking.
pub fn decode_bytes_with_encoding(bytes: &[u8], encoding: CharEncoding) -> String {
    match encoding {
        CharEncoding::Utf8 => {
            let mut out = String::with_capacity(bytes.len());
            let mut slice = bytes;
            while !slice.is_empty() {
                match std::str::from_utf8(slice) {
                    Ok(valid) => {
                        out.push_str(valid);
                        break;
                    }
                    Err(err) => {
                        let valid_up_to = err.valid_up_to();
                        if valid_up_to > 0 {
                            out.push_str(
                                std::str::from_utf8(&slice[..valid_up_to]).expect("valid prefix"),
                            );
                        }
                        let invalid_len = err.error_len().unwrap_or(1);
                        for _ in 0..invalid_len {
                            out.push('·');
                        }
                        slice = &slice[valid_up_to + invalid_len..];
                    }
                }
            }
            out
        }
        CharEncoding::Gbk => encoding_rs::GBK
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
        CharEncoding::Gb18030 => encoding_rs::GB18030
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
        CharEncoding::Big5 => encoding_rs::BIG5
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
        CharEncoding::ShiftJis => encoding_rs::SHIFT_JIS
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
        CharEncoding::EucKr => encoding_rs::EUC_KR
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
        CharEncoding::Latin1 => bytes.iter().map(|&b| char::from(b)).collect(),
        CharEncoding::AsciiStrict => bytes
            .iter()
            .map(|&b| if b < 0x80 { char::from(b) } else { '·' })
            .collect(),
        CharEncoding::Utf16Le => decode_utf16_bytes(bytes, true),
        CharEncoding::Utf16Be => decode_utf16_bytes(bytes, false),
    }
}

fn decode_utf16_bytes(bytes: &[u8], little_endian: bool) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    let mut out: String = char::decode_utf16(units)
        .map(|r| r.unwrap_or('·'))
        .collect();
    if !bytes.len().is_multiple_of(2) {
        out.push('·');
    }
    out
}

/// Encodes a Unicode string into wire bytes using [`CharEncoding`].
///
/// Rejects characters that cannot be represented in the target encoding rather than
/// silently emitting HTML numeric entity escapes onto the UART wire.
pub fn encode_text_with_encoding(
    text: &str,
    encoding: CharEncoding,
) -> Result<Vec<u8>, PayloadParseError> {
    match encoding {
        CharEncoding::Utf8 => Ok(text.as_bytes().to_vec()),
        CharEncoding::AsciiStrict => {
            for (idx, ch) in text.char_indices() {
                if !ch.is_ascii() {
                    return Err(PayloadParseError(format!(
                        "Non-ASCII character '{ch}' at index {idx} (switch encoding to UTF-8 or GBK)"
                    )));
                }
            }
            Ok(text.as_bytes().to_vec())
        }
        CharEncoding::Latin1 => {
            let mut out = Vec::with_capacity(text.len());
            for (idx, ch) in text.char_indices() {
                if (ch as u32) <= 0xFF {
                    out.push(ch as u8);
                } else {
                    return Err(PayloadParseError(format!(
                        "Character '{ch}' at index {idx} exceeds Latin-1 (0x00..0xFF)"
                    )));
                }
            }
            Ok(out)
        }
        CharEncoding::Utf16Le => Ok(text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()),
        CharEncoding::Utf16Be => Ok(text.encode_utf16().flat_map(|u| u.to_be_bytes()).collect()),
        CharEncoding::Gbk => encode_with_whatwg(text, encoding_rs::GBK, "GBK"),
        CharEncoding::Gb18030 => encode_with_whatwg(text, encoding_rs::GB18030, "GB18030"),
        CharEncoding::Big5 => encode_with_whatwg(text, encoding_rs::BIG5, "Big5"),
        CharEncoding::ShiftJis => encode_with_whatwg(text, encoding_rs::SHIFT_JIS, "Shift_JIS"),
        CharEncoding::EucKr => encode_with_whatwg(text, encoding_rs::EUC_KR, "EUC-KR"),
    }
}

fn encode_with_whatwg(
    text: &str,
    enc: &'static encoding_rs::Encoding,
    label: &str,
) -> Result<Vec<u8>, PayloadParseError> {
    let mut encoder = enc.new_encoder();
    let max_len = encoder
        .max_buffer_length_from_utf8_without_replacement(text.len())
        .unwrap_or(text.len().saturating_mul(4).saturating_add(16));
    let mut out = vec![0u8; max_len];
    let (result, _read, written) =
        encoder.encode_from_utf8_without_replacement(text, &mut out, true);
    match result {
        encoding_rs::EncoderResult::InputEmpty => {
            out.truncate(written);
            Ok(out)
        }
        encoding_rs::EncoderResult::Unmappable(ch) => Err(PayloadParseError(format!(
            "Character '{ch}' cannot be encoded in {label}"
        ))),
        encoding_rs::EncoderResult::OutputFull => Err(PayloadParseError(format!(
            "Encoder buffer overflow for {label}"
        ))),
    }
}

fn encode_line_ending(line_ending: LineEnding, encoding: CharEncoding) -> Vec<u8> {
    let raw = line_ending.bytes();
    match encoding {
        CharEncoding::Utf16Le => raw.iter().flat_map(|&b| [b, 0u8]).collect(),
        CharEncoding::Utf16Be => raw.iter().flat_map(|&b| [0u8, b]).collect(),
        _ => raw.to_vec(),
    }
}

/// Builds the complete outgoing byte buffer using UTF-8 (convenience wrapper).
pub fn build_tx_payload(
    input: &str,
    mode: TxMode,
    line_ending: LineEnding,
    checksum: ChecksumAlgo,
    unescape_ascii: bool,
) -> Result<Vec<u8>, PayloadParseError> {
    build_tx_payload_encoded(
        input,
        mode,
        CharEncoding::Utf8,
        line_ending,
        checksum,
        unescape_ascii,
    )
}

/// Builds the complete outgoing byte buffer using the selected [`CharEncoding`].
pub fn build_tx_payload_encoded(
    input: &str,
    mode: TxMode,
    encoding: CharEncoding,
    line_ending: LineEnding,
    checksum: ChecksumAlgo,
    unescape_ascii: bool,
) -> Result<Vec<u8>, PayloadParseError> {
    let mut bytes = match mode {
        TxMode::Hex => parse_hex_input(input)?,
        TxMode::Ascii => {
            if unescape_ascii {
                expand_ascii_escapes_encoded(input, encoding)?
            } else {
                encode_text_with_encoding(input, encoding)?
            }
        }
    };

    if checksum != ChecksumAlgo::None {
        let crc = checksum.compute(&bytes);
        bytes.extend_from_slice(&crc);
    }

    if mode == TxMode::Ascii {
        bytes.extend_from_slice(&encode_line_ending(line_ending, encoding));
    }

    Ok(bytes)
}

fn expand_ascii_escapes_encoded(
    input: &str,
    encoding: CharEncoding,
) -> Result<Vec<u8>, PayloadParseError> {
    if encoding == CharEncoding::Utf8 {
        return expand_ascii_escapes(input);
    }
    let mut out = Vec::with_capacity(input.len());
    let mut literal_chunk = String::new();
    let mut chars = input.char_indices().peekable();

    let flush_literal = |chunk: &mut String, dest: &mut Vec<u8>| -> Result<(), PayloadParseError> {
        if !chunk.is_empty() {
            let encoded = encode_text_with_encoding(chunk, encoding)?;
            dest.extend_from_slice(&encoded);
            chunk.clear();
        }
        Ok(())
    };

    while let Some((pos, ch)) = chars.next() {
        if ch != '\\' {
            literal_chunk.push(ch);
            continue;
        }
        flush_literal(&mut literal_chunk, &mut out)?;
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
    flush_literal(&mut literal_chunk, &mut out)?;
    Ok(out)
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

/// Formats a byte slice into a single-line human-readable text representation using `encoding`.
pub fn format_text_encoded(
    bytes: &[u8],
    encoding: CharEncoding,
    show_control_tokens: bool,
) -> String {
    if encoding == CharEncoding::Utf8 {
        return format_ascii_clean(bytes, show_control_tokens);
    }

    let trimmed = if show_control_tokens
        || matches!(encoding, CharEncoding::Utf16Le | CharEncoding::Utf16Be)
    {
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

    let decoded = decode_bytes_with_encoding(trimmed, encoding);
    let cleaned = if !show_control_tokens
        && matches!(encoding, CharEncoding::Utf16Le | CharEncoding::Utf16Be)
    {
        decoded
            .strip_suffix("\r\n")
            .or_else(|| decoded.strip_suffix('\n'))
            .or_else(|| decoded.strip_suffix('\r'))
            .unwrap_or(&decoded)
    } else {
        &decoded
    };

    let mut out = String::with_capacity(cleaned.len());
    append_printable_str(&mut out, cleaned, show_control_tokens);
    out
}

/// Formats bytes according to the active [`DisplayMode`] (UTF-8 default).
pub fn format_bytes(bytes: &[u8], mode: DisplayMode, show_control_tokens: bool) -> String {
    format_bytes_encoded(bytes, mode, CharEncoding::Utf8, show_control_tokens)
}

/// Formats bytes according to the active [`DisplayMode`] and [`CharEncoding`].
pub fn format_bytes_encoded(
    bytes: &[u8],
    mode: DisplayMode,
    encoding: CharEncoding,
    show_control_tokens: bool,
) -> String {
    match mode {
        DisplayMode::Ascii => format_text_encoded(bytes, encoding, show_control_tokens),
        DisplayMode::Hex => format_hex_upper(bytes),
        DisplayMode::Mixed => {
            let hex = format_hex_upper(bytes);
            let txt = format_text_encoded(bytes, encoding, show_control_tokens);
            format!("{hex}  |  {txt}")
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

    #[test]
    fn encodes_and_decodes_gbk_gb18030_utf16_and_shift_jis() {
        // GBK roundtrip
        let gbk_bytes = encode_text_with_encoding("串口OK", CharEncoding::Gbk).unwrap();
        assert_eq!(gbk_bytes, vec![0xB4, 0xAE, 0xBF, 0xDA, b'O', b'K']);
        assert_eq!(
            format_text_encoded(&gbk_bytes, CharEncoding::Gbk, false),
            "串口OK"
        );

        // Unmappable emoji in GBK rejected cleanly instead of sending HTML entities
        assert!(encode_text_with_encoding("🙂", CharEncoding::Gbk).is_err());
        // GB18030 covers full Unicode BMP + SMP
        assert!(encode_text_with_encoding("🙂", CharEncoding::Gb18030).is_ok());

        // UTF-16LE roundtrip with CRLF
        let utf16_pkt = build_tx_payload_encoded(
            "AT",
            TxMode::Ascii,
            CharEncoding::Utf16Le,
            LineEnding::CrLf,
            ChecksumAlgo::None,
            false,
        )
        .unwrap();
        assert_eq!(utf16_pkt, vec![b'A', 0, b'T', 0, b'\r', 0, b'\n', 0]);
        assert_eq!(
            format_text_encoded(&utf16_pkt, CharEncoding::Utf16Le, false),
            "AT"
        );
    }
}
