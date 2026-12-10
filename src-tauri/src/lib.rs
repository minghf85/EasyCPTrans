// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
use enigo::{Enigo, Key, KeyboardControllable};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, PhysicalPosition, WebviewWindowBuilder, WindowEvent,
};

mod app_icon;
mod commands;
mod db;
mod drag_out;
mod focus;
mod lan_sync;
mod memory;
mod ocr;
mod pipeline;
mod privacy;
mod process_stats;
mod shortcuts;
mod super_v;
mod sync;
mod win_key_hook;

static APP_EXITING: AtomicBool = AtomicBool::new(false);

/// Tray items whose label depends on application state.
struct TrayMenuState {
    recording_item: CheckMenuItem<tauri::Wry>,
}

/// A checked "记录剪贴板" entry rather than a Pause/Resume label pair: the
/// checkmark carries the state, so the text never has to change and the menu
/// reads as a plain switch.
pub(crate) fn update_tray_recording(app: &tauri::AppHandle, enabled: bool) {
    if let Some(state) = app.try_state::<TrayMenuState>() {
        let _ = state.recording_item.set_checked(enabled);
    }
}

/// Tray labels in the configured locale. Native menu text is fixed at build
/// time, so this is read once on startup.
fn tray_labels(locale: &str) -> (&'static str, &'static str) {
    match locale {
        "en" => ("Record clipboard", "Quit EasyCPTrans"),
        "zh-TW" => ("記錄剪貼簿", "結束 EasyCPTrans"),
        _ => ("记录剪贴板", "退出 EasyCPTrans"),
    }
}

pub(crate) fn simulate_paste_impl() {
    let mut enigo = Enigo::new();

    #[cfg(target_os = "macos")]
    {
        enigo.key_down(Key::Meta);
        enigo.key_click(Key::Layout('v'));
        enigo.key_up(Key::Meta);
    }

    #[cfg(not(target_os = "macos"))]
    {
        enigo.key_down(Key::Control);
        enigo.key_click(Key::Layout('v'));
        enigo.key_up(Key::Control);
    }
}

pub(crate) fn simulate_copy_impl() {
    let mut enigo = Enigo::new();

    #[cfg(target_os = "macos")]
    {
        enigo.key_down(Key::Meta);
        enigo.key_click(Key::Layout('c'));
        enigo.key_up(Key::Meta);
    }

    #[cfg(not(target_os = "macos"))]
    {
        enigo.key_down(Key::Control);
        enigo.key_click(Key::Layout('c'));
        enigo.key_up(Key::Control);
    }
}

#[cfg(target_os = "windows")]
fn cursor_position_physical() -> Option<(i32, i32)> {
    use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_ok() {
        Some((point.x, point.y))
    } else {
        None
    }
}

#[cfg(not(target_os = "windows"))]
fn cursor_position_physical() -> Option<(i32, i32)> {
    None
}

pub(crate) fn show_main_window_near_cursor<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "Main window not found".to_string())?;

    let size = window.outer_size().map_err(|e| e.to_string())?;
    let (mut next_x, mut next_y) = cursor_position_physical()
        .map(|(x, y)| (x + 16, y + 18))
        .unwrap_or((0, 0));

    if let Ok(monitors) = app.available_monitors() {
        for monitor in monitors {
            let position = monitor.position();
            let monitor_size = monitor.size();
            let left = position.x;
            let top = position.y;
            let right = left + monitor_size.width as i32;
            let bottom = top + monitor_size.height as i32;

            if next_x >= left && next_x <= right && next_y >= top && next_y <= bottom {
                next_x = next_x.clamp(left + 8, right - size.width as i32 - 8);
                next_y = next_y.clamp(top + 8, bottom - size.height as i32 - 8);
                break;
            }
        }
    }

    window
        .set_position(PhysicalPosition::new(next_x, next_y))
        .map_err(|e| e.to_string())?;
    // Remembered before the panel takes focus: this is the window the user was
    // typing in, and therefore the one a paste has to be sent back to.
    focus::remember_foreground_window(focus::native_handle(&window));
    memory::show_window(&window).map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn toggle_main_window_from_shortcut<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "Main window not found".to_string())?;

    let visible = window.is_visible().map_err(|e| e.to_string())?;
    let focused = window.is_focused().unwrap_or(false);

    if visible && focused {
        memory::hide_window(&window).map_err(|e| e.to_string())?;
        return Ok(());
    }

    show_main_window_near_cursor(app)
}

