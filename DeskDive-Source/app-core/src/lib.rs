//! Everything the DeskPilot AI window knows that does not depend on Windows, Linux or a window toolkit.
//! Ported from DeskPilotAI-App (State.cs, Catalog.cs, History.cs, Settings.cs, Helpers.cs, Skills.cs, Repeat.cs).
pub mod catalog;
pub mod file;
pub mod repeat;
pub mod schedule;
pub mod shortcut;
pub mod skill_files;
pub mod skills;
pub mod speed;
pub mod state;
pub mod stats;
pub mod teach;
pub mod text;
