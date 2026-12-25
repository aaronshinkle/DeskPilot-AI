pub mod audio;
pub mod bench;
pub mod cli;
pub mod config;
pub mod connect;
pub mod control;
pub mod daemon;
pub mod desktop;
pub mod embedded;
pub mod diagnostics;
pub mod diary;
pub mod ending;
pub mod frame;
pub mod host;
pub mod i18n;
pub mod learned;
pub mod reader;
pub mod mcp;
pub mod models;
pub mod overlay;
pub mod ledger;
pub mod pace;
mod parts;
pub mod recording;
pub mod report;
pub mod steps;
pub mod screenshots;
#[cfg(target_os = "linux")]
pub mod session;
pub mod telemetry;
pub mod tray;
pub mod tui;
#[rustfmt::skip]
pub mod ui_copy;
#[cfg(all(test, target_os = "linux"))]
#[path = "../tests/fixtures/xvfb.rs"]
mod xvfb;
