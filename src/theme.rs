//! Daylight-first (Steel Blue), Nord Dark, and One Dark theme integration with `gpui-component`.

use crate::config::{DarkThemePreset, ThemeMode};
use crate::i18n::UiLang;
use gpui::{App, Hsla, Window, px, rgb, rgba};
use gpui_component::button::ButtonCustomVariant;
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
/// - Light mode: Crisp Daylight Steel Blue (`#2F6FED`).
/// - Dark mode: Official **Nord** (Polar Night + Frost) or **One Dark** (Atom/Zed One Dark),
///   configurable from Settings.
pub fn sync_component_theme_and_locale(
    mode: ThemeMode,
    dark_preset: DarkThemePreset,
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
            theme.popover = rgb(0xFFFFFF).into();
            theme.popover_foreground = rgb(0x1F2937).into();

            // Refined engineering Steel Blue primary accent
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
        ThemeMode::Dark => match dark_preset {
            // Official Arctic Nord palette (Polar Night + Snow Storm + Frost + Aurora)
            DarkThemePreset::Nord => {
                theme.background = rgb(0x2E3440).into(); // nord0
                theme.foreground = rgb(0xECEFF4).into(); // nord6
                theme.muted_foreground = rgb(0x9AA5B8).into();
                theme.title_bar = rgb(0x272C36).into();
                theme.secondary = rgb(0x3B4252).into(); // nord1
                theme.secondary_hover = rgb(0x434C5E).into(); // nord2
                theme.secondary_active = rgb(0x4C566A).into(); // nord3
                theme.tab_bar = rgb(0x3B4252).into();
                theme.tab_active = rgb(0x434C5E).into();
                theme.tab_active_foreground = rgb(0xECEFF4).into();
                theme.border = rgb(0x434C5E).into(); // nord2
                theme.input = rgb(0x4C566A).into(); // nord3
                theme.popover = rgb(0x3B4252).into();
                theme.popover_foreground = rgb(0xECEFF4).into();
                theme.list_hover = rgb(0x434C5E).into();

                // Nord Frost Steel Blue (`nord10`) + Frost Cyan (`nord8`) highlights
                theme.primary = rgb(0x5E81AC).into(); // nord10
                theme.primary_hover = rgb(0x6D91BD).into();
                theme.primary_active = rgb(0x4F719B).into();
                theme.primary_foreground = rgb(0xECEFF4).into();
                theme.accent = rgb(0x434C5E).into();
                theme.accent_foreground = rgb(0x88C0D0).into(); // nord8
                theme.ring = rgba(0x88C0D088).into();
                theme.caret = rgb(0x88C0D0).into();
                theme.progress_bar = rgb(0x88C0D0).into();
                theme.drag_border = rgb(0x88C0D0).into();
                theme.switch = rgb(0x4C566A).into();
                theme.switch_thumb = rgb(0xECEFF4).into();
                theme.selection = rgba(0x88C0D038).into();
                theme.success = rgb(0xA3BE8C).into(); // nord14
                theme.warning = rgb(0xEBCB8B).into(); // nord13
                theme.danger = rgb(0xBF616A).into(); // nord11
                theme.danger_hover = rgb(0xCC6D76).into();
            }
            // Official Atom / Zed One Dark Pro palette
            DarkThemePreset::OneDark => {
                theme.background = rgb(0x282C34).into();
                theme.foreground = rgb(0xD7DAE0).into();
                theme.muted_foreground = rgb(0x848B98).into();
                theme.title_bar = rgb(0x1E2227).into();
                theme.secondary = rgb(0x21252B).into();
                theme.secondary_hover = rgb(0x2C313C).into();
                theme.secondary_active = rgb(0x353B48).into();
                theme.tab_bar = rgb(0x21252B).into();
                theme.tab_active = rgb(0x2C313C).into();
                theme.tab_active_foreground = rgb(0xFFFFFF).into();
                theme.border = rgb(0x363C48).into();
                theme.input = rgb(0x3E4451).into();
                theme.popover = rgb(0x21252B).into();
                theme.popover_foreground = rgb(0xD7DAE0).into();
                theme.list_hover = rgb(0x2C313C).into();

                // One Dark Accent Blue (`#528BFF`) + Sky Blue (`#61AFEF`)
                theme.primary = rgb(0x528BFF).into();
                theme.primary_hover = rgb(0x6197FF).into();
                theme.primary_active = rgb(0x3D77EE).into();
                theme.primary_foreground = rgb(0xFFFFFF).into();
                theme.accent = rgb(0x2C313C).into();
                theme.accent_foreground = rgb(0x61AFEF).into();
                theme.ring = rgba(0x61AFEF80).into();
                theme.caret = rgb(0x61AFEF).into();
                theme.progress_bar = rgb(0x528BFF).into();
                theme.drag_border = rgb(0x61AFEF).into();
                theme.switch = rgb(0x3E4451).into();
                theme.switch_thumb = rgb(0xECEFF4).into();
                theme.selection = rgba(0x528BFF38).into();
                theme.success = rgb(0x98C379).into();
                theme.warning = rgb(0xE5C07B).into();
                theme.danger = rgb(0xE06C75).into();
                theme.danger_hover = rgb(0xE87A82).into();
            }
        },
    }
}

