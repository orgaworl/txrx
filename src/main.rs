#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use gpui_kit::{
    App, Bounds, Focusable, Menu, MenuItem, TitlebarOptions, WindowBounds, WindowOptions,
    prelude::*, px, size,
};
use txrx::app::{
    AddComposerToPresets, CheckUpdates, ClearTerminal, CloseTab, ExportTextLog, FocusFilterInput,
    NewTab, NextTab, OpenSettings, OpenShortcuts, PrevTab, QuitApp, RefreshPortList, SearchNext,
    SearchPrev, SwitchWorkMode, TabWorkbench, ToggleConnection, ToggleLanguage, ToggleLeftPanel,
    ToggleLiveLog, ToggleRightPanel, ToggleThemeMode, ZoomIn, ZoomOut, ZoomReset,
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

    txrx::updater::cleanup_stale_update_files();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            bind_workspace_keys(cx);

            cx.on_action(|_: &QuitApp, cx| {
                cx.quit();
            });

            cx.set_menus(vec![
                Menu {
                    name: "txrx".into(),
                    items: vec![
                        MenuItem::action("Settings...", OpenSettings),
                        MenuItem::action("Check for Updates...", CheckUpdates),
                        MenuItem::separator(),
                        MenuItem::action("Quit txrx", QuitApp),
                    ],
                    disabled: false,
                },
                Menu {
                    name: "Edit".into(),
                    items: vec![
                        MenuItem::action("Find in Log...", FocusFilterInput),
                        MenuItem::action("Find Next", SearchNext),
                        MenuItem::action("Find Previous", SearchPrev),
                    ],
                    disabled: false,
                },
                Menu {
                    name: "Port".into(),
                    items: vec![
                        MenuItem::action("New Tab", NewTab),
                        MenuItem::action("Close Tab", CloseTab),
                        MenuItem::action("Next Tab", NextTab),
                        MenuItem::action("Previous Tab", PrevTab),
                        MenuItem::separator(),
                        MenuItem::action("Open / Close Port", ToggleConnection),
                        MenuItem::action("Refresh Ports", RefreshPortList),
                        MenuItem::separator(),
                        MenuItem::action("Add Input to Quick Presets", AddComposerToPresets),
                        MenuItem::action("Save Log...", ExportTextLog),
                        MenuItem::action("Start / Stop Live Disk Log...", ToggleLiveLog),
                    ],
                    disabled: false,
                },
                Menu {
                    name: "View".into(),
                    items: vec![
                        MenuItem::action("Toggle Left Config Sidebar", ToggleLeftPanel),
                        MenuItem::action("Toggle Right Quick-Send Sidebar", ToggleRightPanel),
                        MenuItem::separator(),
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
                    disabled: false,
                },
                Menu {
                    name: "Help".into(),
                    items: vec![
                        MenuItem::action("Keyboard Shortcuts...", OpenShortcuts),
                        MenuItem::action("Check for Updates...", CheckUpdates),
                    ],
                    disabled: false,
                },
            ]);

            cx.on_window_closed(|cx, _| {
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
            let cli_for_win = cli.clone();
            let smoke_ms = cli.smoke_test_ms;

            let open_task = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(900.), px(580.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("txrx".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let bench = cx.new(|cx| TabWorkbench::new(&cli_for_win, window, cx));
                    let active = bench.read(cx).active_workspace();
                    let initial_focus = if active.read(cx).config.work_mode == WorkMode::Terminal {
                        active.read(cx).terminal_capture.focus_handle(cx)
                    } else {
                        active.read(cx).tx_input.focus_handle(cx)
                    };
                    window.focus(&initial_focus, cx);
                    bench
                },
            );

            cx.spawn(async move |cx| {
                let (window, bench) = match open_task.await {
                    Ok(pair) => pair,
                    Err(err) => {
                        eprintln!("txrx: failed to open main window: {err}");
                        cx.update(|cx| cx.quit());
                        return;
                    }
                };

                cx.update(|cx| {
                    let _ = window.update(cx, |_, _, cx| {
                        cx.activate(true);
                    });

                    #[cfg(target_os = "macos")]
                    set_macos_dock_icon();
                });

                if let Some(ms) = smoke_ms {
                    let ws = cx.update(|cx| bench.read(cx).active_workspace());
                    cx.update(|cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            ws.update(cx, |ws, cx| {
                                ws.persist_enabled = false;
                                ws.set_port_name(txrx::serial::VIRTUAL_LOOPBACK_PORT, window, cx);
                                ws.connect_port(cx);
                            });
                        });
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(ms / 2))
                        .await;
                    cx.update(|cx| {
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
                    cx.update(|cx| {
                        ws.update(cx, |ws, cx| ws.disconnect_port(cx));
                        cx.quit();
                    });
                }
            })
            .detach();
        });
}

/// Sets the macOS Dock & `Cmd+Tab` application icon at runtime so bare binaries
/// launched via `cargo run` or CLI display the `txrx` icon instead of the generic terminal icon.
#[cfg(target_os = "macos")]
fn set_macos_dock_icon() {
    use std::ffi::{c_char, c_void};

    const ICON_PNG: &[u8] = include_bytes!("../assets/icons/txrx-256.png");

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }

    type MsgSend0 = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
    type MsgSend1 = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> *mut c_void;
    type MsgSend1Void = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);
    type MsgSend0Void = unsafe extern "C" fn(*mut c_void, *mut c_void);
    type MsgSendBytes =
        unsafe extern "C" fn(*mut c_void, *mut c_void, *const u8, usize) -> *mut c_void;

    unsafe {
        let send0: MsgSend0 = std::mem::transmute(objc_msgSend as *const c_void);
        let send1: MsgSend1 = std::mem::transmute(objc_msgSend as *const c_void);
        let send1_void: MsgSend1Void = std::mem::transmute(objc_msgSend as *const c_void);
        let send0_void: MsgSend0Void = std::mem::transmute(objc_msgSend as *const c_void);
        let send_bytes: MsgSendBytes = std::mem::transmute(objc_msgSend as *const c_void);

        let ns_data_cls = objc_getClass(c"NSData".as_ptr());
        let ns_image_cls = objc_getClass(c"NSImage".as_ptr());
        let ns_app_cls = objc_getClass(c"NSApplication".as_ptr());
        if ns_data_cls.is_null() || ns_image_cls.is_null() || ns_app_cls.is_null() {
            return;
        }

        let sel_data = sel_registerName(c"dataWithBytes:length:".as_ptr());
        let data = send_bytes(ns_data_cls, sel_data, ICON_PNG.as_ptr(), ICON_PNG.len());
        if data.is_null() {
            return;
        }

        let sel_alloc = sel_registerName(c"alloc".as_ptr());
        let sel_init_data = sel_registerName(c"initWithData:".as_ptr());
        let img_alloc = send0(ns_image_cls, sel_alloc);
        let image = send1(img_alloc, sel_init_data, data);
        if image.is_null() {
            return;
        }

        let sel_shared_app = sel_registerName(c"sharedApplication".as_ptr());
        let sel_set_icon = sel_registerName(c"setApplicationIconImage:".as_ptr());
        let app = send0(ns_app_cls, sel_shared_app);
        if !app.is_null() {
            send1_void(app, sel_set_icon, image);
        }

        let sel_release = sel_registerName(c"release".as_ptr());
        send0_void(image, sel_release);
    }
}
