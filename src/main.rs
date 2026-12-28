#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use gpui::{
    App, Application, Bounds, Entity, Focusable, Menu, MenuItem, TitlebarOptions, WindowBounds,
    WindowOptions, prelude::*, px, size,
};
use gpui_component::Root;
use txrx::app::{
    AddComposerToPresets, ClearTerminal, CloseTab, ExportTextLog, FocusFilterInput, NewTab,
    OpenSettings, QuitApp, RefreshPortList, SwitchWorkMode, TabWorkbench, ToggleConnection,
    ToggleLanguage, ToggleLiveLog, ToggleThemeMode, ZoomIn, ZoomOut, ZoomReset,
    bind_workspace_keys,
};
use txrx::cli::CliOptions;
use txrx::config::{WorkMode, WorkspaceConfig};

fn main() {
    let cli = match CliOptions::parse_env() {
        Ok(opts) => opts,
        Err(err) => {
            eprintln!("txrx: {err}\nRun 'txrx --help' for usage.");
            std::process::exit(2);
        }
    };
    if cli.show_help {
        print!("{}", CliOptions::help_text());
        return;
    }
    if cli.show_version {
        println!("{}", CliOptions::version_text());
        return;
    }

    Application::new()
        .with_assets(gpui_component_assets::Assets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            bind_workspace_keys(cx);

            cx.on_action(|_: &QuitApp, cx| {
                cx.quit();
            });

            cx.set_menus(vec![
                Menu {
                    name: "txrx".into(),
                    items: vec![
                        MenuItem::action("Settings...", OpenSettings),
                        MenuItem::separator(),
                        MenuItem::action("Quit txrx", QuitApp),
                    ],
                },
                Menu {
                    name: "Edit".into(),
                    items: vec![MenuItem::action("Find in Log...", FocusFilterInput)],
                },
                Menu {
                    name: "Port".into(),
                    items: vec![
                        MenuItem::action("New Tab", NewTab),
                        MenuItem::action("Close Tab", CloseTab),
                        MenuItem::separator(),
                        MenuItem::action("Open / Close Port", ToggleConnection),
                        MenuItem::action("Refresh Ports", RefreshPortList),
                        MenuItem::separator(),
                        MenuItem::action("Add Input to Quick Presets", AddComposerToPresets),
                        MenuItem::action("Save Log...", ExportTextLog),
                        MenuItem::action("Start / Stop Live Disk Log...", ToggleLiveLog),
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
            let mut workbench_entity: Option<Entity<TabWorkbench>> = None;
            let cli_for_win = cli.clone();

            let window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        window_min_size: Some(size(px(820.), px(480.))),
                        titlebar: Some(TitlebarOptions {
                            title: Some("txrx".into()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    |window, cx| {
                        let bench = cx.new(|cx| TabWorkbench::new(&cli_for_win, window, cx));
                        let active = bench.read(cx).active_workspace();
                        let initial_focus =
                            if active.read(cx).config.work_mode == WorkMode::Terminal {
                                active.read(cx).terminal_capture.focus_handle(cx)
                            } else {
                                active.read(cx).tx_input.focus_handle(cx)
                            };
                        window.focus(&initial_focus);
                        workbench_entity = Some(bench.clone());
                        cx.new(|cx| Root::new(bench, window, cx))
                    },
                )
                .expect("failed to open txrx main window");

            let _ = window.update(cx, |_, _, cx| {
                cx.activate(true);
            });

            if let (Some(ms), Some(bench)) = (cli.smoke_test_ms, workbench_entity) {
                let ws = bench.read(cx).active_workspace();
                let _ = window.update(cx, |_, window, cx| {
                    ws.update(cx, |ws, cx| {
                        ws.persist_enabled = false;
                        ws.set_port_name(txrx::serial::VIRTUAL_LOOPBACK_PORT, window, cx);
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
