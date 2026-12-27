mod app;
mod branding;
mod commands;
mod models;
mod services;

use std::sync::Arc;

use app::AppContext;
use commands::*;
use tauri::Manager;

pub fn run_update_watchdog_if_requested() -> Option<i32> {
    services::update_guard::run_watchdog_if_requested()
}

pub fn run_relauncher_if_requested() -> Option<i32> {
    services::update_guard::run_relauncher_if_requested()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let update_notice = services::update_guard::Layout::current().ok().and_then(|layout| {
                services::update_guard::on_startup(&layout, &app.package_info().version.to_string())
            });

            #[cfg(desktop)]
            app.handle().plugin(
                tauri_plugin_global_shortcut::Builder::new()
                    .with_handler(|app, shortcut, event| {
                        if event.state() != tauri_plugin_global_shortcut::ShortcutState::Pressed {
                            return;
                        }
                        let Some(op) = app::media_key_op(shortcut) else {
                            return;
                        };
                        if let Some(context) = app.try_state::<Arc<AppContext>>() {
                            let context = context.inner().clone();
                            tauri::async_runtime::spawn(async move {
                                context.handle_media_key(op).await;
                            });
                        }
                    })
                    .build(),
            )?;
            #[cfg(windows)]
            services::audio_session::spawn_session_labeler();
            let context = Arc::new(AppContext::initialize(app.handle().clone())?);
            if let Some(notice) = update_notice {
                context.report_update_notice(notice);
            }
            context.start_background_services();
            app.manage(context);

            #[cfg(desktop)]
            {
                #[allow(unused_mut)]
                let mut player_builder = tauri::WebviewWindowBuilder::new(
                    app,
                    services::player_bridge::PLAYER_WINDOW_LABEL,
                    tauri::WebviewUrl::External("https://music.apple.com/".parse().unwrap()),
                )
                .title(format!("{} — Player Apple Music", branding::APP_NAME))
                .inner_size(1150.0, 820.0)
                .visible(false)
                .initialization_script(include_str!("scripts/player-bridge.js"))
                .initialization_script(include_str!("scripts/player-nav.js"))
                .initialization_script(include_str!("scripts/player-filter.js"));

                #[cfg(windows)]
                {
                    if let Some(args) = app
                        .config()
                        .app
                        .windows
                        .iter()
                        .find(|window| window.label == "main")
                        .and_then(|window| window.additional_browser_args.clone())
                    {
                        player_builder = player_builder.additional_browser_args(&args);
                    }
                }

                let player = player_builder.build()?;
                services::window_icon::keep_sharp(&player);

                let player_handle = player.clone();
                player.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = player_handle.hide();
                        services::player_bridge::set_player_rendering(&player_handle, false);
                    }
                });

                services::player_bridge::set_player_rendering(&player, false);

                #[cfg(windows)]
                let _ = player.with_webview(|webview| unsafe {
                    use webview2_com::Microsoft::Web::WebView2::Win32::{
                        ICoreWebView2Profile4, ICoreWebView2_13,
                        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
                        COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                    };
                    use windows::core::Interface;

                    let grant = (|| -> windows::core::Result<()> {
                        let core = webview.controller().CoreWebView2()?;
                        let webview13: ICoreWebView2_13 = core.cast()?;
                        let profile = webview13.Profile()?;
                        let profile4: ICoreWebView2Profile4 = profile.cast()?;
                        profile4.SetPermissionState(
                            COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
                            &windows::core::HSTRING::from("https://music.apple.com"),
                            COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                            None,
                        )
                    })();
                    if let Err(error) = grant {
                        eprintln!("audio device permission grant failed: {error}");
                    }
                });

                if let Some(main) = app.get_webview_window("main") {
                    services::window_icon::keep_sharp(&main);
                    let exit_handle = app.handle().clone();
                    main.on_window_event(move |event| {
                        if let tauri::WindowEvent::Destroyed = event {
                            if let Some(context) =
                                exit_handle.try_state::<Arc<AppContext>>().map(|c| c.inner().clone())
                            {
                                tauri::async_runtime::block_on(context.flush_pending_state());
                            }
                            exit_handle.exit(0);
                        }
                    });
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap_app,
            save_settings,
            connect_bot,
            disconnect_bot,
            enqueue_manual_request,
            remove_request,
            clear_queue,
            search_apple_music,
            open_track,
            run_probe,
            dispatch_next_request,
            approve_request,
            send_request_to_manual_review,
            export_diagnostics,
            reveal_data_folder,
            import_legacy_state,
            window_minimize,
            window_toggle_maximize,
            window_close,
            window_start_drag,
            player_bridge_report,
            player_show,
            player_hide,
            check_for_updates,
            install_update,
            open_overlay_preview,
            begin_twitch_sign_in,
            cancel_twitch_sign_in,
            open_twitch_sign_in_page,
            sign_out_twitch,
            dismiss_alert,
            report_problem,
            player_control,
            listen_start,
            listen_stop,
            listen_set_offset,
            save_pixgg_widget_url,
            approve_paid_request,
            dismiss_paid_request,
            set_requests_open,
            block_track,
            unblock_track,
            block_artist,
            unblock_artist,
            get_history,
            get_ranking,
            get_retrospective,
            set_retrospective_overlay,
            fetch_artwork_data_url,
            save_retrospective_png,
            get_control_token,
            regenerate_control_token
        ])
        .build(tauri::generate_context!())
        .expect("error while building Project Stage")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(context) = app.try_state::<Arc<AppContext>>() {
                    context.end_session();
                }
            }
        });
}
