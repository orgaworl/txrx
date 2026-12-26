//! Crisp daylight-first and carbon-dark monochrome palettes for `gpui-serial`.

use crate::config::ThemeMode;
use gpui::{Hsla, rgb, rgba};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_app: Hsla,
    pub bg_panel: Hsla,
    pub bg_header: Hsla,
    pub bg_surface: Hsla,
    pub bg_track: Hsla,
    pub bg_hover: Hsla,
    pub bg_active: Hsla,
    pub bg_selected: Hsla,
    pub seg_active_bg: Hsla,
    pub seg_active_fg: Hsla,
    pub border: Hsla,
    pub border_focus: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub text_placeholder: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_fg: Hsla,
    pub rx: Hsla,
    pub rx_bg: Hsla,
    pub tx: Hsla,
    pub tx_bg: Hsla,
    pub sys: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub danger_hover: Hsla,
    pub selection_bg: Hsla,
}

impl Palette {
    pub fn for_theme(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        }
    }

    /// Clean daylight monochrome palette (Default).
    pub fn light() -> Self {
        Self {
            bg_app: rgb(0xFFFFFF).into(),
            bg_panel: rgb(0xF7F8FA).into(),
            bg_header: rgb(0xF2F4F7).into(),
            bg_surface: rgb(0xFFFFFF).into(),
            bg_track: rgb(0xE5E8EE).into(),
            bg_hover: rgb(0xEAECEF).into(),
            bg_active: rgb(0xDFE2E8).into(),
            bg_selected: rgb(0xEDF2F7).into(),
            seg_active_bg: rgb(0xFFFFFF).into(),
            seg_active_fg: rgb(0x111827).into(),
            border: rgb(0xD8DCE3).into(),
            border_focus: rgb(0x18181B).into(),
            text_primary: rgb(0x18181B).into(),
            text_secondary: rgb(0x52525B).into(),
            text_muted: rgb(0x8A92A0).into(),
            text_placeholder: rgb(0x9FA6B2).into(),
            accent: rgb(0x18181B).into(),
            accent_hover: rgb(0x27272A).into(),
            accent_fg: rgb(0xFFFFFF).into(),
            rx: rgb(0x059669).into(),
            rx_bg: rgba(0x05966916).into(),
            tx: rgb(0x2563EB).into(),
            tx_bg: rgba(0x2563EB16).into(),
            sys: rgb(0x71717A).into(),
            success: rgb(0x10B981).into(),
            warning: rgb(0xD97706).into(),
            danger: rgb(0xDC2626).into(),
            danger_hover: rgb(0xB91C1C).into(),
            selection_bg: rgba(0x18181B24).into(),
        }
    }

    /// Pure carbon-zinc dark monochrome palette.
    pub fn dark() -> Self {
        Self {
            bg_app: rgb(0x111214).into(),
            bg_panel: rgb(0x18191D).into(),
            bg_header: rgb(0x151619).into(),
            bg_surface: rgb(0x1F2126).into(),
            bg_track: rgb(0x101113).into(),
            bg_hover: rgb(0x282B31).into(),
            bg_active: rgb(0x31353D).into(),
            bg_selected: rgb(0x23262E).into(),
            seg_active_bg: rgb(0x2C2F37).into(),
            seg_active_fg: rgb(0xF4F4F5).into(),
            border: rgb(0x2B2E36).into(),
            border_focus: rgb(0xD4D4D8).into(),
            text_primary: rgb(0xECEEF2).into(),
            text_secondary: rgb(0x9CA3AF).into(),
            text_muted: rgb(0x6B7280).into(),
            text_placeholder: rgb(0x565C68).into(),
            accent: rgb(0xF4F4F5).into(),
            accent_hover: rgb(0xFFFFFF).into(),
            accent_fg: rgb(0x111214).into(),
            rx: rgb(0x34D399).into(),
            rx_bg: rgba(0x10B98120).into(),
            tx: rgb(0x60A5FA).into(),
            tx_bg: rgba(0x60A5FA20).into(),
            sys: rgb(0x9CA3AF).into(),
            success: rgb(0x10B981).into(),
            warning: rgb(0xF59E0B).into(),
            danger: rgb(0xEF4444).into(),
            danger_hover: rgb(0xDC2626).into(),
            selection_bg: rgba(0xF4F4F528).into(),
        }
    }
}