fn read_window_state(app: &tauri::AppHandle) -> Option<(f64, f64, f64, f64)> {
    let conf_path = app.path().app_data_dir().ok()?.join("config.json");
    let data = std::fs::read_to_string(conf_path).ok()?;
    let parsed = serde_json::from_str::<serde_json::Value>(&data).ok()?;
    let width = parsed.get("windowWidth")?.as_f64()?;
    let height = parsed.get("windowHeight")?.as_f64()?;
    let x = parsed.get("windowX")?.as_f64()?;
    let y = parsed.get("windowY")?.as_f64()?;
    Some((width, height, x, y))
}

/// Reads a boolean flag out of a saved config document.
fn flag_from_config_json(raw: &str, key: &str) -> Option<bool> {
    let parsed = serde_json::from_str::<serde_json::Value>(raw).ok()?;
    parsed.get(key)?.as_bool()
}

/// The same for the config on disk, for values the window needs at creation
/// time — before any front-end code has run.
fn read_saved_flag(app: &tauri::AppHandle, key: &str) -> Option<bool> {
    let conf_path = app.path().app_data_dir().ok()?.join("config.json");
    let data = std::fs::read_to_string(conf_path).ok()?;
    flag_from_config_json(&data, key)
}

fn sanitize_window_state(
    app: &tauri::AppHandle,
    width: f64,
    height: f64,
    x: f64,
    y: f64,
) -> (f64, f64, f64, f64) {
    let width = width.max(320.0);
    let height = height.max(220.0);

    let Ok(monitors) = app.available_monitors() else {
        return (width, height, x, y);
    };
    if monitors.is_empty() {
        return (width, height, x, y);
    }

    let saved_left = x;
    let saved_top = y;
    let saved_right = x + width;
    let saved_bottom = y + height;

    for monitor in &monitors {
        let work_area = monitor.work_area();
        let scale = monitor.scale_factor();
        let left = work_area.position.x as f64 / scale;
        let top = work_area.position.y as f64 / scale;
        let work_width = work_area.size.width as f64 / scale;
        let work_height = work_area.size.height as f64 / scale;
        let right = left + work_width;
        let bottom = top + work_height;

        let intersects =
            saved_right > left && saved_left < right && saved_bottom > top && saved_top < bottom;
        if intersects {
            let clamped_width = width.min(work_width.max(320.0));
            let clamped_height = height.min(work_height.max(220.0));
            let max_x = (right - clamped_width).max(left);
            let max_y = (bottom - clamped_height).max(top);
            return (
                clamped_width,
                clamped_height,
                x.clamp(left, max_x),
                y.clamp(top, max_y),
            );
        }
    }

    let fallback = &monitors[0];
    let work_area = fallback.work_area();
    let scale = fallback.scale_factor();
    let left = work_area.position.x as f64 / scale;
    let top = work_area.position.y as f64 / scale;
    let work_width = work_area.size.width as f64 / scale;
    let work_height = work_area.size.height as f64 / scale;
    let clamped_width = width.min(work_width.max(320.0));
    let clamped_height = height.min(work_height.max(220.0));
    let fallback_x = left + ((work_width - clamped_width) / 2.0).max(0.0);
    let fallback_y = top + ((work_height - clamped_height) / 2.0).max(0.0);

    (clamped_width, clamped_height, fallback_x, fallback_y)
}

fn create_main_window(app: &mut tauri::App) -> tauri::Result<()> {
    if app.get_webview_window("main").is_some() {
        return Ok(());
    }

    let Some(base_config) = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .cloned()
    else {
        return Err(tauri::Error::WindowLabelAlreadyExists("main".into()));
    };

    let mut window_config = base_config;
    if let Some((width, height, x, y)) = read_window_state(app.handle()) {
        let (width, height, x, y) = sanitize_window_state(app.handle(), width, height, x, y);
        println!(
            "Restoring window state (logical): width={}, height={}, x={}, y={}",
            width, height, x, y
        );
        window_config.width = width;
        window_config.height = height;
        window_config.x = Some(x);
        window_config.y = Some(y);
        window_config.center = false;
    }

    window_config.visible = true;
    // Tauri routes file drops through the native layer by default, which on
    // Windows suppresses every HTML5 drag event in the webview. The panel needs
    // DOM drag-and-drop for dropping extracted matches back onto the strip, and
    // inbound OS file drops are not a feature here.
    window_config.drag_drop_enabled = false;
    // Applied at creation so a pinned panel comes back pinned. Waiting for the
    // front-end to read the config would leave the window unpinned until then,
    // and unpinned for good if that read failed.
    window_config.always_on_top = read_saved_flag(app.handle(), "alwaysOnTop").unwrap_or(false);
    WebviewWindowBuilder::from_config(app.handle(), &window_config)?.build()?;
    Ok(())
}

