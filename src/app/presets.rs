//! Manual composer transmission, TX history recall, periodic auto-send, and quick-send preset execution.

use super::SerialWorkspace;
use crate::config::{QuickCommand, default_quick_commands};
use crate::protocol::{LineEnding, TxMode, build_tx_payload_encoded};
use crate::serial::IoCommand;
use gpui_kit::{AppContext, Context, PathPromptOptions, Window};
use std::path::PathBuf;
use std::time::Duration;

impl SerialWorkspace {
    pub fn transmit_composer_payload(&mut self, cx: &mut Context<Self>) {
        let raw = self.tx_input.read(cx).value().to_string();
        if raw.is_empty()
            && (self.config.tx_mode == TxMode::Hex || self.config.line_ending == LineEnding::None)
        {
            self.set_status(self.i18n().status_empty_payload(), true);
            cx.notify();
            return;
        }

        if !self.connection.is_open() {
            self.set_status(self.i18n().status_port_closed(), true);
            cx.notify();
            return;
        }

        match build_tx_payload_encoded(
            &raw,
            self.config.tx_mode,
            self.config.encoding,
            self.config.line_ending,
            self.config.checksum,
            self.config.unescape_ascii,
        ) {
            Ok(bytes) => {
                if bytes.is_empty() {
                    return;
                }
                if let Some(session) = &self.session {
                    session.send_command(IoCommand::Write { bytes, note: None });
                    if !raw.trim().is_empty() {
                        self.config.record_history(&raw);
                        self.persist_config();
                    }
                    self.history_cursor = None;
                    self.tx_invalid = false;
                    self.tx_error_message = None;
                    if !self.periodic_active && self.config.clear_input_after_send {
                        self.pending_clear_tx = true;
                    }
                }
            }
            Err(err) => {
                self.tx_invalid = true;
                self.tx_error_message = Some(err.to_string());
                self.set_status(format!("{err}"), true);
            }
        }
        cx.notify();
    }

    /// Saves the current bottom manual composer value (and mode/EOL/CRC/interval) into the right-hand presets column.
    pub fn add_composer_to_presets(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.tx_input.read(cx).value().to_string();
        if raw.trim().is_empty() {
            self.set_status("Enter payload before adding to presets.", true);
            cx.notify();
            return;
        }

        let clean_title: String = raw.trim().chars().take(16).collect();
        let default_name = if clean_title.is_empty() {
            format!("Preset {}", self.config.quick_commands.len() + 1)
        } else {
            clean_title
        };

        let new_cmd = QuickCommand {
            name: default_name.clone(),
            payload: raw,
            mode: self.config.tx_mode,
            line_ending: self.config.line_ending,
            checksum: self.config.checksum,
            periodic: self.periodic_active,
            interval_ms: self.config.periodic_interval_ms.clamp(10, 3_600_000),
        };

        self.config.quick_commands.push(new_cmd);
        self.persist_config();
        self.editing_quick_idx = None;
        self.set_status(format!("Added preset '{default_name}'"), false);
        cx.notify();
    }

