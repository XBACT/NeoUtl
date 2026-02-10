use std::path::PathBuf;
use std::sync::Arc;

use egui_dock::{DockArea, DockState, NodeIndex, Style};
use neoutl_core::{GpuContext, MediaCache, Project, RenderPipeline};
use neoutl_plugin::PluginRegistry;
use parking_lot::RwLock;

use crate::state::AppState;
use crate::ui::{
    EffectListPanel, InspectorPanel, MediaBrowserPanel, PanelKind, PanelViewer, PreviewPanel,
    TimelinePanel,
};

/// The main application state.
pub struct NeoUtlApp {
    dock_state: DockState<PanelKind>,
    state: Arc<RwLock<AppState>>,
    plugin_registry: Arc<PluginRegistry>,
    gpu: Arc<GpuContext>,
    pipeline: RenderPipeline,
    media_cache: MediaCache,
    preview_texture: Option<egui::TextureHandle>,
    // Panel states
    preview: PreviewPanel,
    timeline: TimelinePanel,
    inspector: InspectorPanel,
    media_browser: MediaBrowserPanel,
    effect_list: EffectListPanel,
}

impl NeoUtlApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Load Japanese system font for CJK support
        let mut fonts = egui::FontDefinitions::default();
        let font_paths = [
            r"C:\Windows\Fonts\meiryo.ttc",
            r"C:\Windows\Fonts\msgothic.ttc",
            r"C:\Windows\Fonts\YuGothM.ttc",
        ];
        for path in &font_paths {
            if let Ok(data) = std::fs::read(path) {
                fonts.font_data.insert(
                    "japanese".to_owned(),
                    egui::FontData::from_owned(data).into(),
                );
                if let Some(family) =
                    fonts.families.get_mut(&egui::FontFamily::Proportional)
                {
                    family.push("japanese".to_owned());
                }
                if let Some(family) =
                    fonts.families.get_mut(&egui::FontFamily::Monospace)
                {
                    family.push("japanese".to_owned());
                }
                break;
            }
        }
        cc.egui_ctx.set_fonts(fonts);

        // AviUtl-like flat, gray style
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals.dark_mode = true;
        style.visuals.panel_fill = egui::Color32::from_rgb(56, 56, 56);
        style.visuals.window_fill = egui::Color32::from_rgb(56, 56, 56);
        style.visuals.extreme_bg_color = egui::Color32::from_rgb(32, 32, 32);
        style.visuals.faint_bg_color = egui::Color32::from_rgb(48, 48, 48);
        // Flat, minimal rounding (AviUtl-like)
        style.visuals.window_corner_radius = egui::CornerRadius::same(2);
        style.visuals.menu_corner_radius = egui::CornerRadius::same(2);
        style.visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(1);
        style.visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(1);
        style.visuals.widgets.active.corner_radius = egui::CornerRadius::same(1);
        style.visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(1);
        // Compact spacing
        style.spacing.item_spacing = egui::vec2(4.0, 3.0);
        style.spacing.button_padding = egui::vec2(4.0, 2.0);
        cc.egui_ctx.set_style(style);

        // Initialize project
        let project = Project::new("Untitled".to_string());
        let proj_w = project.scenes[0].timeline.width;
        let proj_h = project.scenes[0].timeline.height;
        let state = Arc::new(RwLock::new(AppState::new(project)));

        // Initialize GPU context for the render pipeline
        let gpu = Arc::new(
            pollster::block_on(GpuContext::new()).expect("Failed to initialize GPU context"),
        );
        let pipeline = RenderPipeline::new(gpu.clone(), proj_w, proj_h);
        let media_cache = MediaCache::new();

        // Initialize plugin registry
        let mut registry = PluginRegistry::new();

        // Register plugin loaders
        registry.register_loader(Box::new(neoutl_ofx::OfxLoader::new()));
        registry.register_loader(Box::new(neoutl_ae::AeLoader::new()));

        // Optionally register AviUtl loader if bridge exists
        let bridge_path = PathBuf::from("aufbridge.exe");
        if bridge_path.exists() {
            registry.register_loader(Box::new(neoutl_aviutl::AviUtlLoader::new(bridge_path)));
        }

        let plugin_registry = Arc::new(registry);

        // Set up dock layout
        let dock_state = Self::create_default_layout();

        Self {
            dock_state,
            state: state.clone(),
            plugin_registry: plugin_registry.clone(),
            gpu,
            pipeline,
            media_cache,
            preview_texture: None,
            preview: PreviewPanel::new(state.clone()),
            timeline: TimelinePanel::new(state.clone()),
            inspector: InspectorPanel::new(state.clone()),
            media_browser: MediaBrowserPanel::new(state.clone()),
            effect_list: EffectListPanel::new(plugin_registry, state.clone()),
        }
    }

    fn create_default_layout() -> DockState<PanelKind> {
        // Main layout:
        //  +------------------+----------------+
        //  |                  |   Inspector    |
        //  |    Preview       +----------------+
        //  |                  |  Effect List   |
        //  +------------------+  Media Browser |
        //  |    Timeline      |                |
        //  +------------------+----------------+

        let mut dock = DockState::new(vec![PanelKind::Preview]);

        let surface = dock.main_surface_mut();

        // Split horizontally: left (preview+timeline) | right (inspector+effects)
        let [left, right] =
            surface.split_right(NodeIndex::root(), 0.72, vec![PanelKind::Inspector]);

        // Split left vertically: top (preview) | bottom (timeline)
        let [_preview, _timeline] = surface.split_below(left, 0.6, vec![PanelKind::Timeline]);

        // Split right vertically: top (inspector) | middle (effects) | bottom (media)
        let [_inspector, effects_media] =
            surface.split_below(right, 0.4, vec![PanelKind::EffectList]);
        let [_effects, _media] =
            surface.split_below(effects_media, 0.5, vec![PanelKind::MediaBrowser]);

        dock
    }

    /// Render the current frame if preview is dirty, and upload to egui texture.
    fn update_preview(&mut self, ctx: &egui::Context) {
        let mut st = self.state.write();
        if !st.preview_dirty {
            return;
        }
        st.preview_dirty = false;

        let scene_idx = st.active_scene;
        let current_frame = st.current_frame;
        let scenes = st.project.scenes.clone();
        drop(st);

        let frame = self
            .pipeline
            .render_frame(&scenes, scene_idx, current_frame, &self.media_cache);

        let w = frame.width as usize;
        let h = frame.height as usize;

        self.state.write().preview_frame = Some(frame.clone());

        // Upload to egui texture
        let color_image = egui::ColorImage::from_rgba_unmultiplied([w, h], &frame.data);

        match &mut self.preview_texture {
            Some(tex) => {
                tex.set(color_image, egui::TextureOptions::NEAREST);
            }
            None => {
                self.preview_texture = Some(ctx.load_texture(
                    "preview_frame",
                    color_image,
                    egui::TextureOptions::NEAREST,
                ));
            }
        }
    }
}

