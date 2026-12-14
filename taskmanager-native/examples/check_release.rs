//! Explicit live smoke test of the desktop check. No preferences or browser launch.
#[path = "../src/updates.rs"]
mod updates;
use std::time::{Duration, Instant};
use taskmanager_core::{state::updates::Status, AppState};

fn main() -> Result<(), String> {
    agg_gui::ui_thread::mark_current_thread_as_ui_thread();
    let state = AppState::new();
    state.enable_updates(updates::start, updates::browse);
    state.check_updates();
    let deadline = Instant::now() + Duration::from_secs(16);
    loop {
        state.poll_updates();
        match state.update_status() {
            Status::Checking(_) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25))
            }
            Status::Available(tag) => {
                println!("New stable version {tag}");
                return Ok(());
            }
            Status::Current => {
                println!("Up to date");
                return Ok(());
            }
            Status::Failed(reason) => return Err(reason),
            _ => return Err("Release check did not finish".into()),
        }
    }
}
