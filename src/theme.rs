//! Daylight-first and carbon-dark theme integration with `gpui-component`.

use crate::config::ThemeMode;
use crate::i18n::UiLang;
use gpui::{App, Hsla, Window, px, rgb, rgba};
use gpui_component::{ActiveTheme, Theme, ThemeMode as ComponentThemeMode};

/// Platform-optimal monospace font stack for HEX dumps and UART terminal output.
pub fn platform_mono_font() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(target_os = "windows") {
        "Consolas"
    } else {
        "DejaVu Sans Mono"
    }
}

/// Synchronizes `gpui-component`'s global theme and locale with `WorkspaceConfig`.
///
/// Explicitly enforces Daylight (`ThemeMode::Light`) as the default regardless of host OS dark mode.
pub fn sync_component_theme_and_locale(
    mode: ThemeMode,
    lang: UiLang,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    gpui_component::set_locale(match lang {
        UiLang::Zh => "zh-CN",
        UiLang::En => "en",
    });

    let comp_mode = match mode {
        ThemeMode::Light => ComponentThemeMode::Light,
        ThemeMode::Dark => ComponentThemeMode::Dark,
    };
    Theme::change(comp_mode, window, cx);

    let theme = Theme::global_mut(cx);
    // Enforce flat, crisp utilitarian geometry (no drop-shadow bloat, tight 4px corner radius).
    theme.shadow = false;
    theme.radius = px(4.0);
    match mode {
        ThemeMode::Light => {
            theme.background = rgb(0xFFFFFF).into();
            theme.foreground = rgb(0x18181B).into();
            theme.title_bar = rgb(0xF3F4F7).into();
            theme.tab_bar = rgb(0xDFE3EC).into();
            theme.tab_active = rgb(0xFFFFFF).into();
            theme.tab_active_foreground = rgb(0x111827).into();
            theme.secondary = rgb(0xF6F7F9).into();
            theme.border = rgb(0xDCE0E8).into();
            theme.input = rgb(0xD0D5DF).into();
        }
        ThemeMode::Dark => {
            theme.background = rgb(0x111214).into();
            theme.foreground = rgb(0xECEEF2).into();
            theme.title_bar = rgb(0x16171B).into();
            theme.tab_bar = rgb(0x1F2229).into();
            theme.tab_active = rgb(0x2D313B).into();
            theme.tab_active_foreground = rgb(0xFFFFFF).into();
            theme.secondary = rgb(0x181A1F).into();
            theme.border = rgb(0x2B2E36).into();
            theme.input = rgb(0x323640).into();
        }
    }
}

/// Semantic UART terminal colors derived from the active `gpui-component` theme.
#[derive(Debug, Clone, Copy)]
pub struct SerialPalette {
    pub bg_app: Hsla,
    pub bg_header: Hsla,
    pub bg_panel: Hsla,
    pub bg_hover: Hsla,
    pub bg_selected: Hsla,
    pub border: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub rx: Hsla,
    pub tx: Hsla,
    pub sys: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
}

impl SerialPalette {
    pub fn from_cx(cx: &App) -> Self {
        let t = cx.theme();
        let is_dark = t.is_dark();
        Self {
            bg_app: t.background,
            bg_header: t.title_bar,
            bg_panel: t.secondary,
            bg_hover: t.list_hover,
            bg_selected: if is_dark {
                rgba(0x3B82F626).into()
            } else {
                rgba(0x2563EB16).into()
            },
            border: t.border,
            text_primary: t.foreground,
            text_secondary: t.muted_foreground,
            text_muted: t.muted_foreground.opacity(0.78),
            rx: if is_dark {
                rgb(0x34D399).into()
            } else {
                rgb(0x059669).into()
            },
            tx: if is_dark {
                rgb(0x60A5FA).into()
            } else {
                rgb(0x2563EB).into()
            },
            sys: t.muted_foreground,
            success: t.success,
            warning: t.warning,
            danger: t.danger,
        }
    }
}
