//! Daylight-first and slate-dark theme integration with `gpui-component`.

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
/// Uses a calm, native engineering steel-blue accent (`#2F6FED` in Light, `#4B8BFF` in Dark)
/// instead of stark pitch-black buttons, while enforcing Daylight (`ThemeMode::Light`) as default.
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
    // Clean, flat utilitarian geometry with subtle rounded corners.
    theme.shadow = false;
    theme.radius = px(5.0);
    match mode {
        ThemeMode::Light => {
            theme.background = rgb(0xFFFFFF).into();
            theme.foreground = rgb(0x1F2937).into();
            theme.muted_foreground = rgb(0x64748B).into();
            theme.title_bar = rgb(0xF5F7FA).into();
            theme.secondary = rgb(0xF8F9FB).into();
            theme.secondary_hover = rgb(0xEDF1F7).into();
            theme.secondary_active = rgb(0xE2E8F0).into();
            theme.tab_bar = rgb(0xE6EAF2).into();
            theme.tab_active = rgb(0xFFFFFF).into();
            theme.tab_active_foreground = rgb(0x1E293B).into();
            theme.border = rgb(0xE0E5EE).into();
            theme.input = rgb(0xD2D8E4).into();

            // Refined engineering Steel Blue primary accent (replaces harsh pitch black)
            theme.primary = rgb(0x2F6FED).into();
            theme.primary_hover = rgb(0x255CE0).into();
            theme.primary_active = rgb(0x1E4ED8).into();
            theme.primary_foreground = rgb(0xFFFFFF).into();
            theme.accent = rgb(0xEEF4FF).into();
            theme.accent_foreground = rgb(0x1D4ED8).into();
            theme.ring = rgba(0x2F6FED66).into();
            theme.caret = rgb(0x2F6FED).into();
            theme.progress_bar = rgb(0x2F6FED).into();
            theme.drag_border = rgb(0x2F6FED).into();
            theme.switch = rgb(0xCBD2DF).into();
            theme.switch_thumb = rgb(0xFFFFFF).into();
            theme.selection = rgba(0x2F6FED28).into();
        }
        ThemeMode::Dark => {
            theme.background = rgb(0x13151A).into();
            theme.foreground = rgb(0xE5E9F0).into();
            theme.muted_foreground = rgb(0x8E98A8).into();
            theme.title_bar = rgb(0x181B22).into();
            theme.secondary = rgb(0x1A1D24).into();
            theme.secondary_hover = rgb(0x232732).into();
            theme.secondary_active = rgb(0x2C313E).into();
            theme.tab_bar = rgb(0x21252F).into();
            theme.tab_active = rgb(0x2E3442).into();
            theme.tab_active_foreground = rgb(0xF8FAFC).into();
            theme.border = rgb(0x2B303B).into();
            theme.input = rgb(0x353B48).into();

            // Soft luminous sky-blue accent in Dark mode
            theme.primary = rgb(0x4B8BFF).into();
            theme.primary_hover = rgb(0x3B7BF5).into();
            theme.primary_active = rgb(0x2B6BE6).into();
            theme.primary_foreground = rgb(0xFFFFFF).into();
            theme.accent = rgb(0x1E293B).into();
            theme.accent_foreground = rgb(0x93C5FD).into();
            theme.ring = rgba(0x4B8BFF73).into();
            theme.caret = rgb(0x4B8BFF).into();
            theme.progress_bar = rgb(0x4B8BFF).into();
            theme.drag_border = rgb(0x4B8BFF).into();
            theme.switch = rgb(0x373E4D).into();
            theme.switch_thumb = rgb(0xF8FAFC).into();
            theme.selection = rgba(0x4B8BFF33).into();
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
    pub ring: Hsla,
    pub primary: Hsla,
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
                rgba(0x4B8BFF28).into()
            } else {
                rgba(0x2F6FED18).into()
            },
            border: t.border,
            ring: t.ring,
            primary: t.primary,
            text_primary: t.foreground,
            text_secondary: t.muted_foreground,
            text_muted: t.muted_foreground.opacity(0.8),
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