impl eframe::App for NeoUtlApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Advance playback if playing
        {
            let mut st = self.state.write();
            if st.playing {
                let max_frame = st.active_timeline().duration_frames.max(1);
                let next = st.current_frame + 1;
                if next >= max_frame {
                    st.current_frame = 0;
                } else {
                    st.current_frame = next;
                }
                st.preview_dirty = true;
                let fps = st.active_timeline().fps;
                drop(st);
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(1.0 / fps));
            }
        }

        // Handle OS file drops
        {
            let dropped: Vec<_> = ctx.input(|i| i.raw.dropped_files.clone());
            let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
            self.state.write().drop_hover = hovering;
            if !dropped.is_empty() {
                for file in &dropped {
                    if let Some(path) = &file.path {
                        self.media_browser.add_media_from_drop(path.clone());
                    }
                }
                self.state.write().drop_hover = false;
            }
        }

        // Render preview if needed
        self.update_preview(ctx);

        // Top menu bar
        egui::TopBottomPanel::top("menu_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New Project").clicked() {
                        *self.state.write() =
                            AppState::new(Project::new("Untitled".to_string()));
                        self.preview_texture = None;
                        ui.close_menu();
                    }
                    if ui.button("Open Project...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("NeoUtl Project", &["neoutl", "json"])
                            .pick_file()
                        {
                            match Project::load(&path) {
                                Ok(project) => {
                                    *self.state.write() = AppState::new(project);
                                    self.preview_texture = None;
                                }
                                Err(e) => {
                                    tracing::error!(error = %e, "Failed to load project");
                                }
                            }
                        }
                        ui.close_menu();
                    }
                    if ui.button("Save Project").clicked() {
                        let mut st = self.state.write();
                        if st.project.path.is_some() {
                            if let Err(e) = st.project.save(None) {
                                tracing::error!(error = %e, "Failed to save project");
                            }
                        } else {
                            // No path yet — use Save As
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("NeoUtl Project", &["neoutl"])
                                .save_file()
                            {
                                if let Err(e) = st.project.save(Some(&path)) {
                                    tracing::error!(error = %e, "Failed to save project");
                                }
                            }
                        }
                        ui.close_menu();
                    }
                    if ui.button("Save Project As...").clicked() {
                        let mut st = self.state.write();
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("NeoUtl Project", &["neoutl"])
                            .save_file()
                        {
                            if let Err(e) = st.project.save(Some(&path)) {
                                tracing::error!(error = %e, "Failed to save project");
                            }
                        }
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Export Image Sequence...").clicked() {
                        self.export_image_sequence();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Exit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.menu_button("Project", |ui| {
                    if ui.button("Project Settings...").clicked() {
                        let st = self.state.read();
                        let tl = st.active_timeline();
                        let edit = crate::state::ProjectSettingsEdit {
                            name: st.project.name.clone(),
                            width: tl.width,
                            height: tl.height,
                            fps: tl.fps,
                            bg_color: tl.bg_color,
                        };
                        drop(st);
                        let mut st = self.state.write();
                        st.settings_edit = Some(edit);
                        st.show_project_settings = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    // Scene management
                    if ui.button("Add Scene").clicked() {
                        let mut st = self.state.write();
                        let idx = st.project.scenes.len();
                        let tl = st.active_timeline();
                        let w = tl.width;
                        let h = tl.height;
                        let fps = tl.fps;
                        st.project.scenes.push(
                            neoutl_core::Scene::new(format!("Scene {}", idx), w, h, fps),
                        );
                        ui.close_menu();
                    }
                });

                ui.menu_button("Edit", |ui| {
                    if ui.button("Undo").clicked() {
                        ui.close_menu();
                    }
                    if ui.button("Redo").clicked() {
                        ui.close_menu();
                    }
                });

                ui.menu_button("View", |ui| {
                    if ui.button("Reset Layout").clicked() {
                        self.dock_state = Self::create_default_layout();
                        ui.close_menu();
                    }
                    ui.separator();
                    {
                        let mut st = self.state.write();
                        ui.checkbox(&mut st.show_preview_grid, "Preview Grid");
                        ui.checkbox(&mut st.show_bpm_grid, "BPM Grid");
                        if st.show_bpm_grid {
                            ui.horizontal(|ui| {
                                ui.label("BPM:");
                                ui.add(
                                    egui::DragValue::new(&mut st.bpm)
                                        .speed(1.0)
                                        .range(1.0..=999.0),
                                );
                            });
                        }
                    }
                });

                ui.menu_button("Plugins", |ui| {
                    if ui.button("Scan Plugin Folders...").clicked() {
                        // TODO: Plugin scanning UI
                        ui.close_menu();
                    }
                    ui.separator();
                    let count = self.plugin_registry.list_plugins().len();
                    ui.label(format!("{count} plugins loaded"));
                });

                ui.menu_button("Help", |ui| {
                    if ui.button("About NeoUtl").clicked() {
                        ui.close_menu();
                    }
                });
            });
        });

        // Bottom status bar
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(24.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let st = self.state.read();
                    let tl = st.active_timeline();
                    let scene_name = &st.project.scenes[st.active_scene].name;
                    ui.label(format!(
                        "{} | {}x{} @ {}fps | Frame: {} | Scene: {}",
                        st.project.name,
                        tl.width,
                        tl.height,
                        tl.fps,
                        st.current_frame,
                        scene_name,
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label("NeoUtl v0.1.0");
                    });
                });
            });

        // Project Settings dialog
        self.show_project_settings_dialog(ctx);

        // Dock area (central panel with all dockable panels)
        let preview_tex = self.preview_texture.as_ref();
        let mut viewer = PanelViewer {
            preview: &mut self.preview,
            timeline: &mut self.timeline,
            inspector: &mut self.inspector,
            media_browser: &mut self.media_browser,
            effect_list: &mut self.effect_list,
            preview_texture: preview_tex,
        };

        DockArea::new(&mut self.dock_state)
            .style(Style::from_egui(ctx.style().as_ref()))
            .show(ctx, &mut viewer);

        // Drop overlay
        if self.state.read().drop_hover {
            let screen_rect = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop_overlay"),
            ));
            painter.rect_filled(
                screen_rect,
                0.0,
                egui::Color32::from_rgba_unmultiplied(40, 80, 200, 80),
            );
            painter.text(
                screen_rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop files to import",
                egui::FontId::proportional(28.0),
                egui::Color32::WHITE,
            );
        }
    }
}

