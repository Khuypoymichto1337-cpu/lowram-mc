//! Lightweight native Windows GUI for `lowram-mc`.
//!
//! Build with: `cargo build --release -p lowram-gui --features desktop`

#[cfg(feature = "desktop")]
mod app;
mod state;

fn main() {
    #[cfg(feature = "desktop")]
    {
        if let Err(e) = app::run_desktop() {
            eprintln!("GUI error: {e}");
        }
    }
    #[cfg(not(feature = "desktop"))]
    {
        let mut gui = state::GuiState::default();
        gui.apply_swarm_plan();
        println!("lowram-gui state preview (build with `--features desktop` for native window):");
        println!("  Preset: {} ({} mods)", gui.selected_preset().id, gui.preview_mod_count());
        println!("  Offline UUID ({}): {}", gui.offline_username, gui.offline_uuid());
        println!("  Status: {}", gui.status_message);
    }
}
