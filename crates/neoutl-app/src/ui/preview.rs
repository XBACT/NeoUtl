use std::sync::Arc;

use parking_lot::RwLock;

use neoutl_core::{Clip, ClipKind, current_segment_index};

use crate::state::AppState;

/// Which handle of the 8-point transform gizmo is being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandlePos {
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

/// What kind of drag is in progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewDragMode {
    None,
    MoveClip,
    ResizeHandle(HandlePos),
    PanCanvas,
}

const HANDLE_SIZE: f32 = 6.0;
const HANDLE_HIT_RADIUS: f32 = 8.0;

/// Estimate the native source dimensions for a clip.
/// For images this is an approximation (we'd need the cache for exact values).
fn estimate_source_size(clip: &Clip, proj_w: u32, proj_h: u32) -> (f64, f64) {
    match &clip.kind {
        ClipKind::Shape { size, .. } => (*size as f64, *size as f64),
        ClipKind::Text { text, font_size, .. } => {
            let w = (text.len() as f64 * font_size * 0.6).max(16.0);
            let h = (font_size * 1.4).max(16.0);
            (w, h)
        }
        ClipKind::Color { .. } => (proj_w as f64, proj_h as f64),
        _ => (proj_w as f64, proj_h as f64),
    }
}

/// Preview panel — displays the rendered video frame with direct manipulation.
pub struct PreviewPanel {
    state: Arc<RwLock<AppState>>,
    zoom: f32,
    pan: egui::Vec2,
    drag_mode: PreviewDragMode,
    drag_start_pos: egui::Pos2,
    /// Evaluated property values at drag start (for resize ratio computation).
    drag_start_x: f64,
    drag_start_y: f64,
    drag_start_scale: f64,
}

impl PreviewPanel {
    pub fn new(state: Arc<RwLock<AppState>>) -> Self {
        Self {
            state,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            drag_mode: PreviewDragMode::None,
            drag_start_pos: egui::Pos2::ZERO,
            drag_start_x: 0.0,
            drag_start_y: 0.0,
            drag_start_scale: 100.0,
        }
    }

    /// Convert project-space position to screen coordinates.
    fn project_to_screen(
        proj_pos: egui::Pos2,
        img_rect: egui::Rect,
        proj_w: f32,
        proj_h: f32,
    ) -> egui::Pos2 {
        let rel_x = proj_pos.x / proj_w;
        let rel_y = proj_pos.y / proj_h;
        egui::pos2(
            img_rect.left() + rel_x * img_rect.width(),
            img_rect.top() + rel_y * img_rect.height(),
        )
    }

    /// Compute the image display rect (aspect-preserving, zoom+pan adjusted).
    fn compute_img_rect(&self, available_rect: egui::Rect, proj_w: f32, proj_h: f32) -> egui::Rect {
        let scale_x = available_rect.width() / proj_w;
        let scale_y = available_rect.height() / proj_h;
        let scale = scale_x.min(scale_y) * self.zoom;

        let display_w = proj_w * scale;
        let display_h = proj_h * scale;

        egui::Rect::from_center_size(
            available_rect.center() + self.pan,
            egui::vec2(display_w, display_h),
        )
    }

