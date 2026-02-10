use std::sync::Arc;

use parking_lot::RwLock;

use neoutl_core::{
    AnimatedProperty, ClipFilter, ClipKind, FilterType, InterpolationType, current_segment_index,
};

use crate::state::AppState;

/// Inspector panel — AviUtl-style property editor for the selected clip.
pub struct InspectorPanel {
    state: Arc<RwLock<AppState>>,
}

impl InspectorPanel {
    pub fn new(state: Arc<RwLock<AppState>>) -> Self {
        Self { state }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Inspector");
        ui.separator();

        let selected_id = self.state.read().selected_clip_id;

        match selected_id {
            Some(id) => {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.show_clip_properties(ui, id);
                });
            }
            None => {
                ui.centered_and_justified(|ui| {
                    ui.label("Select a clip to view its properties");
                });
            }
        }
    }

    fn show_clip_properties(&mut self, ui: &mut egui::Ui, clip_id: u64) {
        // Read clip data into locals
        let st = self.state.read();
        let clip = st
            .active_timeline()
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .find(|c| c.id == clip_id);

        let Some(clip) = clip else {
            ui.label("Clip not found");
            return;
        };

        let clip_name = clip.name.clone();
        let mut timeline_start = clip.timeline_start;
        let mut duration = clip.duration;
        let mut speed = clip.speed;
        let current_frame = st.current_frame;
        let local_frame = current_frame - clip.timeline_start;

        let kind_label = match &clip.kind {
            ClipKind::Video { path } => format!("Video: {path}"),
            ClipKind::Audio { path } => format!("Audio: {path}"),
            ClipKind::Image { path } => format!("Image: {path}"),
            ClipKind::Color { r, g, b, .. } => {
                format!("Color: ({:.0}, {:.0}, {:.0})", r * 255.0, g * 255.0, b * 255.0)
            }
            ClipKind::Title { text } => format!("Title: {text}"),
            ClipKind::Shape { shape, .. } => format!("\u{56f3}\u{5f62}: {}", shape.label()),
            ClipKind::Text { text, .. } => format!("\u{30c6}\u{30ad}\u{30b9}\u{30c8}: {text}"),
            ClipKind::SceneClip { scene_id } => {
                let name = st.project.scenes.get(*scene_id)
                    .map(|s| s.name.as_str())
                    .unwrap_or("???");
                format!("\u{30b7}\u{30fc}\u{30f3}: {name}")
            }
        };

        // Snapshot animated property state
        let seg_idx = current_segment_index(local_frame, duration, &clip.properties.midpoints);
        let num_segments = clip.properties.x.segments.len();
        let midpoints = clip.properties.midpoints.clone();

        // Snapshot each property's current segment
        let x_seg = clip.properties.x.segments.get(seg_idx).cloned();
        let y_seg = clip.properties.y.segments.get(seg_idx).cloned();
        let z_seg = clip.properties.z.segments.get(seg_idx).cloned();
        let scale_seg = clip.properties.scale.segments.get(seg_idx).cloned();
        let opacity_seg = clip.properties.opacity.segments.get(seg_idx).cloned();
        let rotation_seg = clip.properties.rotation.segments.get(seg_idx).cloned();

        let filters: Vec<_> = clip.filters.clone();
        let effects_snapshot: Vec<_> = clip.effects.clone();

        // Snapshot text properties if applicable
        let text_props = match &clip.kind {
            ClipKind::Text { text, font_family, font_size, bold, italic, color } => {
                Some((text.clone(), font_family.clone(), *font_size, *bold, *italic, *color))
            }
            _ => None,
        };

        // Snapshot color if applicable
        let color_props = match &clip.kind {
            ClipKind::Color { r, g, b, a } => Some((*r, *g, *b, *a)),
            _ => None,
        };

        drop(st);

        ui.label(format!("Clip: {clip_name}"));
        ui.label(
            egui::RichText::new(&kind_label)
                .small()
                .color(egui::Color32::GRAY),
        );
        ui.separator();

        // Timing section
        egui::CollapsingHeader::new("Timing")
            .default_open(true)
            .show(ui, |ui| {
                let mut changed = false;

                ui.horizontal(|ui| {
                    ui.label("Start Frame:");
                    if ui
                        .add(
                            egui::DragValue::new(&mut timeline_start)
                                .speed(1.0)
                                .range(0..=i64::MAX),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Duration:");
                    if ui
                        .add(
                            egui::DragValue::new(&mut duration)
                                .speed(1.0)
                                .range(1..=i64::MAX),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Speed:");
                    if ui
                        .add(
                            egui::DragValue::new(&mut speed)
                                .speed(0.01)
                                .range(0.01..=10.0)
                                .suffix("x"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });

                if changed {
                    let mut st = self.state.write();
                    let tl = st.active_timeline_mut();
                    for track in &mut tl.tracks {
                        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                            clip.timeline_start = timeline_start;
                            clip.duration = duration;
                            clip.speed = speed;
                            break;
                        }
                    }
                    // Recalculate timeline duration
                    tl.duration_frames = tl
                        .tracks
                        .iter()
                        .flat_map(|t| &t.clips)
                        .map(|c| c.timeline_start + c.duration)
                        .max()
                        .unwrap_or(0);
                    st.preview_dirty = true;
                }
            });

        // Text properties section (if Text clip)
        if let Some((text, font_family, font_size, bold, italic, color)) = text_props {
            self.show_text_properties(ui, clip_id, text, font_family, font_size, bold, italic, color);
        }

        // Color properties section (if Color clip)
        if let Some((r, g, b, a)) = color_props {
            self.show_color_properties(ui, clip_id, r, g, b, a);
        }

        // Transform section (AviUtl-style)
        egui::CollapsingHeader::new(format!(
            "Transform (Segment {}/{})",
            seg_idx + 1,
            num_segments
        ))
        .default_open(true)
        .show(ui, |ui| {
            // Editable property data for each row
            struct PropEdit {
                label: &'static str,
                start: f64,
                end: f64,
                interp: InterpolationType,
                speed: f64,
            }

            let mut props = [
                PropEdit {
                    label: "X",
                    start: x_seg.as_ref().map_or(0.0, |s| s.start_value),
                    end: x_seg.as_ref().map_or(0.0, |s| s.end_value),
                    interp: x_seg
                        .as_ref()
                        .map_or(InterpolationType::None, |s| s.interpolation),
                    speed: 1.0,
                },
                PropEdit {
                    label: "Y",
                    start: y_seg.as_ref().map_or(0.0, |s| s.start_value),
                    end: y_seg.as_ref().map_or(0.0, |s| s.end_value),
                    interp: y_seg
                        .as_ref()
                        .map_or(InterpolationType::None, |s| s.interpolation),
                    speed: 1.0,
                },
                PropEdit {
                    label: "Z",
                    start: z_seg.as_ref().map_or(0.0, |s| s.start_value),
                    end: z_seg.as_ref().map_or(0.0, |s| s.end_value),
                    interp: z_seg
                        .as_ref()
                        .map_or(InterpolationType::None, |s| s.interpolation),
                    speed: 1.0,
                },
                PropEdit {
                    label: "\u{62e1}\u{5927}\u{7387}",
                    start: scale_seg.as_ref().map_or(100.0, |s| s.start_value),
                    end: scale_seg.as_ref().map_or(100.0, |s| s.end_value),
                    interp: scale_seg
                        .as_ref()
                        .map_or(InterpolationType::None, |s| s.interpolation),
                    speed: 0.5,
                },
                PropEdit {
                    label: "\u{900f}\u{660e}\u{5ea6}",
                    start: opacity_seg.as_ref().map_or(100.0, |s| s.start_value),
                    end: opacity_seg.as_ref().map_or(100.0, |s| s.end_value),
                    interp: opacity_seg
                        .as_ref()
                        .map_or(InterpolationType::None, |s| s.interpolation),
                    speed: 0.5,
                },
                PropEdit {
                    label: "\u{56de}\u{8ee2}",
                    start: rotation_seg.as_ref().map_or(0.0, |s| s.start_value),
                    end: rotation_seg.as_ref().map_or(0.0, |s| s.end_value),
                    interp: rotation_seg
                        .as_ref()
                        .map_or(InterpolationType::None, |s| s.interpolation),
                    speed: 1.0,
                },
            ];

            let mut any_changed = false;

            for (i, prop) in props.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(prop.label)
                            .strong()
                            .monospace(),
                    );
                    ui.add_space(4.0);

                    // Start value
                    if ui
                        .add(
                            egui::DragValue::new(&mut prop.start)
                                .speed(prop.speed)
                                .min_decimals(1)
                                .max_decimals(1),
                        )
                        .changed()
                    {
                        any_changed = true;
                    }

                    // Interpolation type combo
                    let combo = egui::ComboBox::from_id_salt(format!(
                        "interp_{}_{}_{}",
                        clip_id, seg_idx, i
                    ))
                    .selected_text(prop.interp.label())
                    .width(80.0)
                    .show_ui(ui, |ui| {
                        for it in InterpolationType::ALL {
                            if ui
                                .selectable_value(&mut prop.interp, it, it.label())
                                .changed()
                            {
                                any_changed = true;
                            }
                        }
                    });
                    // Detect combo change even without inner clicks
                    if combo.response.changed() {
                        any_changed = true;
                    }

                    // End value (shown when not "None")
                    if prop.interp != InterpolationType::None {
                        if ui
                            .add(
                                egui::DragValue::new(&mut prop.end)
                                    .speed(prop.speed)
                                    .min_decimals(1)
                                    .max_decimals(1),
                            )
                            .changed()
                        {
                            any_changed = true;
                        }
                    }
                });
            }

            if any_changed {
                fn apply_seg(
                    prop: &mut AnimatedProperty,
                    seg_idx: usize,
                    start: f64,
                    end: f64,
                    interp: InterpolationType,
                ) {
                    if let Some(seg) = prop.segments.get_mut(seg_idx) {
                        seg.start_value = start;
                        seg.end_value = if interp == InterpolationType::None {
                            start
                        } else {
                            end
                        };
                        seg.interpolation = interp;
                    }
                }

                let mut st = self.state.write();
                let tl = st.active_timeline_mut();
                for track in &mut tl.tracks {
                    if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                        apply_seg(
                            &mut clip.properties.x,
                            seg_idx,
                            props[0].start,
                            props[0].end,
                            props[0].interp,
                        );
                        apply_seg(
                            &mut clip.properties.y,
                            seg_idx,
                            props[1].start,
                            props[1].end,
                            props[1].interp,
                        );
                        apply_seg(
                            &mut clip.properties.z,
                            seg_idx,
                            props[2].start,
                            props[2].end,
                            props[2].interp,
                        );
                        apply_seg(
                            &mut clip.properties.scale,
                            seg_idx,
                            props[3].start,
                            props[3].end,
                            props[3].interp,
                        );
                        apply_seg(
                            &mut clip.properties.opacity,
                            seg_idx,
                            props[4].start,
                            props[4].end,
                            props[4].interp,
                        );
                        apply_seg(
                            &mut clip.properties.rotation,
                            seg_idx,
                            props[5].start,
                            props[5].end,
                            props[5].interp,
                        );
                        break;
                    }
                }
                st.preview_dirty = true;
            }

            // Midpoints section
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(format!("Midpoints: {}", midpoints.len()));
                if ui.small_button("+ Add").clicked() {
                    let mut st = self.state.write();
                    let cf = st.current_frame;
                    let tl = st.active_timeline_mut();
                    for track in &mut tl.tracks {
                        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                            let local = cf - clip.timeline_start;
                            clip.properties.add_midpoint(local, clip.duration);
                            break;
                        }
                    }
                    st.preview_dirty = true;
                }
            });

            if !midpoints.is_empty() {
                let mut remove_mp = None;
                for (mp_idx, &mp_frame) in midpoints.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("  Frame {}", mp_frame));
                        if ui.small_button("X").clicked() {
                            remove_mp = Some(mp_idx);
                        }
                    });
                }
                if let Some(mp_idx) = remove_mp {
                    let mut st = self.state.write();
                    let tl = st.active_timeline_mut();
                    for track in &mut tl.tracks {
                        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                            clip.properties.remove_midpoint(mp_idx);
                            break;
                        }
                    }
                    st.preview_dirty = true;
                }
            }
        });

        // Filters section
        egui::CollapsingHeader::new("Filters")
            .default_open(true)
            .show(ui, |ui| {
                // Add filter dropdown
                ui.menu_button("+ Add Filter", |ui| {
                    if ui
                        .button("\u{307c}\u{304b}\u{3057} (Blur)")
                        .clicked()
                    {
                        let mut st = self.state.write();
                        let tl = st.active_timeline_mut();
                        for track in &mut tl.tracks {
                            if let Some(clip) =
                                track.clips.iter_mut().find(|c| c.id == clip_id)
                            {
                                clip.filters.push(ClipFilter {
                                    filter_type: FilterType::Blur { radius: 3.0 },
                                    enabled: true,
                                });
                                break;
                            }
                        }
                        st.preview_dirty = true;
                        ui.close_menu();
                    }
                    if ui
                        .button("\u{7e01}\u{53d6}\u{308a} (Border)")
                        .clicked()
                    {
                        let mut st = self.state.write();
                        let tl = st.active_timeline_mut();
                        for track in &mut tl.tracks {
                            if let Some(clip) =
                                track.clips.iter_mut().find(|c| c.id == clip_id)
                            {
                                clip.filters.push(ClipFilter {
                                    filter_type: FilterType::Border {
                                        width: 3.0,
                                        color: [1.0, 1.0, 1.0],
                                    },
                                    enabled: true,
                                });
                                break;
                            }
                        }
                        st.preview_dirty = true;
                        ui.close_menu();
                    }
                    if ui
                        .button("\u{30b7}\u{30e3}\u{30c9}\u{30fc} (Shadow)")
                        .clicked()
                    {
                        let mut st = self.state.write();
                        let tl = st.active_timeline_mut();
                        for track in &mut tl.tracks {
                            if let Some(clip) =
                                track.clips.iter_mut().find(|c| c.id == clip_id)
                            {
                                clip.filters.push(ClipFilter {
                                    filter_type: FilterType::Shadow {
                                        x: 5.0,
                                        y: 5.0,
                                        opacity: 50.0,
                                        color: [0.0, 0.0, 0.0],
                                    },
                                    enabled: true,
                                });
                                break;
                            }
                        }
                        st.preview_dirty = true;
                        ui.close_menu();
                    }
                });

                if filters.is_empty() {
                    ui.label("No filters applied");
                } else {
                    let mut remove_idx = None;
                    for (i, filter) in filters.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let mut enabled = filter.enabled;
                            if ui.checkbox(&mut enabled, "").changed() {
                                let mut st = self.state.write();
                                let tl = st.active_timeline_mut();
                                for track in &mut tl.tracks {
                                    if let Some(clip) =
                                        track.clips.iter_mut().find(|c| c.id == clip_id)
                                    {
                                        if let Some(f) = clip.filters.get_mut(i) {
                                            f.enabled = enabled;
                                        }
                                        break;
                                    }
                                }
                                st.preview_dirty = true;
                            }
                            ui.label(filter.filter_type.label());
                            if ui.small_button("X").clicked() {
                                remove_idx = Some(i);
                            }
                        });

                        // Filter parameters
                        match &filter.filter_type {
                            FilterType::Blur { radius } => {
                                let mut r = *radius;
                                ui.horizontal(|ui| {
                                    ui.add_space(20.0);
                                    ui.label("radius:");
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut r)
                                                .speed(0.5)
                                                .range(0.0..=100.0),
                                        )
                                        .changed()
                                    {
                                        let mut st = self.state.write();
                                        let tl = st.active_timeline_mut();
                                        for track in &mut tl.tracks {
                                            if let Some(clip) = track
                                                .clips
                                                .iter_mut()
                                                .find(|c| c.id == clip_id)
                                            {
                                                if let Some(f) = clip.filters.get_mut(i) {
                                                    f.filter_type =
                                                        FilterType::Blur { radius: r };
                                                }
                                                break;
                                            }
                                        }
                                        st.preview_dirty = true;
                                    }
                                });
                            }
                            FilterType::Border { width, color } => {
                                let mut w = *width;
                                let mut c = *color;
                                ui.horizontal(|ui| {
                                    ui.add_space(20.0);
                                    ui.label("width:");
                                    let w_changed = ui
                                        .add(
                                            egui::DragValue::new(&mut w)
                                                .speed(0.5)
                                                .range(0.0..=50.0),
                                        )
                                        .changed();
                                    ui.label("color:");
                                    let c_changed =
                                        ui.color_edit_button_rgb(&mut c).changed();
                                    if w_changed || c_changed {
                                        let mut st = self.state.write();
                                        let tl = st.active_timeline_mut();
                                        for track in &mut tl.tracks {
                                            if let Some(clip) = track
                                                .clips
                                                .iter_mut()
                                                .find(|c| c.id == clip_id)
                                            {
                                                if let Some(f) = clip.filters.get_mut(i) {
                                                    f.filter_type = FilterType::Border {
                                                        width: w,
                                                        color: c,
                                                    };
                                                }
                                                break;
                                            }
                                        }
                                        st.preview_dirty = true;
                                    }
                                });
                            }
                            FilterType::Shadow { x, y, opacity, color } => {
                                let mut sx = *x;
                                let mut sy = *y;
                                let mut so = *opacity;
                                let mut sc = *color;
                                ui.horizontal(|ui| {
                                    ui.add_space(20.0);
                                    ui.label("x:");
                                    let c1 = ui
                                        .add(egui::DragValue::new(&mut sx).speed(0.5))
                                        .changed();
                                    ui.label("y:");
                                    let c2 = ui
                                        .add(egui::DragValue::new(&mut sy).speed(0.5))
                                        .changed();
                                    ui.label("opacity:");
                                    let c3 = ui
                                        .add(
                                            egui::DragValue::new(&mut so)
                                                .speed(0.5)
                                                .range(0.0..=100.0),
                                        )
                                        .changed();
                                    ui.label("color:");
                                    let c4 =
                                        ui.color_edit_button_rgb(&mut sc).changed();
                                    if c1 || c2 || c3 || c4 {
                                        let mut st = self.state.write();
                                        let tl = st.active_timeline_mut();
                                        for track in &mut tl.tracks {
                                            if let Some(clip) = track
                                                .clips
                                                .iter_mut()
                                                .find(|c| c.id == clip_id)
                                            {
                                                if let Some(f) = clip.filters.get_mut(i) {
                                                    f.filter_type = FilterType::Shadow {
                                                        x: sx,
                                                        y: sy,
                                                        opacity: so,
                                                        color: sc,
                                                    };
                                                }
                                                break;
                                            }
                                        }
                                        st.preview_dirty = true;
                                    }
                                });
                            }
                        }
                    }
                    if let Some(idx) = remove_idx {
                        let mut st = self.state.write();
                        let tl = st.active_timeline_mut();
                        for track in &mut tl.tracks {
                            if let Some(clip) =
                                track.clips.iter_mut().find(|c| c.id == clip_id)
                            {
                                if idx < clip.filters.len() {
                                    clip.filters.remove(idx);
                                }
                                break;
                            }
                        }
                        st.preview_dirty = true;
                    }
                }
            });

        // Effects section (external plugins)
        egui::CollapsingHeader::new("Effects")
            .default_open(true)
            .show(ui, |ui| {
                if effects_snapshot.is_empty() {
                    ui.label("No effects applied");
                } else {
                    let mut remove_idx = None;
                    for (i, effect) in effects_snapshot.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let mut enabled = effect.enabled;
                            if ui.checkbox(&mut enabled, "").changed() {
                                let mut st = self.state.write();
                                let tl = st.active_timeline_mut();
                                for track in &mut tl.tracks {
                                    if let Some(clip) =
                                        track.clips.iter_mut().find(|c| c.id == clip_id)
                                    {
                                        if let Some(fx) = clip.effects.get_mut(i) {
                                            fx.enabled = enabled;
                                        }
                                        break;
                                    }
                                }
                                st.preview_dirty = true;
                            }
                            ui.label(&effect.plugin_id);
                            if ui.small_button("X").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    }
                    if let Some(idx) = remove_idx {
                        let mut st = self.state.write();
                        let tl = st.active_timeline_mut();
                        for track in &mut tl.tracks {
                            if let Some(clip) =
                                track.clips.iter_mut().find(|c| c.id == clip_id)
                            {
                                if idx < clip.effects.len() {
                                    clip.effects.remove(idx);
                                }
                                break;
                            }
                        }
                        st.preview_dirty = true;
                    }
                }
            });
    }

    /// Show text-specific properties (font, size, decoration, color, text content).
    fn show_text_properties(
        &mut self,
        ui: &mut egui::Ui,
        clip_id: u64,
        mut text: String,
        mut font_family: String,
        mut font_size: f64,
        mut bold: bool,
        mut italic: bool,
        mut color: [f32; 4],
    ) {
        egui::CollapsingHeader::new("\u{30c6}\u{30ad}\u{30b9}\u{30c8} (Text)")
            .default_open(true)
            .show(ui, |ui| {
                let mut changed = false;

                // Text content (multiline)
                ui.label("Text:");
                if ui
                    .add(
                        egui::TextEdit::multiline(&mut text)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    changed = true;
                }

                // Font family
                ui.horizontal(|ui| {
                    ui.label("Font:");
                    if ui
                        .add(egui::TextEdit::singleline(&mut font_family).desired_width(120.0))
                        .changed()
                    {
                        changed = true;
                    }
                });

                // Font size
                ui.horizontal(|ui| {
                    ui.label("Size:");
                    if ui
                        .add(
                            egui::DragValue::new(&mut font_size)
                                .speed(1.0)
                                .range(1.0..=500.0),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });

                // Bold / Italic
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut bold, "Bold").changed() {
                        changed = true;
                    }
                    if ui.checkbox(&mut italic, "Italic").changed() {
                        changed = true;
                    }
                });

                // Text color
                ui.horizontal(|ui| {
                    ui.label("Color:");
                    let mut rgb = [color[0], color[1], color[2]];
                    if ui.color_edit_button_rgb(&mut rgb).changed() {
                        color = [rgb[0], rgb[1], rgb[2], color[3]];
                        changed = true;
                    }
                });

                if changed {
                    let mut st = self.state.write();
                    let tl = st.active_timeline_mut();
                    for track in &mut tl.tracks {
                        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                            clip.kind = ClipKind::Text {
                                text,
                                font_family,
                                font_size,
                                bold,
                                italic,
                                color,
                            };
                            break;
                        }
                    }
                    st.preview_dirty = true;
                }
            });
    }

    /// Show color-specific properties.
    fn show_color_properties(
        &mut self,
        ui: &mut egui::Ui,
        clip_id: u64,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    ) {
        egui::CollapsingHeader::new("\u{8272} (Color)")
            .default_open(true)
            .show(ui, |ui| {
                let mut rgba = [r, g, b, a];
                if ui.color_edit_button_rgba_unmultiplied(&mut rgba).changed() {
                    let mut st = self.state.write();
                    let tl = st.active_timeline_mut();
                    for track in &mut tl.tracks {
                        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                            clip.kind = ClipKind::Color {
                                r: rgba[0],
                                g: rgba[1],
                                b: rgba[2],
                                a: rgba[3],
                            };
                            break;
                        }
                    }
                    st.preview_dirty = true;
                }
            });
    }
}
