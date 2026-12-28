//! Feature-gated native Windows desktop UI (`--features desktop`) using `eframe` / `egui`.

#![cfg(feature = "desktop")]

use crate::state::GuiState;
use eframe::egui;
use lowram_core::{AudioMode, GraphicsBackend, StripProfile};

pub fn run_desktop() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("lowram-mc — Minecraft 26.2 Low-RAM Launcher & Swarm")
            .with_inner_size([760.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "lowram-mc",
        options,
        Box::new(|_cc| Ok(Box::new(LowRamApp(GuiState::default())))),
    )
}

struct LowRamApp(GuiState);

impl eframe::App for LowRamApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let state = &mut self.0;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("lowram-mc — Minecraft 26.2 Fabric (Java 25)");
            ui.separator();

            ui.horizontal(|ui| {
                ui.label("Preset:");
                let mut selected = state.selected_preset_idx;
                egui::ComboBox::from_id_salt("preset_combo")
                    .selected_text(state.selected_preset().id)
                    .show_ui(ui, |ui| {
                        for (i, p) in state.presets.iter().enumerate() {
                            ui.selectable_value(&mut selected, i, p.id);
                        }
                    });
                if selected != state.selected_preset_idx {
                    state.select_preset(selected);
                }
                ui.label("Name:");
                ui.text_edit_singleline(&mut state.instance_name);
            });

            ui.horizontal(|ui| {
                ui.label("Offline Player:");
                ui.text_edit_singleline(&mut state.offline_username);
                ui.monospace(format!("UUID: {}", state.offline_uuid()));
            });

            let seg = state.budget_segments();
            ui.add_space(6.0);
            ui.label(format!(
                "RAM Budget: {} MB target | Est. Peak: {} MB (Heap {} MB + Non-Heap {} MB + Native {} MB)",
                seg.target_mb,
                seg.peak_total_mb,
                seg.heap_xmx_mb,
                seg.non_heap_jvm_mb,
                seg.native_driver_mb
            ));
            let frac = (seg.peak_total_mb as f32 / seg.target_mb.max(1) as f32).min(1.0);
            ui.add(egui::ProgressBar::new(frac).text(if seg.fits_target {
                "Fits target"
            } else {
                "Exceeds target (GPU driver overhead)"
            }));

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Backend:");
                ui.selectable_value(&mut state.graphics_backend, GraphicsBackend::OpenGl, "OpenGL");
                ui.selectable_value(
                    &mut state.graphics_backend,
                    GraphicsBackend::VulkanExperimental,
                    "Vulkan (Exp)",
                );
                ui.label("Strip:");
                ui.selectable_value(&mut state.strip_profile, StripProfile::None, "None");
                ui.selectable_value(&mut state.strip_profile, StripProfile::Balanced, "Balanced");
                ui.selectable_value(&mut state.strip_profile, StripProfile::Extreme, "Extreme");
                ui.label("Audio:");
                ui.selectable_value(&mut state.audio_mode, AudioMode::Full, "Full");
                ui.selectable_value(&mut state.audio_mode, AudioMode::CompactSfx, "Compact");
                ui.selectable_value(&mut state.audio_mode, AudioMode::Silent, "Silent");
            });

            ui.horizontal(|ui| {
                ui.label("CPU Cores:");
                ui.add(egui::Slider::new(&mut state.cpu_cores, 1..=16));
                ui.checkbox(&mut state.c1_only, "C1-only (min RAM)");
                ui.checkbox(&mut state.close_on_client_launch, "Close GUI on client launch");
            });

            ui.separator();
            ui.heading("Hybrid Bot Swarm Planner (No Baritone)");
            ui.horizontal(|ui| {
                ui.label("Tier 0 Carpet:");
                ui.add(egui::DragValue::new(&mut state.carpet_count).range(0..=30));
                ui.label("Tier 1 Azalea:");
                ui.add(egui::DragValue::new(&mut state.azalea_count).range(0..=50));
                if ui.button("Plan Swarm").clicked() {
                    state.apply_swarm_plan();
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Create Instance").clicked() {
                    state.create_instance();
                }
                if ui.button("Export Windows Bundle").clicked() {
                    state.export_bundle();
                }
            });

            ui.add_space(6.0);
            ui.colored_label(egui::Color32::LIGHT_GREEN, &state.status_message);

            ui.separator();
            ui.label(format!(
                "Curated 26.2 Mods: {} | Java 25 Flags: {}",
                state.preview_mod_count(),
                state.preview_jvm_flags().len()
            ));
        });
    }
}
