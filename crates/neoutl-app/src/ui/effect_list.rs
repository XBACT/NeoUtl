use std::sync::Arc;

use neoutl_core::ClipEffect;
use neoutl_plugin::{PluginInfo, PluginKind, PluginRegistry};
use parking_lot::RwLock;

use crate::state::AppState;

/// Effect list panel — shows available plugin effects.
pub struct EffectListPanel {
    registry: Arc<PluginRegistry>,
    state: Arc<RwLock<AppState>>,
    filter: String,
    kind_filter: Option<PluginKind>,
    cached_plugins: Vec<PluginInfo>,
}

impl EffectListPanel {
    pub fn new(registry: Arc<PluginRegistry>, state: Arc<RwLock<AppState>>) -> Self {
        let cached_plugins = registry.list_plugins();
        Self {
            registry,
            state,
            filter: String::new(),
            kind_filter: None,
            cached_plugins,
        }
    }

    pub fn refresh(&mut self) {
        self.cached_plugins = self.registry.list_plugins();
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Effects");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh").clicked() {
                    self.refresh();
                }
            });
        });
        ui.separator();

        // Filter row
        ui.horizontal(|ui| {
            ui.label("Search:");
            ui.text_edit_singleline(&mut self.filter);
        });

        // Kind filter buttons
        ui.horizontal(|ui| {
            let all_selected = self.kind_filter.is_none();
            if ui.selectable_label(all_selected, "All").clicked() {
                self.kind_filter = None;
            }
            if ui
                .selectable_label(self.kind_filter == Some(PluginKind::Ofx), "OFX")
                .clicked()
            {
                self.kind_filter = Some(PluginKind::Ofx);
            }
            if ui
                .selectable_label(self.kind_filter == Some(PluginKind::AfterEffects), "AE")
                .clicked()
            {
                self.kind_filter = Some(PluginKind::AfterEffects);
            }
            if ui
                .selectable_label(self.kind_filter == Some(PluginKind::AviUtl), "AviUtl")
                .clicked()
            {
                self.kind_filter = Some(PluginKind::AviUtl);
            }
        });

        ui.separator();

        // Plugin list
        if self.cached_plugins.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label("No plugins found.\nUse Plugins > Scan Plugin Folders to add plugins.");
            });
        } else {
            let mut apply_plugin_id: Option<String> = None;

            egui::ScrollArea::vertical().show(ui, |ui| {
                for plugin in &self.cached_plugins {
                    // Apply filters
                    if let Some(kind) = self.kind_filter {
                        if plugin.kind != kind {
                            continue;
                        }
                    }
                    if !self.filter.is_empty()
                        && !plugin
                            .name
                            .to_lowercase()
                            .contains(&self.filter.to_lowercase())
                    {
                        continue;
                    }

                    ui.horizontal(|ui| {
                        let kind_label = match plugin.kind {
                            PluginKind::Ofx => "[OFX]",
                            PluginKind::AfterEffects => "[AE]",
                            PluginKind::AviUtl => "[AviUtl]",
                            PluginKind::Native => "[Native]",
                        };

                        ui.label(kind_label);
                        if ui.button(&plugin.name).clicked() {
                            apply_plugin_id = Some(plugin.id.clone());
                        }

                        if !plugin.category.is_empty() {
                            ui.label(
                                egui::RichText::new(&plugin.category)
                                    .small()
                                    .color(egui::Color32::GRAY),
                            );
                        }
                    });
                }
            });

            // Apply effect to selected clip
            if let Some(plugin_id) = apply_plugin_id {
                let mut st = self.state.write();
                if let Some(clip_id) = st.selected_clip_id {
                    let effect = ClipEffect {
                        plugin_id,
                        enabled: true,
                        params: Vec::new(),
                    };
                    let tl = st.active_timeline_mut();
                    for track in &mut tl.tracks {
                        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                            clip.effects.push(effect);
                            break;
                        }
                    }
                    st.preview_dirty = true;
                }
            }
        }
    }
}