    /// Get screen-space bounding rect for a clip using its animated properties.
    fn clip_screen_rect(
        &self,
        clip: &Clip,
        current_frame: i64,
        img_rect: egui::Rect,
        proj_w: f32,
        proj_h: f32,
    ) -> egui::Rect {
        let local_frame = current_frame - clip.timeline_start;
        let dur = clip.duration;
        let mp = &clip.properties.midpoints;

        let x = clip.properties.x.evaluate(local_frame, dur, mp);
        let y_val = clip.properties.y.evaluate(local_frame, dur, mp);
        let scale = clip.properties.scale.evaluate(local_frame, dur, mp);
        let rotation = clip.properties.rotation.evaluate(local_frame, dur, mp);

        let (src_w, src_h) = estimate_source_size(clip, proj_w as u32, proj_h as u32);
        let scale_factor = scale / 100.0;

        let half_w = src_w / 2.0 * scale_factor;
        let half_h = src_h / 2.0 * scale_factor;

        // Clip center in project space (AviUtl: 0,0 = canvas center)
        let cx = proj_w as f64 / 2.0 + x;
        let cy = proj_h as f64 / 2.0 + y_val;

        // Compute AABB of rotated rect
        let angle = rotation.to_radians();
        let cos_a = angle.cos();
        let sin_a = angle.sin();

        let corners = [
            (-half_w, -half_h),
            (half_w, -half_h),
            (half_w, half_h),
            (-half_w, half_h),
        ];

        let mut min_x = f64::MAX;
        let mut max_x = f64::MIN;
        let mut min_y = f64::MAX;
        let mut max_y = f64::MIN;

        for &(lx, ly) in &corners {
            let rx = lx * cos_a - ly * sin_a + cx;
            let ry = lx * sin_a + ly * cos_a + cy;
            min_x = min_x.min(rx);
            max_x = max_x.max(rx);
            min_y = min_y.min(ry);
            max_y = max_y.max(ry);
        }

        let screen_tl = Self::project_to_screen(
            egui::pos2(min_x as f32, min_y as f32),
            img_rect,
            proj_w,
            proj_h,
        );
        let screen_br = Self::project_to_screen(
            egui::pos2(max_x as f32, max_y as f32),
            img_rect,
            proj_w,
            proj_h,
        );

        egui::Rect::from_two_pos(screen_tl, screen_br)
    }

    /// Compute the 8 handle positions from a screen-space rect.
    fn handle_positions(rect: egui::Rect) -> [(HandlePos, egui::Pos2); 8] {
        [
            (HandlePos::TopLeft, rect.left_top()),
            (HandlePos::Top, egui::pos2(rect.center().x, rect.top())),
            (HandlePos::TopRight, rect.right_top()),
            (HandlePos::Left, egui::pos2(rect.left(), rect.center().y)),
            (HandlePos::Right, egui::pos2(rect.right(), rect.center().y)),
            (HandlePos::BottomLeft, rect.left_bottom()),
            (
                HandlePos::Bottom,
                egui::pos2(rect.center().x, rect.bottom()),
            ),
            (HandlePos::BottomRight, rect.right_bottom()),
        ]
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, preview_texture: Option<&egui::TextureHandle>) {
        // Transport controls + seek bar
        ui.horizontal(|ui| {
            let st = self.state.read();
            let current = st.current_frame;
            let is_playing = st.playing;
            let duration = st.active_timeline().duration_frames.max(1);
            let fps = st.active_timeline().fps.max(0.001);
            drop(st);

            if ui.button("|<").clicked() {
                self.state.write().set_frame(0);
            }
            if ui.button("<").clicked() {
                self.state.write().set_frame((current - 1).max(0));
            }
            let play_text = if is_playing { "||" } else { ">" };
            if ui.button(play_text).clicked() {
                let mut st = self.state.write();
                st.playing = !st.playing;
            }
            if ui.button(">").clicked() {
                self.state.write().set_frame(current + 1);
            }

            // Seek bar — fills remaining space
            let mut frame = current;
            let slider_width = (ui.available_width() - 200.0).max(60.0);
            if ui
                .add_sized(
                    egui::vec2(slider_width, 18.0),
                    egui::Slider::new(&mut frame, 0..=duration).show_value(false),
                )
                .changed()
            {
                self.state.write().set_frame(frame);
            }

            // Frame + timecode
            let secs = current as f64 / fps;
            let mins = (secs / 60.0) as i64;
            let rem_secs = secs - mins as f64 * 60.0;
            ui.label(format!("{current} | {mins}:{rem_secs:05.2}"));

            ui.separator();
            ui.add(egui::Slider::new(&mut self.zoom, 0.1..=10.0).text("Zoom"));
            if ui.button("Reset").clicked() {
                self.zoom = 1.0;
                self.pan = egui::Vec2::ZERO;
            }
        });

        ui.separator();

        // Video preview area
        let available = ui.available_size();
        let (rect, response) =
            ui.allocate_exact_size(available, egui::Sense::click_and_drag());

        let painter = ui.painter_at(rect);

        // Dark background
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(28, 28, 28));