/// Semantic UART terminal colors derived from the active `gpui-component` theme.
#[derive(Debug, Clone, Copy)]
pub struct SerialPalette {
    pub is_dark: bool,
    pub dark_preset: DarkThemePreset,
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
    pub fn from_cx(cx: &App, dark_preset: DarkThemePreset) -> Self {
        let t = cx.theme();
        let is_dark = t.is_dark();
        let (rx, tx) = if !is_dark {
            (rgb(0x059669).into(), rgb(0x2563EB).into())
        } else {
            match dark_preset {
                DarkThemePreset::Nord => (rgb(0xA3BE8C).into(), rgb(0x88C0D0).into()),
                DarkThemePreset::OneDark => (rgb(0x98C379).into(), rgb(0x61AFEF).into()),
            }
        };

        Self {
            is_dark,
            dark_preset,
            bg_app: t.background,
            bg_header: t.title_bar,
            bg_panel: t.secondary,
            bg_hover: t.list_hover,
            bg_selected: if is_dark {
                t.selection
            } else {
                rgba(0x2F6FED18).into()
            },
            border: t.border,
            ring: t.ring,
            primary: t.primary,
            text_primary: t.foreground,
            text_secondary: t.muted_foreground,
            text_muted: t.muted_foreground.opacity(0.82),
            rx,
            tx,
            sys: t.muted_foreground,
            success: t.success,
            warning: t.warning,
            danger: t.danger,
        }
    }

    /// Subtle, calm active style for secondary option toggles (Data/Parity/Stop/Flow,
    /// Manual/Timer, Terminal/Framed, Text/HEX) so primary CTAs (`Open Port`, `Send`) stand out.
    pub fn soft_toggle_variant(&self, cx: &App) -> ButtonCustomVariant {
        if !self.is_dark {
            // Soft cool slate-blue tint in Daylight mode — clear active state without bright blue clutter
            ButtonCustomVariant::new(cx)
                .color(rgb(0xE6ECF5).into())
                .foreground(rgb(0x233B66).into())
                .border(rgb(0xBFCDE0).into())
                .hover(rgb(0xDCE4F0).into())
                .active(rgb(0xD0DCEB).into())
        } else {
            match self.dark_preset {
                DarkThemePreset::Nord => ButtonCustomVariant::new(cx)
                    .color(rgb(0x434C5E).into())
                    .foreground(rgb(0xECEFF4).into())
                    .border(rgb(0x5E81AC).into())
                    .hover(rgb(0x4C566A).into())
                    .active(rgb(0x4C566A).into()),
                DarkThemePreset::OneDark => ButtonCustomVariant::new(cx)
                    .color(rgb(0x323844).into())
                    .foreground(rgb(0xE5E9F0).into())
                    .border(rgb(0x4D5668).into())
                    .hover(rgb(0x3A4150).into())
                    .active(rgb(0x3A4150).into()),
            }
        }
    }
}
