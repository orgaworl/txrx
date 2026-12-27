#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use gpui::{
    App, Application, Bounds, Entity, Focusable, Menu, MenuItem, TitlebarOptions, WindowBounds,
    WindowOptions, prelude::*, px, size,
};
use gpui_component::Root;
use gpui_serial::app::{
    AddComposerToPresets, ClearTerminal, ExportTextLog, FocusFilterInput, OpenSettings, QuitApp,
    RefreshPortList, SerialWorkspace, SwitchWorkMode, ToggleConnection, ToggleLanguage,
    ToggleThemeMode, ZoomIn, ZoomOut, ZoomReset, bind_workspace_keys,
};
use gpui_serial::config::{WorkMode, WorkspaceConfig};

fn main() {
    Application::new()
        .with_assets(gpui_component_assets::Assets)
        .run(|cx: &mut App| {
            gpui_component::init(cx);
            bind_workspace_keys(cx);

            cx.on_action(|_: &QuitApp, cx| {
                cx.quit();
            });

            cx.set_menus(vec![
                Menu {
                    name: "GPUI Serial".into(),
                    items: vec![
                        MenuItem::action("Settings...", OpenSettings),
                        MenuItem::separator(),
                        MenuItem::action("Quit GPUI Serial", QuitApp),
                    ],
                },
                Menu {
                    name: "Edit".into(),
                    items: vec![MenuItem::action("Find in Log...", FocusFilterInput)],
                },
                Menu {
                    name: "Port".into(),
                    items: vec![
                        MenuItem::action("Open / Close Port", ToggleConnection),
                        MenuItem::action("Refresh Ports", RefreshPortList),
                        MenuItem::separator(),
                        MenuItem::action("Add Input to Quick Presets", AddComposerToPresets),
                        MenuItem::action("Save Log...", ExportTextLog),
                    ],
                },
                Menu {
                    name: "View".into(),
                    items: vec![
                        MenuItem::action("Zoom In", ZoomIn),
                        MenuItem::action("Zoom Out", ZoomOut),
                        MenuItem::action("Reset Font Size", ZoomReset),
                        MenuItem::separator(),
                        MenuItem::action("Switch Terminal / Framed Mode", SwitchWorkMode),
                        MenuItem::action("Toggle Light / Dark Theme", ToggleThemeMode),
                        MenuItem::action("Switch Chinese / English", ToggleLanguage),
                        MenuItem::separator(),
                        MenuItem::action("Clear", ClearTerminal),
                    ],
                },
            ]);

            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let saved_cfg = WorkspaceConfig::load();
            let bounds = Bounds::centered(
                None,
                size(
                    px(saved_cfg.window_width as f32),
                    px(saved_cfg.window_height as f32),
                ),
                cx,
            );
            let mut workspace_entity: Option<Entity<SerialWorkspace>> = None;

            let window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        window_min_size: Some(size(px(820.), px(480.))),
                        titlebar: Some(TitlebarOptions {
                            title: Some("GPUI Serial".into()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    |window, cx| {
                        let workspace = cx.new(|cx| SerialWorkspace::new(window, cx));
                        let initial_focus =
                            if workspace.read(cx).config.work_mode == WorkMode::Terminal {
                                workspace.read(cx).terminal_capture.focus_handle(cx)
                            } else {
                                workspace.read(cx).tx_input.focus_handle(cx)
                            };
                        window.focus(&initial_focus);
                        workspace_entity = Some(workspace.clone());
                        cx.new(|cx| Root::new(workspace, window, cx))
                    },
                )
                .expect("failed to open GPUI Serial main window");

            let _ = window.update(cx, |_, _, cx| {
                cx.activate(true);
            });

            let smoke_ms = std::env::var("GPUI_SERIAL_SMOKE_TEST_MS")
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                .or_else(|| {
                    std::env::args()
                        .any(|arg| arg == "--smoke-test")
                        .then_some(800)
                });

            if let (Some(ms), Some(ws)) = (smoke_ms, workspace_entity) {
                let _ = window.update(cx, |_, window, cx| {
                    ws.update(cx, |ws, cx| {
                        ws.persist_enabled = false;
                        ws.set_port_name(gpui_serial::serial::VIRTUAL_LOOPBACK_PORT, window, cx);
                        ws.connect_port(cx);
                    });
                });
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(ms / 2))
                        .await;
                    let _ = cx.update(|cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            ws.update(cx, |ws, cx| {
                                ws.set_tx_text("AT+GMR", window, cx);
                                ws.transmit_composer_payload(cx);
                            });
                        });
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(ms / 2))
                        .await;
                    let _ = cx.update(|cx| {
                        ws.update(cx, |ws, cx| ws.disconnect_port(cx));
                        cx.quit();
                    });
                })
                .detach();
            }
        });
}