pub(crate) fn save_window_state(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let Ok(size) = window.inner_size() else {
        return;
    };
    let Ok(position) = window.outer_position() else {
        return;
    };
    let Ok(scale_factor) = window.scale_factor() else {
        return;
    };
    let logical_size = size.to_logical::<f64>(scale_factor);
    let logical_position = position.to_logical::<f64>(scale_factor);
    let conf_path = match app.path().app_data_dir() {
        Ok(dir) => dir.join("config.json"),
        Err(_) => return,
    };

    let mut parsed = std::fs::read_to_string(&conf_path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}));

    parsed["windowWidth"] = serde_json::json!(logical_size.width);
    parsed["windowHeight"] = serde_json::json!(logical_size.height);
    parsed["windowX"] = serde_json::json!(logical_position.x);
    parsed["windowY"] = serde_json::json!(logical_position.y);

    if let Ok(serialized) = serde_json::to_string_pretty(&parsed) {
        let _ = std::fs::write(&conf_path, serialized);
        println!(
            "Saved window state (logical): width={}, height={}, x={}, y={}",
            logical_size.width, logical_size.height, logical_position.x, logical_position.y
        );
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let app_data = app.path().app_data_dir().unwrap();
            std::fs::create_dir_all(&app_data).ok();
            println!("APP DATA DIR: {:?}", app_data);

            let conf_path = app_data.join("config.json");
            let mut custom_cache_path = None;
            if let Ok(data) = std::fs::read_to_string(&conf_path) {
                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&data) {
                    if let Some(cp) = parsed.get("cachePath").and_then(|s| s.as_str()) {
                        if !cp.is_empty() {
                            custom_cache_path = Some(std::path::PathBuf::from(cp));
                        }
                    }
                }
            }

            let final_db_dir = if let Some(ref cp) = custom_cache_path {
                std::fs::create_dir_all(cp).ok();
                cp.clone()
            } else {
                app_data.clone()
            };

            let db_path = final_db_dir.join("clipboard.db");
            let (pool, migration) = tauri::async_runtime::block_on(async {
                let pool = db::open_pool(&db_path).await?;
                db::ensure_schema(&pool).await?;
                let migration = db::check_and_migrate(&pool, &db_path).await?;
                Ok::<_, sqlx::Error>((pool, migration))
            })?;
            if migration.pending {
                println!(
                    "[EasyCPTrans] Legacy database detected ({} items): waiting for user consent before migrating.",
                    migration.item_count
                );
            }
            app.manage(db::AppState {
                pool,
                ingest_lock: tokio::sync::Mutex::new(()),
                migration_pending: std::sync::atomic::AtomicBool::new(migration.pending),
                db_path: db_path.clone(),
            });
            app.manage(lan_sync::LanSyncState::new());

            let _ = tauri::async_runtime::block_on(async {
                let count = sqlx::query_scalar::<_, i64>("SELECT COUNT(1) FROM clipboard_items")
                    .fetch_one(&app.state::<db::AppState>().pool)
                    .await
                    .unwrap_or(0);
                println!("Clipboard rows on startup: {}", count);
            });

            create_main_window(app)?;

            let shortcut_report = shortcuts::register_shortcuts(
                app.handle(),
                &commands::read_app_config(app.handle()),
            );
            if !shortcut_report.failed.is_empty() {
                println!(
                    "[EasyCPTrans] Some shortcuts were not registered on startup: {:?}",
                    shortcut_report
                        .failed
                        .iter()
                        .map(|item| format!("{} => {}", item.shortcut, item.reason))
                        .collect::<Vec<_>>()
                );
            }

            lan_sync::initialize_lan_sync(app.handle());

            let (recording_label, quit_label) =
                tray_labels(&commands::read_app_config(app.handle()).locale);
            let recording_item = CheckMenuItem::with_id(
                app,
                "toggle-recording",
                recording_label,
                true,
                commands::read_app_config(app.handle()).recording_enabled,
                None::<&str>,
            )?;
            let quit_item = MenuItem::with_id(app, "quit", quit_label, true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&recording_item, &quit_item])?;

            TrayIconBuilder::new()
                .icon(
                    app.default_window_icon()
                        .cloned()
                        .ok_or("default window icon is missing")?,
                )
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle-recording" => {
                        let enabled = commands::read_app_config(app).recording_enabled;
                        if let Err(err) = commands::apply_recording_enabled(app, !enabled) {
                            println!("[EasyCPTrans] Failed to toggle recording: {}", err);
                        }
                    }
                    "quit" => {
                        APP_EXITING.store(true, Ordering::SeqCst);
                        save_window_state(app);
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.close();
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(window) = tray.app_handle().get_webview_window("main") {
                            let _ = memory::show_window(&window);
                            let _ = window.set_focus();
                        }
                    }
                })
                .build(app)?;

            app.manage(TrayMenuState { recording_item });

            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    shortcuts::handle_plugin_shortcut(app, shortcut, event);
                })
                .build(),
        )
        .plugin(tauri_plugin_clipboard_x::init())
        .plugin(tauri_plugin_opener::init())
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if APP_EXITING.load(Ordering::SeqCst) {
                    return;
                }
                api.prevent_close();
                // `WindowEvent` hands us a `Window`, not a `WebviewWindow`; the
                // deferred trim looks the webview up by label and also lowers
                // WebView2's memory target once the panel is actually hidden.
                let _ = window.hide();
                memory::schedule_idle_trim(window.app_handle().clone());
            }
        })
        .invoke_handler(tauri::generate_handler![
            memory::hide_main_window,
            focus::paste_to_previous_window,
            commands::ingest_clipboard,
            commands::read_clipboard_files,
            commands::get_active_window,
            app_icon::get_active_window_info,
            app_icon::get_app_icon,
            drag_out::start_drag_out,
            drag_out::native_drag_file,
            commands::stage_image_for_drag,
            commands::validate_tag_pattern,
            commands::preview_tag_pattern,
            commands::is_paste_shortcut_down,
            commands::load_history,
            commands::get_text_item,
            commands::get_image_content,
            commands::get_copy_events,
            commands::get_tag_summary,
            commands::rename_tag_everywhere,
            commands::set_recording_enabled,
            commands::get_windows_clipboard_history,
            commands::set_windows_clipboard_history,
            commands::get_migration_status,
            commands::apply_migration,
            commands::quit_app,
            commands::get_privacy_status,
            commands::set_privacy_password,
            commands::protect_item,
            commands::unprotect_item,
            commands::toggle_pin,
            commands::delete_item,
            commands::set_tags,
            commands::rename_device_tag,
            commands::mark_used,
            commands::update_text_item,
            commands::create_stack_text_item,
            commands::translate_selected_text,
            commands::translate_text_api,
            ocr::ocr_image_item,
            ocr::list_ocr_languages,
            ocr::set_ocr_text,
            ocr::create_text_item_from_ocr,
            process_stats::get_process_stats,
            commands::convert_ecdict_csv_to_sqlite,
            commands::save_temp_image,
            commands::read_image_as_data_url,
            commands::get_config,
            commands::set_config,
            shortcuts::refresh_global_shortcuts,
            shortcuts::probe_shortcut_available,
            shortcuts::sync_queue_state,
            super_v::super_v_status,
            super_v::disable_super_v_hotkey,
            super_v::restart_system,
            sync::trigger_sync,
            sync::verify_webdav,
            lan_sync::lan_sync_status,
            lan_sync::set_lan_sync_enabled,
            lan_sync::trigger_lan_sync,
            lan_sync::generate_lan_pairing_code_command
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::flag_from_config_json;

    #[test]
    fn reads_a_boolean_flag() {
        let raw = r#"{"alwaysOnTop":true,"pageSize":50}"#;
        assert_eq!(flag_from_config_json(raw, "alwaysOnTop"), Some(true));
    }

    #[test]
    fn reads_a_false_flag_rather_than_reporting_it_missing() {
        // The distinction matters: `None` falls back to a default, and a window
        // created on the wrong default is exactly the bug this guards.
        assert_eq!(flag_from_config_json(r#"{"alwaysOnTop":false}"#, "alwaysOnTop"), Some(false));
    }

    #[test]
    fn ignores_a_flag_of_the_wrong_type() {
        assert_eq!(flag_from_config_json(r#"{"alwaysOnTop":"yes"}"#, "alwaysOnTop"), None);
    }

    #[test]
    fn tolerates_a_missing_key_or_broken_document() {
        assert_eq!(flag_from_config_json("{}", "alwaysOnTop"), None);
        assert_eq!(flag_from_config_json("not json", "alwaysOnTop"), None);
    }
}
