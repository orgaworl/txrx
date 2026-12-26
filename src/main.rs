#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use gpui::{
    App, Application, Bounds, Focusable, Menu, MenuItem, TitlebarOptions, WindowBounds,
    WindowOptions, prelude::*, px, size,
};
use gpui_serial::app::{
    ClearTerminal, ExportTextLog, QuitApp, RefreshPortList, SerialWorkspace, SwitchWorkMode,
    ToggleConnection, ToggleLanguage, ToggleThemeMode, bind_workspace_keys,
};
use gpui_serial::config::WorkMode;
use gpui_serial::text_input::bind_text_input_keys;

fn main() {
    Application::new().run(|cx: &mut App| {
        bind_text_input_keys(cx);
        bind_workspace_keys(cx);

        cx.on_action(|_: &QuitApp, cx| {
            cx.quit();
        });

        cx.set_menus(vec![
            Menu {
                name: "GPUI Serial".into(),
                items: vec![MenuItem::action("Quit GPUI Serial", QuitApp)],
            },
            Menu {
                name: "Port".into(),
                items: vec![
                    MenuItem::action("Open / Close Port", ToggleConnection),
                    MenuItem::action("Refresh Ports", RefreshPortList),
                    MenuItem::separator(),
                    MenuItem::action("Save Log...", ExportTextLog),
                ],
            },
            Menu {
                name: "View".into(),
                items: vec![
                    MenuItem::action("Switch Direct / Terminal Mode", SwitchWorkMode),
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

        let bounds = Bounds::centered(None, size(px(960.), px(600.)), cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(680.), px(420.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("GPUI Serial".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let workspace = cx.new(SerialWorkspace::new);
                    let initial_focus = if workspace.read(cx).config.work_mode == WorkMode::Terminal
                    {
                        workspace.read(cx).terminal_capture.focus_handle(cx)
                    } else {
                        workspace.read(cx).tx_input.focus_handle(cx)
                    };
                    window.focus(&initial_focus);
                    workspace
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

        if let Some(ms) = smoke_ms {
            let _ = window.update(cx, |ws, _, cx| {
                ws.persist_enabled = false;
                ws.port_input.update(cx, |i, cx| {
                    i.set_text(gpui_serial::serial::VIRTUAL_LOOPBACK_PORT, cx)
                });
                ws.connect_port(cx);
            });
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(ms / 2))
                    .await;
                let _ = cx.update(|cx| {
                    let _ = window.update(cx, |ws, _, cx| {
                        ws.tx_input.update(cx, |i, cx| i.set_text("AT+GMR", cx));
                        ws.transmit_composer_payload(cx);
                    });
                });
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(ms / 2))
                    .await;
                let _ = cx.update(|cx| {
                    let _ = window.update(cx, |ws, _, cx| ws.disconnect_port(cx));
                    cx.quit();
                });
            })
            .detach();
        }
    });
}
