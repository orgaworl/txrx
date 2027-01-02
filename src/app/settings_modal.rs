//! Centered Settings modal dialog: appearance, Nord/One Dark palettes, language, RX/TX coloring, and custom shortcuts.

use super::{
    SerialWorkspace, SettingsTab, ShortcutSlot, format_keystroke_display, normalize_binding_spec,
    rebind_workspace_keys,
};
use crate::config::{KeybindingsConfig, ThemeMode, ThemePalette, WorkspaceConfig};
use crate::i18n::UiLang;
use crate::theme::{SerialPalette, platform_mono_font};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Disableable, Icon, IconName, Sizable, h_flex, v_flex};
use gpui_kit::{
    ClipboardItem, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::*, px, rems, rgb, rgba,
};

impl SerialWorkspace {
    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.show_settings = !self.show_settings;
        if !self.show_settings {
            self.recording_shortcut = None;
        }
        cx.notify();
    }

    pub fn update_shortcut(&mut self, slot: ShortcutSlot, spec: String, cx: &mut Context<Self>) {
        let old = self.config.keybindings.clone();
        slot.set(&mut self.config.keybindings, spec);
        self.config.keybindings.sanitize();
        let new = self.config.keybindings.clone();
        rebind_workspace_keys(&old, &new, cx);
        self.persist_config();
        cx.notify();
    }

    pub fn reset_keybindings(&mut self, cx: &mut Context<Self>) {
        let old = self.config.keybindings.clone();
        self.config.keybindings = KeybindingsConfig::default();
        self.recording_shortcut = None;
        rebind_workspace_keys(&old, &self.config.keybindings, cx);
        self.persist_config();
        cx.notify();
    }

    /// Centered Settings Dialog Modal: System/Light/Dark, Light & Dark Palettes, Language, Font Size, Shortcuts & About.
    pub(super) fn render_settings_modal(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.palette);
        let t = self.i18n();
        let tab = self.settings_tab;
        let theme_mode = self.config.theme;
        let palette = self.config.palette;
        let lang = self.config.lang;
        let ui_scale_pct = self.config.ui_scale_percent;
        let font_sz = self.config.terminal_font_size;
        let recording = self.recording_shortcut;
        let kb = self.config.keybindings.clone();
        let is_enter_send = normalize_binding_spec(&kb.tx_send) == "enter"
            && normalize_binding_spec(&kb.tx_newline) == "shift-enter";

        let body = if tab == SettingsTab::Appearance {
            let (sw0, sw1, sw2) = if !p.is_dark {
                match palette {
                    ThemePalette::Default => (rgb(0xFFFFFF), rgb(0x2F6FED), rgb(0x059669)),
                    ThemePalette::Nord => (rgb(0xECEFF4), rgb(0x5E81AC), rgb(0x5E8C53)),
                    ThemePalette::OneDark => (rgb(0xFAFAFA), rgb(0x4078F2), rgb(0x50A14F)),
                }
            } else {
                match palette {
                    ThemePalette::Default => (rgb(0x181B22), rgb(0x3B82F6), rgb(0x34D399)),
                    ThemePalette::Nord => (rgb(0x2E3440), rgb(0x5E81AC), rgb(0x88C0D0)),
                    ThemePalette::OneDark => (rgb(0x282C34), rgb(0x528BFF), rgb(0x98C379)),
                }
            };

            v_flex()
                .id("settings-appearance-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .gap_3()
                .text_xs()
                // Card 1: Theme Mode, Color Palette & Language
                .child(
                    v_flex()
                        .rounded(px(8.))
                        .bg(p.bg_panel)
                        .border_1()
                        .border_color(p.border)
                        .px_3()
                        .py_2p5()
                        .gap_2p5()
                        // 1. Theme Mode: [Follow System | Light | Dark]
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_color(p.text_primary)
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .child(t.theme_mode_label()),
                                )
                                .child(
                                    TabBar::new("set-theme-mode")
                                        .segmented()
                                        .xsmall()
                                        .selected_index(match theme_mode {
                                            ThemeMode::System => 0,
                                            ThemeMode::Light => 1,
                                            ThemeMode::Dark => 2,
                                        })
                                        .child(
                                            Tab::new()
                                                .debug_selector(|| "btn-set-system".to_string())
                                                .label(t.theme_system()),
                                        )
                                        .child(
                                            Tab::new()
                                                .debug_selector(|| "btn-set-light".to_string())
                                                .label(t.theme_light()),
                                        )
                                        .child(
                                            Tab::new()
                                                .debug_selector(|| "btn-set-dark".to_string())
                                                .label(t.theme_dark()),
                                        )
                                        .on_click(cx.listener(|this, &ix: &usize, window, cx| {
                                            let mode = match ix {
                                                0 => ThemeMode::System,
                                                2 => ThemeMode::Dark,
                                                _ => ThemeMode::Light,
                                            };
                                            this.set_theme_mode(mode, window, cx);
                                        })),
                                ),
                        )
                        .child(Separator::horizontal())
                        // 2. Color Palette: [Default | Nord | One Dark]
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_color(p.text_primary)
                                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                .child(t.color_palette_label()),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .size(px(8.))
                                                        .rounded(px(4.))
                                                        .border_1()
                                                        .border_color(p.border)
                                                        .bg(sw0),
                                                )
                                                .child(div().size(px(8.)).rounded(px(4.)).bg(sw1))
                                                .child(div().size(px(8.)).rounded(px(4.)).bg(sw2)),
                                        ),
                                )
                                .child(
                                    TabBar::new("set-color-palette")
                                        .segmented()
                                        .xsmall()
                                        .selected_index(match palette {
                                            ThemePalette::Default => 0,
                                            ThemePalette::Nord => 1,
                                            ThemePalette::OneDark => 2,
                                        })
                                        .child(
                                            Tab::new()
                                                .debug_selector(|| {
                                                    "btn-palette-default".to_string()
                                                })
                                                .label(t.palette_default()),
                                        )
                                        .child(
                                            Tab::new()
                                                .debug_selector(|| "btn-palette-nord".to_string())
                                                .label(ThemePalette::Nord.label()),
                                        )
                                        .child(
                                            Tab::new()
                                                .debug_selector(|| {
                                                    "btn-palette-onedark".to_string()
                                                })
                                                .label(ThemePalette::OneDark.label()),
                                        )
                                        .on_click(cx.listener(|this, &ix: &usize, window, cx| {
                                            let next = match ix {
                                                1 => ThemePalette::Nord,
                                                2 => ThemePalette::OneDark,
                                                _ => ThemePalette::Default,
                                            };
                                            this.set_theme_palette(next, window, cx);
                                        })),
                                ),
                        )
                        .child(Separator::horizontal())
                        // 3. Language: [Follow System | 中文 | EN]
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_color(p.text_primary)
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .child(t.language_label()),
                                )
                                .child(
                                    TabBar::new("set-lang-grp")
                                        .segmented()
                                        .xsmall()
                                        .selected_index(match lang {
                                            UiLang::System => 0,
                                            UiLang::Zh => 1,
                                            UiLang::En => 2,
                                        })
                                        .child(
                                            Tab::new()
                                                .debug_selector(|| "btn-lang-system".to_string())
                                                .label(t.theme_system()),
                                        )
                                        .child(Tab::new().label("中文"))
                                        .child(Tab::new().label("EN"))
                                        .on_click(cx.listener(|this, &ix: &usize, window, cx| {
                                            let next = match ix {
                                                0 => UiLang::System,
                                                2 => UiLang::En,
                                                _ => UiLang::Zh,
                                            };
                                            this.set_language(next, window, cx);
                                        })),
                                ),
                        ),
                )
                // Card 2: UI Scale & Terminal Typography
                .child(
                    v_flex()
                        .rounded(px(8.))
                        .bg(p.bg_panel)
                        .border_1()
                        .border_color(p.border)
                        .px_3()
                        .py_2p5()
                        .gap_2p5()
                        // 4. Global UI Scale (80%..150%, step 5%; click percentage to reset to 100%)
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_color(p.text_primary)
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .child(t.ui_scale_label()),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .child(
                                            Button::new("btn-scale-dec")
                                                .debug_selector(|| "btn-scale-dec".to_string())
                                                .xsmall()
                                                .compact()
                                                .outline()
                                                .label("-")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let next = this
                                                        .config
                                                        .ui_scale_percent
                                                        .saturating_sub(5);
                                                    this.set_ui_scale_percent(next, window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("btn-scale-reset")
                                                .debug_selector(|| "btn-scale-reset".to_string())
                                                .xsmall()
                                                .compact()
                                                .ghost()
                                                .label(format!("{ui_scale_pct}%"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.set_ui_scale_percent(100, window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("btn-scale-inc")
                                                .debug_selector(|| "btn-scale-inc".to_string())
                                                .xsmall()
                                                .compact()
                                                .outline()
                                                .label("+")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let next = this
                                                        .config
                                                        .ui_scale_percent
                                                        .saturating_add(5);
                                                    this.set_ui_scale_percent(next, window, cx);
                                                })),
                                        ),
                                ),
                        )
                        .child(Separator::horizontal())
                        // 5. Terminal Font Size (10..18 px, also Ctrl/Cmd +/-/0)
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_color(p.text_primary)
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .child(t.font_size_label()),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .child(
                                            Button::new("btn-font-dec")
                                                .debug_selector(|| "btn-font-dec".to_string())
                                                .xsmall()
                                                .compact()
                                                .outline()
                                                .label("-")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let next = this
                                                        .config
                                                        .terminal_font_size
                                                        .saturating_sub(1);
                                                    this.set_terminal_font_size(next, cx);
                                                })),
                                        )
                                        .child(
                                            div()
                                                .w(rems(2.75))
                                                .text_center()
                                                .font_family(platform_mono_font())
                                                .text_color(p.text_primary)
                                                .child(format!("{font_sz} px")),
                                        )
                                        .child(
                                            Button::new("btn-font-inc")
                                                .debug_selector(|| "btn-font-inc".to_string())
                                                .xsmall()
                                                .compact()
                                                .outline()
                                                .label("+")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let next = this
                                                        .config
                                                        .terminal_font_size
                                                        .saturating_add(1);
                                                    this.set_terminal_font_size(next, cx);
                                                })),
                                        ),
                                ),
                        ),
                )
                .into_any_element()
        } else if tab == SettingsTab::General {
            let chunk_presets: [usize; 5] = [64, 128, 256, 512, 1024];
            let delay_presets: [u64; 5] = [0, 2, 5, 10, 20];
            let cur_chunk = self.config.file_chunk_size;
            let cur_delay = self.config.file_chunk_delay_ms;

            v_flex()
                .id("settings-general-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .gap_3()
                .text_xs()
                // Card 1: Workspace & Input Behavior
                .child(
                    v_flex()
                        .rounded(px(8.))
                        .bg(p.bg_panel)
                        .border_1()
                        .border_color(p.border)
                        .px_3()
                        .py_2p5()
                        .gap_2p5()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .gap_3()
                                .child(
                                    v_flex()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .text_color(p.text_primary)
                                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                .child(t.clear_after_send_label()),
                                        )
                                        .child(
                                            div()
                                                .text_size(rems(0.66))
                                                .text_color(p.text_muted)
                                                .child(t.clear_after_send_desc()),
                                        ),
                                )
                                .child(
                                    div()
                                        .debug_selector(|| "sw-clear-after-send".to_string())
                                        .child(
                                            Switch::new("sw-clear-after-send")
                                                .small()
                                                .checked(self.config.clear_input_after_send)
                                                .on_click(cx.listener(
                                                    |this, checked: &bool, _, cx| {
                                                        this.config.clear_input_after_send =
                                                            *checked;
                                                        this.persist_config();
                                                        cx.notify();
                                                    },
                                                )),
                                        ),
                                ),
                        )
                        .child(Separator::horizontal())
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_color(p.text_primary)
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .child(t.reset_layout_label()),
                                )
                                .child(
                                    Button::new("btn-reset-layout")
                                        .debug_selector(|| "btn-reset-layout".to_string())
                                        .xsmall()
                                        .compact()
                                        .outline()
                                        .label(t.reset_layout_btn())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.reset_workspace_layout(cx);
                                        })),
                                ),
                        ),
                )
                // Card 2: File Transfer Pacing
                .child(
                    v_flex()
                        .rounded(px(8.))
                        .bg(p.bg_panel)
                        .border_1()
                        .border_color(p.border)
                        .px_3()
                        .py_2p5()
                        .gap_2p5()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_color(p.text_primary)
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .child(t.file_chunk_size_label()),
                                )
                                .child(
                                    TabBar::new("set-chunk-size")
                                        .segmented()
                                        .xsmall()
                                        .selected_index(
                                            chunk_presets
                                                .iter()
                                                .position(|&sz| sz == cur_chunk)
                                                .unwrap_or(2),
                                        )
                                        .children(
                                            chunk_presets
                                                .into_iter()
                                                .map(|sz| Tab::new().label(format!("{sz} B"))),
                                        )
                                        .on_click(cx.listener(move |this, &ix: &usize, _, cx| {
                                            if let Some(&sz) = chunk_presets.get(ix) {
                                                this.config.file_chunk_size = sz;
                                                this.persist_config();
                                                cx.notify();
                                            }
                                        })),
                                ),
                        )
                        .child(Separator::horizontal())
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_color(p.text_primary)
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .child(t.file_chunk_delay_label()),
                                )
                                .child(
                                    TabBar::new("set-chunk-delay")
                                        .segmented()
                                        .xsmall()
                                        .selected_index(
                                            delay_presets
                                                .iter()
                                                .position(|&ms| ms == cur_delay)
                                                .unwrap_or(2),
                                        )
                                        .children(
                                            delay_presets
                                                .into_iter()
                                                .map(|ms| Tab::new().label(format!("{ms} ms"))),
                                        )
                                        .on_click(cx.listener(move |this, &ix: &usize, _, cx| {
                                            if let Some(&ms) = delay_presets.get(ix) {
                                                this.config.file_chunk_delay_ms = ms;
                                                this.persist_config();
                                                cx.notify();
                                            }
                                        })),
                                ),
                        ),
                )
                .into_any_element()
        } else if tab == SettingsTab::About {
            let cfg_path = WorkspaceConfig::default_path()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "N/A".to_string());
            let cfg_path_copy = cfg_path.clone();
            let auto_update = self.config.auto_check_updates;
            let upd = self.update_status.clone();

            let (upd_text, upd_color) = match &upd {
                crate::updater::UpdateStatus::Idle => {
                    (format!("v{}", env!("CARGO_PKG_VERSION")), p.text_secondary)
                }
                crate::updater::UpdateStatus::Checking => {
                    (t.checking_updates().to_string(), p.text_secondary)
                }
                crate::updater::UpdateStatus::UpToDate => (t.up_to_date().to_string(), p.success),
                crate::updater::UpdateStatus::Available(info) => (
                    format!("{}: {}", t.update_available(), info.tag_name),
                    p.primary,
                ),
                crate::updater::UpdateStatus::Downloading { tag } => {
                    (format!("{} ({tag})", t.downloading_update()), p.primary)
                }
                crate::updater::UpdateStatus::ReadyToRestart { tag, .. } => {
                    (format!("{} ({tag})", t.restart_to_apply()), p.success)
                }
                crate::updater::UpdateStatus::Error(msg) => (msg.clone(), p.danger),
            };

            let release_url = match &upd {
                crate::updater::UpdateStatus::Available(info) => info.html_url.clone(),
                _ => crate::updater::RELEASES_PAGE_URL.to_string(),
            };
            let is_busy_update = matches!(
                upd,
                crate::updater::UpdateStatus::Checking
                    | crate::updater::UpdateStatus::Downloading { .. }
            );

            v_flex()
                .id("settings-about-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .gap_3()
                .text_xs()
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(p.text_primary)
                                        .child("txrx"),
                                )
                                .child(
                                    Tag::secondary()
                                        .outline()
                                        .xsmall()
                                        .font_family(platform_mono_font())
                                        .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                                ),
                        )
                        .child(div().text_color(p.text_secondary).child(t.about_desc())),
                )
                // Software Update Card
                .child(
                    v_flex()
                        .p_2p5()
                        .gap_2()
                        .rounded(px(6.))
                        .bg(p.bg_panel)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(upd_color)
                                        .child(upd_text),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .when(
                                            matches!(
                                                upd,
                                                crate::updater::UpdateStatus::Available(_)
                                            ),
                                            |el| {
                                                el.child(
                                                    Button::new("btn-install-update")
                                                        .debug_selector(|| {
                                                            "btn-install-update".to_string()
                                                        })
                                                        .xsmall()
                                                        .compact()
                                                        .primary()
                                                        .label(t.update_now())
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.install_available_update(cx);
                                                        })),
                                                )
                                            },
                                        )
                                        .when(
                                            matches!(
                                                upd,
                                                crate::updater::UpdateStatus::ReadyToRestart { .. }
                                            ),
                                            |el| {
                                                el.child(
                                                    Button::new("btn-restart-app")
                                                        .debug_selector(|| {
                                                            "btn-restart-app".to_string()
                                                        })
                                                        .xsmall()
                                                        .compact()
                                                        .primary()
                                                        .label(t.restart_now())
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.restart_after_update(cx);
                                                        })),
                                                )
                                            },
                                        )
                                        .when(
                                            !matches!(
                                                upd,
                                                crate::updater::UpdateStatus::ReadyToRestart { .. }
                                            ),
                                            |el| {
                                                el.child(
                                                    Button::new("btn-check-updates")
                                                        .debug_selector(|| {
                                                            "btn-check-updates".to_string()
                                                        })
                                                        .xsmall()
                                                        .compact()
                                                        .outline()
                                                        .disabled(is_busy_update)
                                                        .label(t.check_for_updates())
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.check_for_updates(false, cx);
                                                        })),
                                                )
                                            },
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .pt_1()
                                .border_t_1()
                                .border_color(p.border)
                                .child(
                                    div()
                                        .text_color(p.text_secondary)
                                        .child(t.auto_check_updates()),
                                )
                                .child(
                                    Switch::new("sw-auto-update")
                                        .small()
                                        .checked(auto_update)
                                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                            this.config.auto_check_updates = *checked;
                                            this.persist_config();
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .p_2p5()
                        .gap_1p5()
                        .rounded(px(6.))
                        .bg(p.bg_panel)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .font_family(platform_mono_font())
                                .text_size(px(11.))
                                .text_color(p.text_secondary)
                                .child("Rust 2024 · GPUI Kit 1.2 · MIT License"),
                        )
                        .child(
                            div()
                                .font_family(platform_mono_font())
                                .text_size(px(10.5))
                                .text_color(p.text_muted)
                                .truncate()
                                .child(cfg_path),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("btn-copy-cfg-path")
                                .xsmall()
                                .compact()
                                .outline()
                                .icon(IconName::Copy)
                                .label(t.copy_config_path())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        cfg_path_copy.clone(),
                                    ));
                                    this.set_status("Config path copied.", false);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("btn-release-notes")
                                .xsmall()
                                .compact()
                                .outline()
                                .icon(IconName::ExternalLink)
                                .label(t.release_notes())
                                .on_click(move |_, _, _| {
                                    crate::updater::open_url_in_browser(&release_url);
                                }),
                        ),
                )
                .into_any_element()
        } else {
            let mut rows = v_flex()
                .id("settings-shortcuts-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_4()
                .py_2p5()
                .gap_1p5()
                .text_xs()
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(p.text_muted)
                        .pb_1()
                        .child(t.shortcuts_hint()),
                )
                // Quick composer Enter-mode preset toggle
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .p_2()
                        .mb_1()
                        .rounded(px(5.))
                        .bg(p.bg_panel)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            TabBar::new("kb-enter-preset")
                                .segmented()
                                .xsmall()
                                .selected_index(usize::from(!is_enter_send))
                                .child(Tab::new().label(if lang.resolved() == UiLang::Zh {
                                    "Enter 发送 · Shift+Enter 换行"
                                } else {
                                    "Enter Send · Shift+Enter Newline"
                                }))
                                .child(Tab::new().label(if lang.resolved() == UiLang::Zh {
                                    "⌘/Ctrl+Enter 发送 · Enter 换行"
                                } else {
                                    "Mod+Enter Send · Enter Newline"
                                }))
                                .on_click(cx.listener(|this, &ix: &usize, _, cx| {
                                    if ix == 0 {
                                        this.update_shortcut(
                                            ShortcutSlot::TxSend,
                                            "enter".to_string(),
                                            cx,
                                        );
                                        this.update_shortcut(
                                            ShortcutSlot::TxNewline,
                                            "shift-enter".to_string(),
                                            cx,
                                        );
                                    } else {
                                        let mod_enter = if cfg!(target_os = "macos") {
                                            "cmd-enter"
                                        } else {
                                            "ctrl-enter"
                                        };
                                        this.update_shortcut(
                                            ShortcutSlot::TxSend,
                                            mod_enter.to_string(),
                                            cx,
                                        );
                                        this.update_shortcut(
                                            ShortcutSlot::TxNewline,
                                            "enter".to_string(),
                                            cx,
                                        );
                                    }
                                })),
                        ),
                );

            let normalized_specs: Vec<String> = ShortcutSlot::ALL
                .into_iter()
                .map(|s| normalize_binding_spec(s.get(&kb)))
                .collect();

            for (slot_ix, slot) in ShortcutSlot::ALL.into_iter().enumerate() {
                let is_rec = recording == Some(slot);
                let norm = &normalized_specs[slot_ix];
                let has_conflict =
                    !norm.is_empty() && normalized_specs.iter().filter(|s| *s == norm).count() > 1;
                let display = if is_rec {
                    t.press_keys_prompt().to_string()
                } else {
                    format_keystroke_display(slot.get(&kb))
                };
                let slot_id = slot.id();

                rows = rows.child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .py_1()
                        .px_2()
                        .rounded(px(4.))
                        .bg(if is_rec { p.bg_selected } else { p.bg_app })
                        .border_b_1()
                        .border_color(p.border.opacity(0.6))
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .child(div().text_color(p.text_primary).child(slot.label(t)))
                                .when(has_conflict, |el| {
                                    el.child(
                                        Tag::custom(
                                            p.warning.opacity(0.18),
                                            p.warning,
                                            p.warning.opacity(0.38),
                                        )
                                        .xsmall()
                                        .child(t.shortcut_conflict()),
                                    )
                                }),
                        )
                        .child(if is_rec {
                            Button::new(("kb-btn", slot_ix))
                                .debug_selector(move || format!("kb-btn-{slot_id}"))
                                .xsmall()
                                .compact()
                                .primary()
                                .label(display)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.recording_shortcut = None;
                                    cx.notify();
                                }))
                                .into_any_element()
                        } else {
                            div()
                                .id(("kb-btn", slot_ix))
                                .debug_selector(move || format!("kb-btn-{slot_id}"))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.recording_shortcut = Some(slot);
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                }))
                                .child(Kbd::label(display).outline())
                                .into_any_element()
                        }),
                );
            }

            rows.into_any_element()
        };

        let active_tab_title = match tab {
            SettingsTab::Appearance => t.settings_tab_appearance(),
            SettingsTab::General => t.settings_tab_general(),
            SettingsTab::Shortcuts => t.settings_tab_shortcuts(),
            SettingsTab::About => t.settings_tab_about(),
        };

        let nav_items: [(SettingsTab, &'static str, IconName, &str); 4] = [
            (
                SettingsTab::Appearance,
                "tab-settings-appearance",
                IconName::Palette,
                t.settings_tab_appearance(),
            ),
            (
                SettingsTab::General,
                "tab-settings-general",
                IconName::Settings2,
                t.settings_tab_general(),
            ),
            (
                SettingsTab::Shortcuts,
                "tab-settings-shortcuts",
                IconName::ALargeSmall,
                t.settings_tab_shortcuts(),
            ),
            (
                SettingsTab::About,
                "tab-settings-about",
                IconName::Info,
                t.settings_tab_about(),
            ),
        ];

        let mut sidebar_nav = v_flex()
            .w(rems(9.75))
            .flex_shrink_0()
            .h_full()
            .bg(p.bg_panel)
            .border_r_1()
            .border_color(p.border)
            .p_2p5()
            .gap_1()
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .px_2()
                    .py_1p5()
                    .mb_1()
                    .child(
                        Icon::new(IconName::Settings2)
                            .xsmall()
                            .text_color(p.text_secondary),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(p.text_primary)
                            .child(t.settings_title()),
                    ),
            );

        for (item_tab, selector, icon_name, label) in nav_items {
            let is_active = tab == item_tab;
            sidebar_nav = sidebar_nav.child(
                h_flex()
                    .id(selector)
                    .debug_selector(move || selector.to_string())
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_2p5()
                    .py_1p5()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_xs()
                    .when(is_active, |el| {
                        el.bg(p.bg_app)
                            .border_1()
                            .border_color(p.border)
                            .shadow_2xs()
                            .text_color(p.text_primary)
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                    })
                    .when(!is_active, |el| {
                        el.border_1()
                            .border_color(gpui_kit::transparent_black())
                            .text_color(p.text_secondary)
                            .hover(|s| s.bg(p.bg_hover).text_color(p.text_primary))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_tab = item_tab;
                        this.recording_shortcut = None;
                        cx.notify();
                    }))
                    .child(Icon::new(icon_name).xsmall().text_color(if is_active {
                        p.primary
                    } else {
                        p.text_muted
                    }))
                    .child(div().truncate().child(label.to_string())),
            );
        }

        sidebar_nav = sidebar_nav.child(
            div()
                .mt_auto()
                .px_2()
                .pt_2()
                .text_size(rems(0.62))
                .font_family(platform_mono_font())
                .text_color(p.text_muted)
                .child(format!("txrx v{}", env!("CARGO_PKG_VERSION"))),
        );

        // Full-viewport dimmed backdrop + macOS/Zed-style Two-Pane Settings Window
        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000048))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.show_settings = false;
                    this.recording_shortcut = None;
                    cx.notify();
                }),
            )
            .child(
                h_flex()
                    .id("settings-overlay")
                    .debug_selector(|| "settings-overlay".to_string())
                    .w(rems(40.0))
                    .h(rems(28.5))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .bg(p.bg_app)
                    .border_1()
                    .border_color(p.border)
                    .shadow_xl()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Left Vertical Navigation Rail
                    .child(sidebar_nav)
                    // Right Content Column (Header + Scrollable Body + Footer)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(p.bg_app)
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .px_4()
                                    .h(rems(2.5))
                                    .border_b_1()
                                    .border_color(p.border)
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(p.text_primary)
                                            .child(active_tab_title),
                                    )
                                    .child(
                                        Button::new("btn-close-settings")
                                            .debug_selector(|| "btn-close-settings".to_string())
                                            .xsmall()
                                            .compact()
                                            .ghost()
                                            .icon(IconName::Close)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_settings = false;
                                                this.recording_shortcut = None;
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(body)
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .px_4()
                                    .h(rems(2.5))
                                    .bg(p.bg_panel)
                                    .border_t_1()
                                    .border_color(p.border)
                                    .child(if tab == SettingsTab::Shortcuts {
                                        Button::new("btn-reset-keybindings")
                                            .debug_selector(|| "btn-reset-keybindings".to_string())
                                            .xsmall()
                                            .compact()
                                            .outline()
                                            .label(t.reset_defaults())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.reset_keybindings(cx);
                                            }))
                                            .into_any_element()
                                    } else {
                                        div().into_any_element()
                                    })
                                    .child(
                                        Button::new("btn-done-settings")
                                            .debug_selector(|| "btn-done-settings".to_string())
                                            .xsmall()
                                            .compact()
                                            .primary()
                                            .label(t.done())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_settings = false;
                                                this.recording_shortcut = None;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    ),
            )
    }
}
