//! CIO Server Manager — point d'entrée Tauri.

pub mod commands;
pub mod config;
pub mod detect;
pub mod error;
pub mod health;
pub mod logs;
pub mod manager;
pub mod platform;
pub mod secrets;
pub mod services;
pub mod sysmon;

use manager::{Event, Manager, Notifier, Overview};
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager as _, RunEvent, WindowEvent};

struct TauriNotifier(AppHandle);

impl Notifier for TauriNotifier {
    fn emit_overview(&self, o: &Overview) {
        let _ = self.0.emit("overview", o);
        if let Some(tray) = self.0.tray_by_id("main") {
            let t = &o.totals;
            let _ = tray.set_tooltip(Some(format!(
                "CIO Server Manager — {}/{} démarré(s){}",
                t.running,
                t.total,
                if t.errors > 0 { format!(", {} en erreur", t.errors) } else { String::new() }
            )));
        }
    }
    fn emit_logs(&self, lines: &[logs::LogLine]) {
        let _ = self.0.emit("logs", lines);
    }
    fn emit_event(&self, e: &Event) {
        let _ = self.0.emit("event", e);
    }
    fn notify(&self, title: &str, body: &str) {
        use tauri_plugin_notification::NotificationExt;
        let _ = self.0.notification().builder().title(title).body(body).show();
    }
}

pub fn apply_launch_at_login(app: &AppHandle, enabled: bool) -> error::AppResult<()> {
    use tauri_plugin_autostart::ManagerExt;
    let al = app.autolaunch();
    let r = if enabled { al.enable() } else { al.disable() };
    r.map_err(|e| error::AppError::Process(format!("lancement à l'ouverture de session : {e}")))
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Afficher CIO Server Manager", true, None::<&str>)?;
    let start_all = MenuItem::with_id(app, "start_all", "Démarrer tous les services", true, None::<&str>)?;
    let stop_all = MenuItem::with_id(app, "stop_all", "Arrêter tous les services", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &sep, &start_all, &stop_all, &sep2, &quit])?;
    let mut b = TrayIconBuilder::with_id("main")
        .tooltip("CIO Server Manager")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, ev| {
            let m = app.state::<Arc<Manager>>().inner().clone();
            match ev.id.as_ref() {
                "show" => show_main(app),
                "start_all" => {
                    if let Err(e) = m.start_all(false) {
                        m.event(None, "error", e.to_string());
                    }
                }
                "stop_all" => {
                    if let Err(e) = m.stop_all(false) {
                        m.event(None, "error", e.to_string());
                    }
                }
                "quit" => {
                    let app = app.clone();
                    std::thread::spawn(move || {
                        m.shutdown();
                        app.exit(0);
                    });
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                if !cfg!(target_os = "macos") {
                    show_main(tray.app_handle());
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(app)?;
    Ok(())
}

/// Barre de menus de l'application, en français (raccourcis standard conservés).
fn french_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    use tauri::menu::{AboutMetadata, Submenu};
    let name = "CIO Server Manager";
    let app_menu = Submenu::with_items(
        app,
        name,
        true,
        &[
            &PredefinedMenuItem::about(app, Some(&format!("À propos de {name}")), Some(AboutMetadata::default()))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, Some(&format!("Masquer {name}")))?,
            &PredefinedMenuItem::hide_others(app, Some("Masquer les autres"))?,
            &PredefinedMenuItem::show_all(app, Some("Tout afficher"))?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "app_quit", format!("Quitter {name}"), true, Some("CmdOrCtrl+Q"))?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Édition",
        true,
        &[
            &PredefinedMenuItem::undo(app, Some("Annuler"))?,
            &PredefinedMenuItem::redo(app, Some("Rétablir"))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, Some("Couper"))?,
            &PredefinedMenuItem::copy(app, Some("Copier"))?,
            &PredefinedMenuItem::paste(app, Some("Coller"))?,
            &PredefinedMenuItem::select_all(app, Some("Tout sélectionner"))?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        "Fenêtre",
        true,
        &[&PredefinedMenuItem::minimize(app, Some("Réduire"))?, &PredefinedMenuItem::close_window(app, Some("Fermer la fenêtre"))?],
    )?;
    Menu::with_items(app, &[&app_menu, &edit, &window])
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .menu(french_menu)
        .on_menu_event(|app, ev| {
            if ev.id.as_ref() == "app_quit" {
                let app = app.clone();
                let m = app.state::<Arc<Manager>>().inner().clone();
                std::thread::spawn(move || {
                    m.shutdown();
                    app.exit(0);
                });
            }
        })
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .setup(|app| {
            let dir = app.path().app_config_dir().expect("dossier de configuration");
            std::fs::create_dir_all(&dir)?;
            let m = Manager::new(dir);
            m.set_notifier(Arc::new(TauriNotifier(app.handle().clone())));
            app.manage(m.clone());
            build_tray(app.handle())?;

            // Lancement à l'ouverture de session : synchronise le réglage avec le système.
            let want = m.config.read().general.launch_at_login;
            {
                use tauri_plugin_autostart::ManagerExt;
                if app.autolaunch().is_enabled().unwrap_or(false) != want {
                    let _ = apply_launch_at_login(app.handle(), want);
                }
            }
            if std::env::args().any(|a| a == "--minimized") {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }

            m.tick();
            m.run_monitor();
            m.event(None, "info", "CIO Server Manager démarré");
            // Agents launchd des services 4D en mode « service » : alignés sur la configuration.
            m.manage_agents.store(true, std::sync::atomic::Ordering::SeqCst);
            {
                let m = m.clone();
                std::thread::spawn(move || m.reconcile_agents());
            }
            if m.config.read().general.autostart_services_on_launch {
                let m2 = m.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    if let Err(e) = m2.start_all(true) {
                        m2.event(None, "error", format!("Démarrage automatique : {e}"));
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, ev| {
            if let WindowEvent::CloseRequested { api, .. } = ev {
                let m = window.app_handle().state::<Arc<Manager>>();
                if m.config.read().general.minimize_to_tray {
                    // Réduction dans la zone de notification : les services continuent de tourner.
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_overview,
            commands::agent_status,
            commands::list_4d_windows_services,
            commands::get_config,
            commands::save_config,
            commands::set_active_profile,
            commands::list_backups,
            commands::restore_backup,
            commands::import_config,
            commands::export_config,
            commands::new_service,
            commands::validate_service,
            commands::service_details,
            commands::start_service,
            commands::stop_service,
            commands::restart_service,
            commands::force_stop_service,
            commands::reload_service,
            commands::test_service_config,
            commands::start_all,
            commands::stop_all,
            commands::restart_all,
            commands::list_ports,
            commands::check_port,
            commands::get_logs,
            commands::clear_logs,
            commands::export_logs,
            commands::rotate_logs,
            commands::get_events,
            commands::clear_events,
            commands::open_service_url,
            commands::open_service_folder,
            commands::open_config_file,
            commands::open_data_dir,
            commands::set_secret,
            commands::has_secret,
            commands::test_db_connection,
            commands::detect_paths,
            commands::resolve_app_version,
            commands::app_info,
            commands::check_update,
            commands::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("erreur au démarrage de l'application");

    app.run(|handle, ev| {
        if let RunEvent::ExitRequested { .. } | RunEvent::Exit = ev {
            if let Some(m) = handle.try_state::<Arc<Manager>>() {
                // N'arrête les services que si l'option « Arrêter les services à la fermeture » est active.
                m.shutdown();
            }
        }
    });
}