    /// Manual one-shot execution of a right-column preset.
    pub fn execute_quick_command(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cmd) = self.config.quick_commands.get(idx).cloned() else {
            return;
        };
        if !self.connection.is_open() {
            self.load_quick_into_composer(&cmd, window, cx);
            self.set_status(format!("Port closed — loaded '{}'", cmd.name), true);
            cx.notify();
            return;
        }
        self.transmit_preset_now(idx, false, cx);
    }

    pub(super) fn transmit_preset_now(
        &mut self,
        idx: usize,
        silent_status: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(cmd) = self.config.quick_commands.get(idx).cloned() else {
            return;
        };
        if !self.connection.is_open() {
            return;
        }

        match build_tx_payload_encoded(
            &cmd.payload,
            cmd.mode,
            self.config.encoding,
            cmd.line_ending,
            cmd.checksum,
            false,
        ) {
            Ok(bytes) => {
                if bytes.is_empty() {
                    if !silent_status {
                        self.set_status(format!("{}: empty payload", cmd.name), true);
                    }
                    return;
                }
                if let Some(session) = &self.session {
                    session.send_command(IoCommand::Write { bytes, note: None });
                    if !silent_status {
                        self.set_status(format!("Sent '{}'", cmd.name), false);
                    }
                }
            }
            Err(err) => {
                self.stop_preset_timer(idx);
                self.set_status(format!("{}: {err}", cmd.name), true);
            }
        }
        cx.notify();
    }

    pub fn is_preset_timer_running(&self, idx: usize) -> bool {
        self.active_preset_timers.contains_key(&idx)
    }

    pub fn toggle_preset_timer(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_preset_timer_running(idx) {
            self.stop_preset_timer(idx);
            self.set_status("Preset timer stopped.", false);
            cx.notify();
            return;
        }

        if !self.connection.is_open() {
            self.set_status("Open serial port first.", true);
            cx.notify();
            return;
        }

        let Some(cmd) = self.config.quick_commands.get(idx).cloned() else {
            return;
        };
        if cmd.payload.trim().is_empty() && cmd.mode == TxMode::Hex {
            self.set_status(format!("{}: empty payload", cmd.name), true);
            cx.notify();
            return;
        }
        if let Err(err) = build_tx_payload_encoded(
            &cmd.payload,
            cmd.mode,
            self.config.encoding,
            cmd.line_ending,
            cmd.checksum,
            false,
        ) {
            self.set_status(format!("{}: {err}", cmd.name), true);
            cx.notify();
            return;
        }

        // Ensure preset is marked in Periodic mode
        if let Some(slot) = self.config.quick_commands.get_mut(idx) {
            slot.periodic = true;
        }
        self.persist_config();
        self.start_preset_timer(idx, cx);
        self.set_status(
            format!("Preset '{}' looping ({} ms)", cmd.name, cmd.interval_ms),
            false,
        );
        cx.notify();
    }

    pub(super) fn start_preset_timer(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(cmd) = self.config.quick_commands.get(idx) else {
            return;
        };
        let interval = Duration::from_millis(cmd.interval_ms.clamp(10, 3_600_000));
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                let keep_going = this
                    .update(cx, |ws, cx| {
                        if !ws.connection.is_open() || !ws.active_preset_timers.contains_key(&idx) {
                            ws.active_preset_timers.remove(&idx);
                            cx.notify();
                            return false;
                        }
                        ws.transmit_preset_now(idx, true, cx);
                        ws.active_preset_timers.contains_key(&idx)
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });
        self.active_preset_timers.insert(idx, task);
    }

    pub fn stop_preset_timer(&mut self, idx: usize) {
        self.active_preset_timers.remove(&idx);
    }

    pub fn stop_all_preset_timers(&mut self) {
        self.active_preset_timers.clear();
    }

    pub(super) fn delete_preset(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.config.quick_commands.len() {
            return;
        }
        // Snapshot running indices other than `idx`, shifted after removal
        let running_shifted: Vec<usize> = self
            .active_preset_timers
            .keys()
            .copied()
            .filter(|&k| k != idx)
            .map(|k| if k > idx { k - 1 } else { k })
            .collect();
        self.active_preset_timers.clear();

        let removed = self.config.quick_commands.remove(idx);
        let removed_name = removed.name.clone();
        self.last_deleted_preset = Some((idx, removed));
        self.editing_quick_idx = match self.editing_quick_idx {
            Some(cur) if cur == idx => None,
            Some(cur) if cur > idx => Some(cur - 1),
            other => other,
        };
        self.persist_config();

        for new_ix in running_shifted {
            self.start_preset_timer(new_ix, cx);
        }
        self.set_status(
            format!("{} '{removed_name}'", self.i18n().preset_deleted()),
            false,
        );
        cx.notify();
    }

    pub fn undo_delete_preset(&mut self, cx: &mut Context<Self>) {
        let Some((idx, cmd)) = self.last_deleted_preset.take() else {
            return;
        };
        let insert_at = idx.min(self.config.quick_commands.len());
        let running_shifted: Vec<usize> = self
            .active_preset_timers
            .keys()
            .copied()
            .map(|k| if k >= insert_at { k + 1 } else { k })
            .collect();
        self.active_preset_timers.clear();

        self.config.quick_commands.insert(insert_at, cmd);
        if let Some(cur) = self.editing_quick_idx
            && cur >= insert_at
        {
            self.editing_quick_idx = Some(cur + 1);
        }
        self.persist_config();
        for new_ix in running_shifted {
            self.start_preset_timer(new_ix, cx);
        }
        self.set_status(self.i18n().preset_restored(), false);
        cx.notify();
    }

    pub fn duplicate_preset(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(mut copy) = self.config.quick_commands.get(idx).cloned() else {
            return;
        };
        copy.name = format!("{} (2)", copy.name);
        let insert_at = idx + 1;
        let running_shifted: Vec<usize> = self
            .active_preset_timers
            .keys()
            .copied()
            .map(|k| if k >= insert_at { k + 1 } else { k })
            .collect();
        self.active_preset_timers.clear();

        self.config.quick_commands.insert(insert_at, copy);
        if let Some(cur) = self.editing_quick_idx
            && cur >= insert_at
        {
            self.editing_quick_idx = Some(cur + 1);
        }
        self.persist_config();
        for new_ix in running_shifted {
            self.start_preset_timer(new_ix, cx);
        }
        cx.notify();
    }

    pub fn move_preset(&mut self, idx: usize, delta: isize, cx: &mut Context<Self>) {
        let len = self.config.quick_commands.len();
        if idx >= len {
            return;
        }
        let target = idx as isize + delta;
        if target < 0 || target >= len as isize {
            return;
        }
        let target = target as usize;
        let running_remapped: Vec<usize> = self
            .active_preset_timers
            .keys()
            .copied()
            .map(|k| {
                if k == idx {
                    target
                } else if k == target {
                    idx
                } else {
                    k
                }
            })
            .collect();
        self.active_preset_timers.clear();
        self.config.quick_commands.swap(idx, target);
        self.editing_quick_idx = match self.editing_quick_idx {
            Some(cur) if cur == idx => Some(target),
            Some(cur) if cur == target => Some(idx),
            other => other,
        };
        self.persist_config();
        for new_ix in running_remapped {
            self.start_preset_timer(new_ix, cx);
        }
        cx.notify();
    }

    pub fn restore_default_presets(&mut self, cx: &mut Context<Self>) {
        self.stop_all_preset_timers();
        self.editing_quick_idx = None;
        self.last_deleted_preset = None;
        self.config.quick_commands = default_quick_commands();
        self.persist_config();
        self.set_status(self.i18n().restore_default_presets(), false);
        cx.notify();
    }

    pub fn prompt_export_presets(&mut self, cx: &mut Context<Self>) {
        let Ok(json) = serde_json::to_string_pretty(&self.config.quick_commands) else {
            return;
        };
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let rx = cx.prompt_for_new_path(&dir, Some("txrx-presets.json"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(dest))) = rx.await else {
                return;
            };
            let dest_clone = dest.clone();
            let res = cx
                .background_spawn(async move { std::fs::write(&dest_clone, json.as_bytes()) })
                .await;
            let _ = this.update(cx, |ws, cx| {
                match res {
                    Ok(()) => {
                        ws.set_status(format!("Exported presets -> {}", dest.display()), false)
                    }
                    Err(err) => ws.set_status(format!("Export failed: {err}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn prompt_import_presets(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import Presets (.json)".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let parsed = cx
                .background_spawn(async move {
                    let raw = std::fs::read_to_string(&path)?;
                    let mut cmds: Vec<QuickCommand> = serde_json::from_str(&raw)
                        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
                    for c in &mut cmds {
                        c.interval_ms = c.interval_ms.clamp(10, 3_600_000);
                    }
                    Ok::<Vec<QuickCommand>, std::io::Error>(cmds)
                })
                .await;
            let _ = this.update(cx, |ws, cx| {
                match parsed {
                    Ok(cmds) => {
                        let count = cmds.len();
                        ws.config.quick_commands.extend(cmds);
                        ws.persist_config();
                        ws.set_status(format!("Imported {count} presets."), false);
                    }
                    Err(err) => ws.set_status(format!("Import failed: {err}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_quick_into_composer(
        &mut self,
        cmd: &QuickCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.tx_mode = cmd.mode;
        self.config.line_ending = cmd.line_ending;
        self.config.checksum = cmd.checksum;
        let placeholder = Self::tx_placeholder_for(cmd.mode, self.i18n());
        let payload = cmd.payload.clone();
        self.suppress_tx_change = true;
        self.tx_input.update(cx, |i, cx| {
            i.set_placeholder(placeholder, window, cx);
            i.set_value(payload, window, cx);
        });
        self.suppress_tx_change = false;
        self.tx_invalid = false;
    }

    pub(super) fn recall_history(
        &mut self,
        older: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let len = self.config.tx_history.len();
        if len == 0 {
            return;
        }
        let next_idx = match (self.history_cursor, older) {
            (None, true) => Some(0),
            (None, false) => None,
            (Some(i), true) => Some((i + 1).min(len - 1)),
            (Some(0), false) => None,
            (Some(i), false) => Some(i - 1),
        };
        self.history_cursor = next_idx;
        let text = next_idx
            .and_then(|i| self.config.tx_history.get(i).cloned())
            .unwrap_or_default();
        self.set_tx_text(text, window, cx);
    }

    pub fn toggle_periodic_send(&mut self, cx: &mut Context<Self>) {
        if self.periodic_active {
            self.stop_periodic_send();
            self.set_status("Timer stopped.", false);
            cx.notify();
            return;
        }

        if !self.connection.is_open() {
            self.set_status("Open port first.", true);
            cx.notify();
            return;
        }

        let raw = self.tx_input.read(cx).value().to_string();
        if raw.is_empty() {
            self.set_status("Enter payload for timer.", true);
            cx.notify();
            return;
        }
        if let Err(err) = build_tx_payload_encoded(
            &raw,
            self.config.tx_mode,
            self.config.encoding,
            self.config.line_ending,
            self.config.checksum,
            self.config.unescape_ascii,
        ) {
            self.tx_invalid = true;
            self.set_status(format!("{err}"), true);
            cx.notify();
            return;
        }

        let ms_txt = self.periodic_input.read(cx).value().trim().to_string();
        let Ok(ms) = ms_txt.parse::<u64>() else {
            self.periodic_invalid = true;
            self.set_status("Invalid interval (10..3600000 ms)", true);
            cx.notify();
            return;
        };
        if !(10..=3_600_000).contains(&ms) {
            self.periodic_invalid = true;
            self.set_status("Interval must be 10..3600000 ms", true);
            cx.notify();
            return;
        }

        self.periodic_invalid = false;
        self.config.periodic_interval_ms = ms;
        self.periodic_active = true;
        self.restart_periodic_timer(cx);
        self.set_status(format!("Loop: {ms} ms"), false);
        cx.notify();
    }

    pub(super) fn restart_periodic_timer(&mut self, cx: &mut Context<Self>) {
        let interval = Duration::from_millis(self.config.periodic_interval_ms.max(10));
        self._periodic_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                let keep_going = this
                    .update(cx, |ws, cx| {
                        if !ws.periodic_active || !ws.connection.is_open() {
                            ws.periodic_active = false;
                            cx.notify();
                            return false;
                        }
                        ws.transmit_composer_payload(cx);
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    pub(super) fn stop_periodic_send(&mut self) {
        self.periodic_active = false;
        self._periodic_task = None;
    }

    pub(super) fn load_editor_fields_for(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(cmd) = self.config.quick_commands.get(idx).cloned() {
            self.suppress_quick_change = true;
            self.quick_name_input
                .update(cx, |i, cx| i.set_value(cmd.name, window, cx));
            self.quick_payload_input
                .update(cx, |i, cx| i.set_value(cmd.payload, window, cx));
            self.quick_interval_input.update(cx, |i, cx| {
                i.set_value(cmd.interval_ms.to_string(), window, cx)
            });
            self.suppress_quick_change = false;
            self.quick_interval_invalid = false;
            self.editing_quick_idx = Some(idx);
        }
    }

    pub(super) fn toggle_quick_editor(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing_quick_idx == Some(idx) {
            self.editing_quick_idx = None;
            cx.notify();
            return;
        }
        self.load_editor_fields_for(idx, window, cx);
        cx.notify();
    }

    // =========================================================================
    // THREE-COLUMN GPUI-COMPONENT WORKBENCH RENDERERS
    // =========================================================================
}