impl NeoUtlApp {
    fn show_project_settings_dialog(&mut self, ctx: &egui::Context) {
        // Read settings_edit into local to avoid holding the lock during UI calls
        let show = self.state.read().show_project_settings;
        if !show {
            return;
        }

        let mut edit = match self.state.write().settings_edit.take() {
            Some(e) => e,
            None => return,
        };

        let mut cancel = false;
        let mut apply = false;

        egui::Window::new("Project Settings")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name:");
                    ui.text_edit_singleline(&mut edit.name);
                });

                ui.separator();
                ui.label("Resolution:");

                // Preset buttons
                ui.horizontal(|ui| {
                    for (label, w, h) in &[
                        ("1920x1080", 1920u32, 1080u32),
                        ("1280x720", 1280, 720),
                        ("3840x2160", 3840, 2160),
                        ("854x480", 854, 480),
                    ] {
                        if ui.selectable_label(
                            edit.width == *w && edit.height == *h,
                            *label,
                        ).clicked() {
                            edit.width = *w;
                            edit.height = *h;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Width:");
                    ui.add(egui::DragValue::new(&mut edit.width).speed(1.0).range(1..=7680u32));
                    ui.label("Height:");
                    ui.add(egui::DragValue::new(&mut edit.height).speed(1.0).range(1..=4320u32));
                });

                ui.separator();
                ui.label("Frame Rate:");

                ui.horizontal(|ui| {
                    for (label, fps) in &[
                        ("24", 24.0f64),
                        ("25", 25.0),
                        ("29.97", 29.97),
                        ("30", 30.0),
                        ("50", 50.0),
                        ("59.94", 59.94),
                        ("60", 60.0),
                    ] {
                        if ui.selectable_label(
                            (edit.fps - fps).abs() < 0.01,
                            *label,
                        ).clicked() {
                            edit.fps = *fps;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("FPS:");
                    ui.add(
                        egui::DragValue::new(&mut edit.fps)
                            .speed(0.1)
                            .range(1.0..=240.0),
                    );
                });

                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Background:");
                    let mut rgb = [edit.bg_color[0], edit.bg_color[1], edit.bg_color[2]];
                    if ui.color_edit_button_rgb(&mut rgb).changed() {
                        edit.bg_color = [rgb[0], rgb[1], rgb[2], 1.0];
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if apply {
            // Apply settings to the active scene's timeline
            let w = edit.width;
            let h = edit.height;
            let mut st = self.state.write();
            st.project.name = edit.name;
            let tl = st.active_timeline_mut();
            tl.width = w;
            tl.height = h;
            tl.fps = edit.fps;
            tl.bg_color = edit.bg_color;
            st.show_project_settings = false;
            st.settings_edit = None;
            st.preview_dirty = true;
            drop(st);
            self.pipeline.resize(w, h);
            self.preview_texture = None; // Force texture recreation at new size
        } else if cancel {
            // Cancelled
            let mut st = self.state.write();
            st.show_project_settings = false;
            st.settings_edit = None;
        } else {
            // Still editing — put the edit back
            self.state.write().settings_edit = Some(edit);
        }
    }

    fn export_image_sequence(&self) {
        if let Some(output_dir) = rfd::FileDialog::new().pick_folder() {
            let st = self.state.read();
            let scene_idx = st.active_scene;
            let total_frames = st.active_timeline().duration_frames;
            if total_frames <= 0 {
                tracing::warn!("Nothing to export — timeline has no frames");
                return;
            }
            let scenes = st.project.scenes.clone();
            drop(st);

            tracing::info!(
                output = %output_dir.display(),
                frames = total_frames,
                "Starting image sequence export"
            );

            for frame_idx in 0..total_frames {
                let cpu_frame =
                    self.pipeline
                        .render_frame(&scenes, scene_idx, frame_idx, &self.media_cache);

                let img = image::RgbaImage::from_raw(
                    cpu_frame.width,
                    cpu_frame.height,
                    cpu_frame.data,
                )
                .expect("frame data size mismatch");

                let filename = format!("frame_{:06}.png", frame_idx);
                let path = output_dir.join(&filename);
                if let Err(e) = img.save(&path) {
                    tracing::error!(frame = frame_idx, error = %e, "Failed to save frame");
                }
            }

            tracing::info!("Export complete: {} frames", total_frames);
        }
    }
}
