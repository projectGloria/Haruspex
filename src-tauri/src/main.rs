#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_icons;
mod cli;
mod commands;
mod state;
mod vscode_icon;

use std::sync::Mutex;

use clap::Parser;
use cli::Cli;
use state::AppSession;
use tauri::Manager;

fn attach_parent_console() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let wants_help_or_version = args.iter().any(|a| {
        matches!(
            a.as_str(),
            "-h" | "--help" | "-V" | "--version" | "help"
        )
    });

    if wants_help_or_version {
        attach_parent_console();
    }

    let parsed = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            attach_parent_console();
            e.exit();
        }
    };

    if let Some(cmd) = parsed.command {
        attach_parent_console();
        let code = cli::run_cli(cmd);
        std::process::exit(code);
    }

    let launch_target = parsed.target.map(|p| p.to_string_lossy().to_string());
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(AppSession::new(launch_target)))
        .setup(|app| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_launch_target,
            commands::open_file,
            commands::get_resource_preview,
            commands::get_resource_hex_slice,
            commands::search_resource_bytes,
            commands::stage_replace_icon,
            commands::stage_replace_all_icons,
            commands::detect_app_icons,
            commands::apply_vscode_ui_icon,
            commands::stage_update_version,
            commands::stage_update_manifest,
            commands::stage_update_string_table,
            commands::stage_replace_raw,
            commands::stage_add_resource,
            commands::stage_clone_language,
            commands::stage_delete_resource,
            commands::revert_resource,
            commands::undo_staged_edit,
            commands::get_staged_changes,
            commands::export_resource,
            commands::save_document,
            commands::start_bulk_scan,
            commands::cancel_bulk_scan,
            commands::export_bulk_items,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ResForge");
}