        // Read project dims
        let st = self.state.read();
        let proj_w = st.active_timeline().width as f32;
        let proj_h = st.active_timeline().height as f32;
        let current_frame = st.current_frame;
        let selected_clip_id = st.selected_clip_id;
        let show_preview_grid = st.show_preview_grid;
        // Get clips at current frame for hit-testing
        let clips_at_frame: Vec<_> = st
            .active_timeline()
            .clips_at_frame(current_frame)
            .iter()
            .map(|(track_idx, clip)| (*track_idx, (*clip).clone()))
            .collect();
        drop(st);

        let img_rect = self.compute_img_rect(rect, proj_w, proj_h);

        if let Some(tex) = preview_texture {
            painter.image(
                tex.id(),
                img_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );

            // Resolution label
            painter.text(
                egui::pos2(rect.left() + 8.0, rect.top() + 8.0),
                egui::Align2::LEFT_TOP,
                format!("{}x{}", proj_w as u32, proj_h as u32),
                egui::FontId::proportional(12.0),
                egui::Color32::from_rgb(120, 120, 120),
            );
        } else {
            // No frame rendered yet — show placeholder
            let center = rect.center();
            painter.line_segment(
                [
                    egui::pos2(center.x - 20.0, center.y),
                    egui::pos2(center.x + 20.0, center.y),
                ],
                egui::Stroke::new(1.0, egui::Color32::from_rgb(80, 80, 80)),
            );
            painter.line_segment(
                [
                    egui::pos2(center.x, center.y - 20.0),
                    egui::pos2(center.x, center.y + 20.0),
                ],
                egui::Stroke::new(1.0, egui::Color32::from_rgb(80, 80, 80)),
            );
            painter.text(
                egui::pos2(rect.left() + 8.0, rect.top() + 8.0),
                egui::Align2::LEFT_TOP,
                "No preview",
                egui::FontId::proportional(12.0),
                egui::Color32::from_rgb(120, 120, 120),
            );
        }

        // XY Guide grid
        if show_preview_grid {
            self.draw_preview_grid(&painter, img_rect, proj_w, proj_h);
        }

