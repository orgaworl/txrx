//! Flat utilitarian color palettes (Dark & Light) for `gpui-serial`.

use crate::config::ThemeMode;
use gpui::{Hsla, rgb, rgba};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_app: Hsla,
    pub bg_panel: Hsla,
    pub bg_header: Hsla,
    pub bg_surface: Hsla,
    pub bg_hover: Hsla,
    pub bg_active: Hsla,
    pub bg_selected: Hsla,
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
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    pub fn dark() -> Self {
        Self {
            bg_app: rgb(0x13161B).into(),
            bg_panel: rgb(0x191D24).into(),
            bg_header: rgb(0x161A20).into(),
            bg_surface: rgb(0x212630).into(),
            bg_hover: rgb(0x2A313D).into(),
            bg_active: rgb(0x323A48).into(),
            bg_selected: rgb(0x1E3350).into(),
            border: rgb(0x2B323E).into(),
            border_focus: rgb(0x3B82F6).into(),
            text_primary: rgb(0xE6EAF0).into(),
            text_secondary: rgb(0x9BA6B5).into(),
            text_muted: rgb(0x667282).into(),
            text_placeholder: rgb(0x556070).into(),
            accent: rgb(0x2563EB).into(),
            accent_hover: rgb(0x3B82F6).into(),
            accent_fg: rgb(0xFFFFFF).into(),
            rx: rgb(0x34D399).into(),
            rx_bg: rgba(0x10B98122).into(),
            tx: rgb(0x38BDF8).into(),
            tx_bg: rgba(0x38BDF822).into(),
            sys: rgb(0xFBBF24).into(),
            success: rgb(0x10B981).into(),
            warning: rgb(0xF59E0B).into(),
            danger: rgb(0xDC2626).into(),
            danger_hover: rgb(0xEF4444).into(),
            selection_bg: rgba(0x3B82F64D).into(),
        }
    }

    pub fn light() -> Self {
        Self {
            bg_app: rgb(0xFFFFFF).into(),
            bg_panel: rgb(0xF4F6F9).into(),
            bg_header: rgb(0xEEF2F6).into(),
            bg_surface: rgb(0xFFFFFF).into(),
            bg_hover: rgb(0xE5EAF0).into(),
            bg_active: rgb(0xDAE1EA).into(),
            bg_selected: rgb(0xDBEAFE).into(),
            border: rgb(0xD2DAE3).into(),
            border_focus: rgb(0x2563EB).into(),
            text_primary: rgb(0x171F2A).into(),
            text_secondary: rgb(0x4B5565).into(),
            text_muted: rgb(0x7C8798).into(),
            text_placeholder: rgb(0x9AA4B2).into(),
            accent: rgb(0x2563EB).into(),
            accent_hover: rgb(0x1D4ED8).into(),
            accent_fg: rgb(0xFFFFFF).into(),
            rx: rgb(0x059669).into(),
            rx_bg: rgba(0x0596691E).into(),
            tx: rgb(0x0284C7).into(),
            tx_bg: rgba(0x0284C71E).into(),
            sys: rgb(0xB45309).into(),
            success: rgb(0x059669).into(),
            warning: rgb(0xD97706).into(),
            danger: rgb(0xDC2626).into(),
            danger_hover: rgb(0xB91C1C).into(),
            selection_bg: rgba(0x2563EB38).into(),
        }
    }
}
