//! Orthogonal 2×3 theme integration (`Light`/`Dark` × `Default`/`Nord`/`One Dark`) with `gpui-kit`.

use crate::config::{ThemeMode, ThemePalette};
use crate::i18n::UiLang;
use gpui_kit::component::button::ButtonCustomVariant;
use gpui_kit::component::{ActiveTheme, Theme, ThemeMode as ComponentThemeMode};
use gpui_kit::{App, Hsla, Window, WindowAppearance, px, rgb, rgba};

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

/// Resolves whether the UI should render in Dark mode given [`ThemeMode`] and OS [`WindowAppearance`].
pub fn resolve_is_dark(mode: ThemeMode, appearance: WindowAppearance) -> bool {
    match mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

/// Synchronizes `gpui-component`'s global theme and locale with `WorkspaceConfig`.
///
/// Uses an orthogonal 2×3 matrix (`is_dark` × [`ThemePalette`]):
/// - **Default**: Daylight Steel Blue (`#2F6FED`) / Neutral Slate Dark (`#3B82F6`).
/// - **Nord**: Snow Storm Light (`#ECEFF4`) / Polar Night Dark (`#2E3440`).
/// - **One Dark**: Atom One Light (`#FAFAFA`) / Atom One Dark Pro (`#282C34`).
/// - `ThemeMode::System` automatically follows the live OS Light/Dark appearance.
pub fn sync_component_theme_and_locale(
    mode: ThemeMode,
    palette: ThemePalette,
    lang: UiLang,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    gpui_kit::component::set_locale(match lang.resolved() {
        UiLang::Zh => "zh-CN",
        UiLang::En | UiLang::System => "en",
    });

    let os_appearance = window
        .as_ref()
        .map(|w| w.appearance())
        .unwrap_or(WindowAppearance::Light);
    let is_dark = resolve_is_dark(mode, os_appearance);

    let comp_mode = if is_dark {
        ComponentThemeMode::Dark
    } else {
        ComponentThemeMode::Light
    };
    Theme::change(comp_mode, window, cx);

    let theme = Theme::global_mut(cx);
    theme.shadow = true;
    theme.radius = px(6.0);
    theme.radius_lg = px(10.0);

    if !is_dark {
        match palette {
            // Default crisp Daylight Steel Blue palette
            ThemePalette::Default => {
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
                theme.list_hover = rgb(0xF1F5F9).into();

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
            // Official Nord Snow Storm Light palette (nord6/nord5/nord4 + nord0 ink + nord10 Frost)
            ThemePalette::Nord => {
                theme.background = rgb(0xF7F9FC).into();
                theme.foreground = rgb(0x2E3440).into(); // nord0
                theme.muted_foreground = rgb(0x4C566A).into(); // nord3
                theme.title_bar = rgb(0xE5E9F0).into(); // nord5
                theme.secondary = rgb(0xECEFF4).into(); // nord6
                theme.secondary_hover = rgb(0xE2E7F0).into();
                theme.secondary_active = rgb(0xD8DEE9).into(); // nord4
                theme.tab_bar = rgb(0xE5E9F0).into();
                theme.tab_active = rgb(0xF7F9FC).into();
                theme.tab_active_foreground = rgb(0x2E3440).into();
                theme.border = rgb(0xD5DCE8).into();
                theme.input = rgb(0xC5CEDE).into();
                theme.popover = rgb(0xF7F9FC).into();
                theme.popover_foreground = rgb(0x2E3440).into();
                theme.list_hover = rgb(0xE5E9F0).into();

                theme.primary = rgb(0x5E81AC).into(); // nord10
                theme.primary_hover = rgb(0x4F719B).into();
                theme.primary_active = rgb(0x436289).into();
                theme.primary_foreground = rgb(0xECEFF4).into();
                theme.accent = rgb(0xE2EAF4).into();
                theme.accent_foreground = rgb(0x3B597E).into();
                theme.ring = rgba(0x5E81AC66).into();
                theme.caret = rgb(0x5E81AC).into();
                theme.progress_bar = rgb(0x5E81AC).into();
                theme.drag_border = rgb(0x5E81AC).into();
                theme.switch = rgb(0xC4CDDC).into();
                theme.switch_thumb = rgb(0xFFFFFF).into();
                theme.selection = rgba(0x5E81AC28).into();
                theme.success = rgb(0x5E8C53).into();
                theme.warning = rgb(0xC6932E).into();
                theme.danger = rgb(0xBF616A).into();
                theme.danger_hover = rgb(0xA94F58).into();
            }
            // Official Atom / Zed One Light palette (companion daylight theme to One Dark)
            ThemePalette::OneDark => {
                theme.background = rgb(0xFAFAFA).into();
                theme.foreground = rgb(0x383A42).into();
                theme.muted_foreground = rgb(0x696C77).into();
                theme.title_bar = rgb(0xEFEFF1).into();
                theme.secondary = rgb(0xF3F3F5).into();
                theme.secondary_hover = rgb(0xE8E8EC).into();
                theme.secondary_active = rgb(0xDFDFE4).into();
                theme.tab_bar = rgb(0xEAEAED).into();
                theme.tab_active = rgb(0xFAFAFA).into();
                theme.tab_active_foreground = rgb(0x383A42).into();
                theme.border = rgb(0xDCDCE0).into();
                theme.input = rgb(0xCCCCD2).into();
                theme.popover = rgb(0xFAFAFA).into();
                theme.popover_foreground = rgb(0x383A42).into();
                theme.list_hover = rgb(0xEAEAEF).into();

                theme.primary = rgb(0x4078F2).into();
                theme.primary_hover = rgb(0x3268DF).into();
                theme.primary_active = rgb(0x285AC9).into();
                theme.primary_foreground = rgb(0xFFFFFF).into();
                theme.accent = rgb(0xE8EFFD).into();
                theme.accent_foreground = rgb(0x2C5CC5).into();
                theme.ring = rgba(0x4078F266).into();
                theme.caret = rgb(0x4078F2).into();
                theme.progress_bar = rgb(0x4078F2).into();
                theme.drag_border = rgb(0x4078F2).into();
                theme.switch = rgb(0xC8C9D0).into();
                theme.switch_thumb = rgb(0xFFFFFF).into();
                theme.selection = rgba(0x4078F228).into();
                theme.success = rgb(0x50A14F).into();
                theme.warning = rgb(0xC18401).into();
                theme.danger = rgb(0xE45649).into();
                theme.danger_hover = rgb(0xCE4336).into();
            }
        }
    } else {
        match palette {
            // Default calm Neutral-Slate Steel Blue dark palette (companion to Default Light)
            ThemePalette::Default => {
                theme.background = rgb(0x181B22).into();
                theme.foreground = rgb(0xE5E7EB).into();
                theme.muted_foreground = rgb(0x94A3B8).into();
                theme.title_bar = rgb(0x14171D).into();
                theme.secondary = rgb(0x1F242E).into();
                theme.secondary_hover = rgb(0x282E3B).into();
                theme.secondary_active = rgb(0x323A4A).into();
                theme.tab_bar = rgb(0x1F242E).into();
                theme.tab_active = rgb(0x282E3B).into();
                theme.tab_active_foreground = rgb(0xF8FAFC).into();
                theme.border = rgb(0x2D3443).into();
                theme.input = rgb(0x374151).into();
                theme.popover = rgb(0x1F242E).into();
                theme.popover_foreground = rgb(0xE5E7EB).into();
                theme.list_hover = rgb(0x262C38).into();

                theme.primary = rgb(0x3B82F6).into();
                theme.primary_hover = rgb(0x60A5FA).into();
                theme.primary_active = rgb(0x2563EB).into();
                theme.primary_foreground = rgb(0xFFFFFF).into();
                theme.accent = rgb(0x252D3D).into();
                theme.accent_foreground = rgb(0x93C5FD).into();
                theme.ring = rgba(0x3B82F680).into();
                theme.caret = rgb(0x60A5FA).into();
                theme.progress_bar = rgb(0x3B82F6).into();
                theme.drag_border = rgb(0x60A5FA).into();
                theme.switch = rgb(0x374151).into();
                theme.switch_thumb = rgb(0xF8FAFC).into();
                theme.selection = rgba(0x3B82F638).into();
                theme.success = rgb(0x34D399).into();
                theme.warning = rgb(0xFBBF24).into();
                theme.danger = rgb(0xF87171).into();
                theme.danger_hover = rgb(0xEF4444).into();
            }
            // Official Arctic Nord palette (Polar Night + Snow Storm + Frost + Aurora)
            ThemePalette::Nord => {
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
            ThemePalette::OneDark => {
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
        }
    }

    // Propagate palette colors into GPUI Kit 1.2 component-specific surface & button tokens
    theme.button_primary = theme.primary;
    theme.button_primary_hover = theme.primary_hover;
    theme.button_primary_active = theme.primary_active;
    theme.button_primary_foreground = theme.primary_foreground;
    theme.button_secondary = theme.secondary;
    theme.button_secondary_hover = theme.secondary_hover;
    theme.button_secondary_active = theme.secondary_active;
    theme.button_secondary_foreground = theme.foreground;
    theme.button_danger = theme.danger;
    theme.button_danger_hover = theme.danger_hover;
    theme.button_danger_active = theme.danger_hover;
    theme.button_danger_foreground = rgb(0xFFFFFF).into();
    theme.button_warning = theme.warning;
    theme.button_warning_hover = theme.warning.opacity(0.9);
    theme.button_warning_active = theme.warning.opacity(0.82);
    theme.button_success = theme.success;
    theme.button_success_hover = theme.success.opacity(0.9);
    theme.button_success_active = theme.success.opacity(0.82);
    theme.tab_bar_segmented = theme.tab_bar;
    theme.tab_foreground = theme.muted_foreground;
    theme.sidebar = theme.secondary;
    theme.sidebar_border = theme.border;
    theme.sidebar_foreground = theme.foreground;
    theme.group_box = theme.secondary;
    theme.group_box_foreground = theme.foreground;
    theme.status_bar = theme.title_bar;
    theme.status_bar_border = theme.border;
}

/// Baseline visual multiplier that maps user-facing `100%` UI scale to a comfortable
/// default density (equivalent to the previous `120%` scale).
pub const BASE_UI_SCALE: f32 = 1.2;

/// Computes the effective GPUI layout scale factor for a user-facing percentage (`80%`–`150%`).
#[inline]
pub fn effective_ui_scale(scale_percent: u16) -> f32 {
    ((scale_percent.clamp(80, 150) as f32) / 100.0) * BASE_UI_SCALE
}

/// Applies global UI scaling (`80%`–`150%`) to GPUI's root `rem` unit and `gpui-kit` theme metrics.
pub fn apply_ui_scale(scale_percent: u16, window: Option<&mut Window>, cx: &mut App) {
    let scale = effective_ui_scale(scale_percent);
    let theme = Theme::global_mut(cx);
    theme.font_size = px(16.0 * scale);
    theme.mono_font_size = px(13.0 * scale);
    theme.radius = px(6.0 * scale);
    theme.radius_lg = px(10.0 * scale);
    if let Some(window) = window {
        window.set_rem_size(px(16.0 * scale));
        window.refresh();
    }
}

/// Semantic UART terminal colors derived from the active `gpui-component` theme.
#[derive(Debug, Clone, Copy)]
pub struct SerialPalette {
    pub is_dark: bool,
    pub palette: ThemePalette,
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
    pub fn from_cx(cx: &App, palette: ThemePalette) -> Self {
        let t = cx.theme();
        let is_dark = t.is_dark();
        let (rx, tx) = if !is_dark {
            match palette {
                ThemePalette::Default => (rgb(0x059669).into(), rgb(0x2563EB).into()),
                ThemePalette::Nord => (rgb(0x4F7D46).into(), rgb(0x466D9B).into()),
                ThemePalette::OneDark => (rgb(0x50A14F).into(), rgb(0x4078F2).into()),
            }
        } else {
            match palette {
                ThemePalette::Default => (rgb(0x34D399).into(), rgb(0x60A5FA).into()),
                ThemePalette::Nord => (rgb(0xA3BE8C).into(), rgb(0x88C0D0).into()),
                ThemePalette::OneDark => (rgb(0x98C379).into(), rgb(0x61AFEF).into()),
            }
        };

        Self {
            is_dark,
            palette,
            bg_app: t.background,
            bg_header: t.title_bar,
            bg_panel: t.secondary,
            bg_hover: t.list_hover,
            bg_selected: t.selection,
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

    /// Subtle, calm active style for independent multi-select toggles (TTY, HEX)
    /// so primary CTAs (`Open Port`, `Send`) stand out cleanly.
    pub fn soft_toggle_variant(&self, cx: &App) -> ButtonCustomVariant {
        if !self.is_dark {
            match self.palette {
                ThemePalette::Default => ButtonCustomVariant::new(cx)
                    .color(rgb(0x2F6FED).into())
                    .foreground(rgb(0x1D4ED8).into())
                    .hover(rgba(0x2F6FED2E).into())
                    .active(rgba(0x2F6FED3D).into()),
                ThemePalette::Nord => ButtonCustomVariant::new(cx)
                    .color(rgb(0x5E81AC).into())
                    .foreground(rgb(0x2E3440).into())
                    .hover(rgba(0x5E81AC30).into())
                    .active(rgba(0x5E81AC40).into()),
                ThemePalette::OneDark => ButtonCustomVariant::new(cx)
                    .color(rgb(0x4078F2).into())
                    .foreground(rgb(0x2C509E).into())
                    .hover(rgba(0x4078F22E).into())
                    .active(rgba(0x4078F23D).into()),
            }
        } else {
            match self.palette {
                ThemePalette::Default => ButtonCustomVariant::new(cx)
                    .color(rgb(0x3B82F6).into())
                    .foreground(rgb(0xBFDBFE).into())
                    .hover(rgba(0x3B82F638).into())
                    .active(rgba(0x3B82F648).into()),
                ThemePalette::Nord => ButtonCustomVariant::new(cx)
                    .color(rgb(0x88C0D0).into())
                    .foreground(rgb(0xECEFF4).into())
                    .hover(rgba(0x88C0D034).into())
                    .active(rgba(0x88C0D044).into()),
                ThemePalette::OneDark => ButtonCustomVariant::new(cx)
                    .color(rgb(0x528BFF).into())
                    .foreground(rgb(0xD7DAE0).into())
                    .hover(rgba(0x528BFF38).into())
                    .active(rgba(0x528BFF48).into()),
            }
        }
    }
}
