//! Single-program DeskPilot AI Linux binary: opens the GUI with no arguments,
//! or runs CLI subcommands (doctor, self-check, run, --version, ...) when given arguments.
#[allow(dead_code)]
#[path = "../../src/main.rs"]
mod commands;

mod activity;
mod confirm;
mod engine;
mod front;
mod journal;
mod replay;
mod model;
mod pill;
mod session;
mod sound;
mod teach;
mod theme;
mod ui;
mod voice;
mod watchdog;

use deskpilot_app_core::state::default_path;
use model::{APP_VERSION, should_launch_gui};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if !should_launch_gui(&args) {
        return commands::run_command().into();
    }

    #[cfg(target_os = "linux")]
    if std::env::var("DISPLAY").unwrap_or_default().trim().is_empty() {
        eprintln!(
            "DeskPilot AI {APP_VERSION}: No graphical X11 display found (DISPLAY is not set)."
        );
        eprintln!("Run from a desktop session, or pass a terminal command such as:");
        eprintln!("  deskpilot --help");
        eprintln!("  deskpilot doctor");
        return ExitCode::from(1);
    }

    let state_path = match default_path() {
        Some(p) => p,
        None => {
            eprintln!("DeskPilot AI {APP_VERSION}: Home directory unavailable.");
            return ExitCode::from(1);
        }
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(pill::main_window_title())
            .with_inner_size([960.0, 800.0])
            .with_min_inner_size([720.0, 540.0])
            .with_decorations(true),
        ..Default::default()
    };

    match eframe::run_native(
        "DeskPilot AI",
        options,
        Box::new(move |_cc| Ok(Box::new(ui::DeskPilotApp::new(state_path)))),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("DeskPilot AI {APP_VERSION}: Could not open window: {e}");
            ExitCode::from(1)
        }
    }
}
