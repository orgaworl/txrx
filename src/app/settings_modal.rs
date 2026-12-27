//! Centered Settings modal dialog: appearance, Nord/One Dark palettes, language, RX/TX coloring, and custom shortcuts.

use super::{
    SerialWorkspace, SettingsTab, ShortcutSlot, format_keystroke_display, normalize_binding_spec,
    rebind_workspace_keys,
};
use crate::config::{DarkThemePreset, KeybindingsConfig, ThemeMode};
use crate::i18n::UiLang;
use crate::theme::{SerialPalette, platform_mono_font};
use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::*, px, rgb, rgba,
};
use gpui_component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_component::switch::Switch;
use gpui_component::{Icon, IconName, Sizable, h_flex, v_flex};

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

    /// Centered Settings Dialog Modal: Theme / Nord & One Dark / Language / Local Echo + Custom Keyboard Shortcuts.
    pub(super) fn render_settings_modal(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
        let soft = p.soft_toggle_variant(cx);
        let t = self.i18n();
        let tab = self.settings_tab;
        let theme_mode = self.config.theme;
        let dark_preset = self.config.dark_preset;
        let lang = self.config.lang;
        let local_echo = self.config.terminal_local_echo;
        let colorize_rx_tx = self.config.colorize_rx_tx;
        let recording = self.recording_shortcut;
        let kb = self.config.keybindings.clone();
        let is_enter_send = normalize_binding_spec(&kb.tx_send) == "enter"
            && normalize_binding_spec(&kb.tx_newline) == "shift-enter";

        let body = if tab == SettingsTab::Appearance {
            v_flex()
                .flex_1()
                .p_4()
                .gap_3()
                .text_xs()
                // 1. Theme Mode: [Light | Dark]
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_color(p.text_primary)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(t.theme_mode_label()),
                        )
                        .child(
                            ButtonGroup::new("set-theme-mode")
                                .xsmall()
                                .compact()
                                .child(
                                    Button::new("set-light")
                                        .debug_selector(|| "btn-set-light".to_string())
                                        .label(t.theme_light())
                                        .when(theme_mode == ThemeMode::Light, |b| b.custom(soft))
                                        .when(theme_mode != ThemeMode::Light, |b| b.outline()),
                                )
                                .child(
                                    Button::new("set-dark")
                                        .debug_selector(|| "btn-set-dark".to_string())
                                        .label(t.theme_dark())
                                        .when(theme_mode == ThemeMode::Dark, |b| b.custom(soft))
                                        .when(theme_mode != ThemeMode::Dark, |b| b.outline()),
                                )
                                .on_click(cx.listener(|this, ixs: &Vec<usize>, window, cx| {
                                    if let Some(&ix) = ixs.first() {
                                        let mode = if ix == 1 {
                                            ThemeMode::Dark
                                        } else {
                                            ThemeMode::Light
                                        };
                                        this.set_theme_mode(mode, window, cx);
                                    }
                                })),
                        ),
                )
                // 2. Dark Palette: [Nord | One Dark] with subtle color swatches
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
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(t.dark_palette_label()),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .child(div().size(px(8.)).rounded(px(4.)).bg(
                                            if dark_preset == DarkThemePreset::Nord {
                                                rgb(0x2E3440)
                                            } else {
                                                rgb(0x282C34)
                                            },
                                        ))
                                        .child(div().size(px(8.)).rounded(px(4.)).bg(
                                            if dark_preset == DarkThemePreset::Nord {
                                                rgb(0x5E81AC)
                                            } else {
                                                rgb(0x528BFF)
                                            },
                                        ))
                                        .child(div().size(px(8.)).rounded(px(4.)).bg(
                                            if dark_preset == DarkThemePreset::Nord {
                                                rgb(0x88C0D0)
                                            } else {
                                                rgb(0x98C379)
                                            },
                                        )),
                                ),
                        )
                        .child(
                            ButtonGroup::new("set-dark-palette")
                                .xsmall()
                                .compact()
                                .child(
                                    Button::new("set-nord")
                                        .debug_selector(|| "btn-dark-nord".to_string())
                                        .label(DarkThemePreset::Nord.label())
                                        .when(dark_preset == DarkThemePreset::Nord, |b| {
                                            b.custom(soft)
                                        })
                                        .when(dark_preset != DarkThemePreset::Nord, |b| {
                                            b.outline()
                                        }),
                                )
                                .child(
                                    Button::new("set-onedark")
                                        .debug_selector(|| "btn-dark-onedark".to_string())
                                        .label(DarkThemePreset::OneDark.label())
                                        .when(dark_preset == DarkThemePreset::OneDark, |b| {
                                            b.custom(soft)
                                        })
                                        .when(dark_preset != DarkThemePreset::OneDark, |b| {
                                            b.outline()
                                        }),
                                )
                                .on_click(cx.listener(|this, ixs: &Vec<usize>, window, cx| {
                                    if let Some(&ix) = ixs.first() {
                                        let preset = if ix == 1 {
                                            DarkThemePreset::OneDark
                                        } else {
                                            DarkThemePreset::Nord
                                        };
                                        this.set_dark_preset(preset, window, cx);
                                    }
                                })),
                        ),
                )
                // 3. Language: [中文 | EN]
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_color(p.text_primary)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(t.language_label()),
                        )
                        .child(
                            ButtonGroup::new("set-lang-grp")
                                .xsmall()
                                .compact()
                                .child(
                                    Button::new("set-zh")
                                        .label("中文")
                                        .when(lang == UiLang::Zh, |b| b.custom(soft))
                                        .when(lang != UiLang::Zh, |b| b.outline()),
                                )
                                .child(
                                    Button::new("set-en")
                                        .label("EN")
                                        .when(lang == UiLang::En, |b| b.custom(soft))
                                        .when(lang != UiLang::En, |b| b.outline()),
                                )
                                .on_click(cx.listener(|this, ixs: &Vec<usize>, window, cx| {
                                    if let Some(&ix) = ixs.first() {
                                        let next = if ix == 1 { UiLang::En } else { UiLang::Zh };
                                        this.set_language(next, window, cx);
                                    }
                                })),
                        ),
                )
                // 4. Terminal Local Echo Switch
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .pt_2()
                        .border_t_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .text_color(p.text_primary)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(t.local_echo()),
                        )
                        .child(
                            Switch::new("sw-set-echo")
                                .small()
                                .checked(local_echo)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.config.terminal_local_echo = *checked;
                                    this.persist_config();
                                    cx.notify();
                                })),
                        ),
                )
                // 5. Colorize RX vs TX Switch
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
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(t.colorize_rx_tx()),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .font_family(platform_mono_font())
                                        .text_size(px(10.))
                                        .child(
                                            div()
                                                .px_1()
                                                .rounded(px(3.))
                                                .bg(p.rx.opacity(0.14))
                                                .text_color(p.rx)
                                                .child("RX"),
                                        )
                                        .child(
                                            div()
                                                .px_1()
                                                .rounded(px(3.))
                                                .bg(p.tx.opacity(0.14))
                                                .text_color(p.tx)
                                                .child("TX"),
                                        ),
                                ),
                        )
                        .child(
                            Switch::new("sw-set-colorize")
                                .small()
                                .checked(colorize_rx_tx)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.config.colorize_rx_tx = *checked;
                                    this.persist_config();
                                    cx.notify();
                                })),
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
                            ButtonGroup::new("kb-enter-preset")
                                .xsmall()
                                .compact()
                                .child(
                                    Button::new("kb-preset-enter")
                                        .label(if lang == UiLang::Zh {
                                            "Enter 发送 · Shift+Enter 换行"
                                        } else {
                                            "Enter Send · Shift+Enter Newline"
                                        })
                                        .when(is_enter_send, |b| b.custom(soft))
                                        .when(!is_enter_send, |b| b.outline()),
                                )
                                .child(
                                    Button::new("kb-preset-mod-enter")
                                        .label(if lang == UiLang::Zh {
                                            "⌘/Ctrl+Enter 发送 · Enter 换行"
                                        } else {
                                            "Mod+Enter Send · Enter Newline"
                                        })
                                        .when(!is_enter_send, |b| b.custom(soft))
                                        .when(is_enter_send, |b| b.outline()),
                                )
                                .on_click(cx.listener(|this, ixs: &Vec<usize>, _, cx| {
                                    if let Some(&ix) = ixs.first() {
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
                                    }
                                })),
                        ),
                );

            for (slot_ix, slot) in ShortcutSlot::ALL.into_iter().enumerate() {
                let is_rec = recording == Some(slot);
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
                        .child(div().text_color(p.text_primary).child(slot.label(t)))
                        .child(
                            Button::new(("kb-btn", slot_ix))
                                .debug_selector(move || format!("kb-btn-{slot_id}"))
                                .xsmall()
                                .compact()
                                .when(is_rec, |b| b.primary())
                                .when(!is_rec, |b| b.outline())
                                .label(display)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if this.recording_shortcut == Some(slot) {
                                        this.recording_shortcut = None;
                                    } else {
                                        this.recording_shortcut = Some(slot);
                                        window.focus(&this.focus_handle);
                                    }
                                    cx.notify();
                                })),
                        ),
                );
            }

            rows.into_any_element()
        };

        // Full-viewport dimmed backdrop + centered crisp Settings Modal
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
                v_flex()
                    .id("settings-overlay")
                    .debug_selector(|| "settings-overlay".to_string())
                    .w(px(500.))
                    .max_h(px(450.))
                    .rounded(px(8.))
                    .bg(p.bg_app)
                    .border_1()
                    .border_color(p.border)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Modal Header: Title + Tabs + Close
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .px_4()
                            .h(px(40.))
                            .bg(p.bg_header)
                            .border_b_1()
                            .border_color(p.border)
                            .child(
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .child(
                                                Icon::new(IconName::Settings2)
                                                    .xsmall()
                                                    .text_color(p.text_secondary),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(p.text_primary)
                                                    .child(t.settings_title()),
                                            ),
                                    )
                                    .child(
                                        ButtonGroup::new("settings-tabs")
                                            .xsmall()
                                            .compact()
                                            .child(
                                                Button::new("tab-appearance")
                                                    .debug_selector(|| {
                                                        "tab-settings-appearance".to_string()
                                                    })
                                                    .label(t.settings_tab_appearance())
                                                    .when(tab == SettingsTab::Appearance, |b| {
                                                        b.custom(soft)
                                                    })
                                                    .when(tab != SettingsTab::Appearance, |b| {
                                                        b.outline()
                                                    }),
                                            )
                                            .child(
                                                Button::new("tab-shortcuts")
                                                    .debug_selector(|| {
                                                        "tab-settings-shortcuts".to_string()
                                                    })
                                                    .label(t.settings_tab_shortcuts())
                                                    .when(tab == SettingsTab::Shortcuts, |b| {
                                                        b.custom(soft)
                                                    })
                                                    .when(tab != SettingsTab::Shortcuts, |b| {
                                                        b.outline()
                                                    }),
                                            )
                                            .on_click(cx.listener(
                                                |this, ixs: &Vec<usize>, _, cx| {
                                                    if let Some(&ix) = ixs.first() {
                                                        this.settings_tab = if ix == 1 {
                                                            SettingsTab::Shortcuts
                                                        } else {
                                                            SettingsTab::Appearance
                                                        };
                                                        this.recording_shortcut = None;
                                                        cx.notify();
                                                    }
                                                },
                                            )),
                                    ),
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
                    // Modal Body
                    .child(body)
                    // Modal Footer
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .px_4()
                            .h(px(40.))
                            .bg(p.bg_header)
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
            )
    }
}