        // Draw selection gizmo for selected clip
        if let Some(sel_id) = selected_clip_id {
            if let Some((_, clip)) = clips_at_frame.iter().find(|(_, c)| c.id == sel_id) {
                let clip_screen =
                    self.clip_screen_rect(clip, current_frame, img_rect, proj_w, proj_h);

                // Draw bounding box
                painter.rect_stroke(
                    clip_screen,
                    0.0,
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(100, 180, 255)),
                    egui::StrokeKind::Outside,
                );

                // Draw 8 handles
                for (_, handle_pos) in Self::handle_positions(clip_screen) {
                    let handle_rect = egui::Rect::from_center_size(
                        handle_pos,
                        egui::vec2(HANDLE_SIZE, HANDLE_SIZE),
                    );
                    painter.rect_filled(handle_rect, 1.0, egui::Color32::WHITE);
                    painter.rect_stroke(
                        handle_rect,
                        1.0,
                        egui::Stroke::new(1.0, egui::Color32::from_rgb(40, 40, 40)),
                        egui::StrokeKind::Outside,
                    );
                }
            }
        }

        // --- Interactions ---

        // Scroll wheel zoom toward cursor
        if response.hovered() {
            let scroll_delta = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll_delta != 0.0 && !ui.input(|i| i.modifiers.alt) {
                let old_zoom = self.zoom;
                self.zoom = (self.zoom * (1.0 + scroll_delta * 0.003)).clamp(0.1, 10.0);

                // Zoom toward cursor
                if let Some(hover) = ui.input(|i| i.pointer.hover_pos()) {
                    let focus = hover - rect.center();
                    let zoom_ratio = self.zoom / old_zoom;
                    self.pan = self.pan * zoom_ratio + focus * (zoom_ratio - 1.0);
                }
            }
        }

        // Handle middle-click or Space+primary pan
        let (mid_down, space_down) = ui.input(|i| {
            (
                i.pointer.button_down(egui::PointerButton::Middle),
                i.key_down(egui::Key::Space),
            )
        });

        // Immediate clip selection on pointer press (no drag threshold)
        let primary_pressed =
            ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
        if primary_pressed && self.drag_mode == PreviewDragMode::None && !mid_down && !space_down {
            if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                if rect.contains(pos) {
                    let mut hit = false;
                    for (_, clip) in clips_at_frame.iter().rev() {
                        let cs = self.clip_screen_rect(
                            clip,
                            current_frame,
                            img_rect,
                            proj_w,
                            proj_h,
                        );
                        if cs.contains(pos) {
                            self.state.write().selected_clip_id = Some(clip.id);
                            hit = true;
                            break;
                        }
                    }
                    if !hit {
                        self.state.write().selected_clip_id = None;
                    }
                }
            }
        }

        // Drag start
        if response.drag_started() {
            if let Some(pos) = response.interact_pointer_pos() {
                let using_primary =
                    ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));

                if mid_down || (space_down && using_primary) {
                    self.drag_mode = PreviewDragMode::PanCanvas;
                } else if using_primary {
                    // Check handles first if a clip is selected
                    let mut found_handle = false;
                    if let Some(sel_id) = selected_clip_id {
                        if let Some((_, clip)) =
                            clips_at_frame.iter().find(|(_, c)| c.id == sel_id)
                        {
                            let clip_screen = self.clip_screen_rect(
                                clip,
                                current_frame,
                                img_rect,
                                proj_w,
                                proj_h,
                            );

                            // Evaluate current property values for drag start
                            let local_frame = current_frame - clip.timeline_start;
                            let dur = clip.duration;
                            let mp = &clip.properties.midpoints;
                            let cur_x = clip.properties.x.evaluate(local_frame, dur, mp);
                            let cur_y = clip.properties.y.evaluate(local_frame, dur, mp);
                            let cur_scale =
                                clip.properties.scale.evaluate(local_frame, dur, mp);

                            for (handle, handle_center) in Self::handle_positions(clip_screen) {
                                if (pos - handle_center).length() <= HANDLE_HIT_RADIUS {
                                    self.drag_mode = PreviewDragMode::ResizeHandle(handle);
                                    self.drag_start_pos = pos;
                                    self.drag_start_x = cur_x;
                                    self.drag_start_y = cur_y;
                                    self.drag_start_scale = cur_scale;
                                    found_handle = true;
                                    break;
                                }
                            }
                        }
                    }

                    if !found_handle {
                        // Hit-test clips (top layer first = reverse order)
                        let mut hit_clip_id = None;
                        for (_, clip) in clips_at_frame.iter().rev() {
                            let clip_screen = self.clip_screen_rect(
                                clip,
                                current_frame,
                                img_rect,
                                proj_w,
                                proj_h,
                            );
                            if clip_screen.contains(pos) {
                                hit_clip_id = Some(clip.id);
                                self.drag_mode = PreviewDragMode::MoveClip;
                                self.drag_start_pos = pos;
                                break;
                            }
                        }

                        if let Some(id) = hit_clip_id {
                            self.state.write().selected_clip_id = Some(id);
                        } else {
                            // Click on empty — deselect
                            self.state.write().selected_clip_id = None;
                            self.drag_mode = PreviewDragMode::PanCanvas;
                        }
                    }
                }
            }
        }

        // Drag in progress
        if response.dragged() {
            let delta = ui.input(|i| i.pointer.delta());
            match self.drag_mode {
                PreviewDragMode::PanCanvas => {
                    self.pan += delta;
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                PreviewDragMode::MoveClip => {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    if let Some(sel_id) = selected_clip_id {
                        // Convert screen delta to project-space delta
                        let px_per_proj_x = img_rect.width() / proj_w;
                        let px_per_proj_y = img_rect.height() / proj_h;
                        let dx = delta.x as f64 / px_per_proj_x as f64;
                        let dy = delta.y as f64 / px_per_proj_y as f64;

                        let mut st = self.state.write();
                        let cf = st.current_frame;
                        let tl = st.active_timeline_mut();
                        for track in &mut tl.tracks {
                            if let Some(clip) =
                                track.clips.iter_mut().find(|c| c.id == sel_id)
                            {
                                let local_frame = cf - clip.timeline_start;
                                let seg_idx = current_segment_index(
                                    local_frame,
                                    clip.duration,
                                    &clip.properties.midpoints,
                                );
                                if let Some(seg) =
                                    clip.properties.x.segments.get_mut(seg_idx)
                                {
                                    seg.start_value += dx;
                                    seg.end_value += dx;
                                }
                                if let Some(seg) =
                                    clip.properties.y.segments.get_mut(seg_idx)
                                {
                                    seg.start_value += dy;
                                    seg.end_value += dy;
                                }
                                break;
                            }
                        }
                        st.preview_dirty = true;
                    }
                }
                PreviewDragMode::ResizeHandle(_) => {
                    if let Some(sel_id) = selected_clip_id {
                        if let Some(current_pos) = ui.input(|i| i.pointer.hover_pos()) {
                            self.apply_handle_resize(
                                sel_id, current_pos, img_rect, proj_w, proj_h,
                            );
                        }
                    }
                }
                PreviewDragMode::None => {}
            }
        }

        // Drag stop
        if response.drag_stopped() {
            self.drag_mode = PreviewDragMode::None;
        }

        // Cursor icons for hover (when not dragging)
        if self.drag_mode == PreviewDragMode::None && response.hovered() {
            if mid_down || space_down {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            } else if let Some(hover) = ui.input(|i| i.pointer.hover_pos()) {
                let mut handled = false;
                if let Some(sel_id) = selected_clip_id {
                    if let Some((_, clip)) =
                        clips_at_frame.iter().find(|(_, c)| c.id == sel_id)
                    {
                        let clip_screen = self.clip_screen_rect(
                            clip,
                            current_frame,
                            img_rect,
                            proj_w,
                            proj_h,
                        );
                        for (handle, handle_center) in Self::handle_positions(clip_screen) {
                            if (hover - handle_center).length() <= HANDLE_HIT_RADIUS {
                                let cursor = match handle {
                                    HandlePos::TopLeft | HandlePos::BottomRight => {
                                        egui::CursorIcon::ResizeNwSe
                                    }
                                    HandlePos::TopRight | HandlePos::BottomLeft => {
                                        egui::CursorIcon::ResizeNeSw
                                    }
                                    HandlePos::Top | HandlePos::Bottom => {
                                        egui::CursorIcon::ResizeVertical
                                    }
                                    HandlePos::Left | HandlePos::Right => {
                                        egui::CursorIcon::ResizeHorizontal
                                    }
                                };
                                ui.ctx().set_cursor_icon(cursor);
                                handled = true;
                                break;
                            }
                        }

                        // Check if hovering clip body
                        if !handled && clip_screen.contains(hover) {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                            handled = true;
                        }
                    }
                }
                if !handled {
                    // Check any clip body
                    for (_, clip) in clips_at_frame.iter().rev() {
                        let clip_screen = self.clip_screen_rect(
                            clip,
                            current_frame,
                            img_rect,
                            proj_w,
                            proj_h,
                        );
                        if clip_screen.contains(hover) {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            break;
                        }
                    }
                }
            }
        }
    }

    /// Draw XY guide grid over the preview canvas.
    fn draw_preview_grid(
        &self,
        painter: &egui::Painter,
        img_rect: egui::Rect,
        proj_w: f32,
        proj_h: f32,
    ) {
        let grid_color = egui::Color32::from_rgba_unmultiplied(100, 200, 255, 40);
        let center_color = egui::Color32::from_rgba_unmultiplied(100, 200, 255, 80);
        let grid_divisions = 4; // 4x4 grid

        // Center crosshairs
        let center = img_rect.center();
        painter.line_segment(
            [
                egui::pos2(img_rect.left(), center.y),
                egui::pos2(img_rect.right(), center.y),
            ],
            egui::Stroke::new(1.0, center_color),
        );
        painter.line_segment(
            [
                egui::pos2(center.x, img_rect.top()),
                egui::pos2(center.x, img_rect.bottom()),
            ],
            egui::Stroke::new(1.0, center_color),
        );

        // Grid lines
        for i in 1..grid_divisions {
            let t = i as f32 / grid_divisions as f32;
            // Horizontal
            let y = img_rect.top() + t * img_rect.height();
            painter.line_segment(
                [
                    egui::pos2(img_rect.left(), y),
                    egui::pos2(img_rect.right(), y),
                ],
                egui::Stroke::new(0.5, grid_color),
            );
            // Vertical
            let x = img_rect.left() + t * img_rect.width();
            painter.line_segment(
                [
                    egui::pos2(x, img_rect.top()),
                    egui::pos2(x, img_rect.bottom()),
                ],
                egui::Stroke::new(0.5, grid_color),
            );
        }

        // Canvas border
        painter.rect_stroke(
            img_rect,
            0.0,
            egui::Stroke::new(1.0, center_color),
            egui::StrokeKind::Outside,
        );

        // Origin label (center coordinates)
        let _ = (proj_w, proj_h);
        painter.text(
            egui::pos2(center.x + 4.0, center.y + 4.0),
            egui::Align2::LEFT_TOP,
            "0,0",
            egui::FontId::proportional(10.0),
            center_color,
        );
    }

    /// Apply handle resize to the selected clip's scale property.
    /// Uses distance-from-center ratio for uniform scaling.
    fn apply_handle_resize(
        &self,
        clip_id: u64,
        current_pos: egui::Pos2,
        img_rect: egui::Rect,
        proj_w: f32,
        proj_h: f32,
    ) {
        // Compute the clip center in screen space using drag-start values
        let clip_center_proj = egui::pos2(
            proj_w / 2.0 + self.drag_start_x as f32,
            proj_h / 2.0 + self.drag_start_y as f32,
        );
        let clip_center_screen =
            Self::project_to_screen(clip_center_proj, img_rect, proj_w, proj_h);

        let orig_dist = (self.drag_start_pos - clip_center_screen).length();
        let new_dist = (current_pos - clip_center_screen).length();

        if orig_dist < 1.0 {
            return;
        }

        let ratio = new_dist as f64 / orig_dist as f64;
        let new_scale = (self.drag_start_scale * ratio).max(1.0);

        let mut st = self.state.write();
        let cf = st.current_frame;
        let tl = st.active_timeline_mut();
        for track in &mut tl.tracks {
            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                let local_frame = cf - clip.timeline_start;
                let seg_idx = current_segment_index(
                    local_frame,
                    clip.duration,
                    &clip.properties.midpoints,
                );
                if let Some(seg) = clip.properties.scale.segments.get_mut(seg_idx) {
                    seg.start_value = new_scale;
                    seg.end_value = new_scale;
                }
                break;
            }
        }
        st.preview_dirty = true;
    }
}
