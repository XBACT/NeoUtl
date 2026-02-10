use std::sync::Arc;

use parking_lot::RwLock;

use neoutl_core::{Clip, ClipKind, ShapeType};

use crate::state::AppState;

/// Which edge of a clip is being resized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeEdge {
    Left,
    Right,
}

/// Snap result for visual feedback.
struct SnapResult {
    frame: i64,
    snap_x: Option<f32>,
}

const HEADER_WIDTH: f32 = 90.0;
const RULER_HEIGHT: f32 = 20.0;
const EDGE_THRESHOLD: f32 = 5.0;
const SNAP_THRESHOLD_PX: f32 = 8.0;

/// Timeline panel — displays tracks, clips, and the playhead.
pub struct TimelinePanel {
    state: Arc<RwLock<AppState>>,
    scroll_x: f32,
    scroll_y: f32,
    zoom_x: f32,
    track_height: f32,
    // Drag state
    drag_clip_id: Option<u64>,
    drag_offset: i64,
    // Resize state
    resize_clip_id: Option<u64>,
    resize_edge: Option<ResizeEdge>,
    // Playhead drag
    dragging_playhead: bool,
    // Snapping
    snapping_enabled: bool,
    snap_line_x: Option<f32>,
    // Context menu
    context_frame: i64,
    context_track: usize,
}

impl TimelinePanel {
    pub fn new(state: Arc<RwLock<AppState>>) -> Self {
        Self {
            state,
            scroll_x: 0.0,
            scroll_y: 0.0,
            zoom_x: 2.0, // pixels per frame
            track_height: 28.0,
            drag_clip_id: None,
            drag_offset: 0,
            resize_clip_id: None,
            resize_edge: None,
            dragging_playhead: false,
            snapping_enabled: true,
            snap_line_x: None,
            context_frame: 0,
            context_track: 0,
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        // Scene tabs
        self.draw_scene_tabs(ui);

        // Toolbar
        ui.horizontal(|ui| {
            ui.label("Timeline");
            ui.separator();

            ui.label("Zoom:");
            ui.add(
                egui::Slider::new(&mut self.zoom_x, 0.5..=20.0)
                    .text("px/frame")
                    .logarithmic(true),
            );

            ui.separator();
            ui.checkbox(&mut self.snapping_enabled, "Snap");
        });

        ui.separator();

        let available = ui.available_size();

        // Auto-ensure enough tracks to fill visible area
        {
            let visible_tracks =
                ((available.y - RULER_HEIGHT) / self.track_height).ceil() as usize;
            let min_tracks = visible_tracks.max(1);
            let mut st = self.state.write();
            let tl = st.active_timeline_mut();
            while tl.tracks.len() < min_tracks {
                let idx = tl.tracks.len();
                tl.add_track(format!("Layer {}", idx + 1));
            }
        }

        // Snapshot state to avoid holding the lock during UI
        let st = self.state.read();
        let tracks_snapshot: Vec<_> = st.active_timeline().tracks.clone();
        let duration_frames = st.active_timeline().duration_frames;
        let current_frame = st.current_frame;
        let selected_clip_id = st.selected_clip_id;
        let drag_media_idx = st.drag_media_idx;
        let show_bpm_grid = st.show_bpm_grid;
        let bpm = st.bpm;
        let fps = st.active_timeline().fps;
        drop(st);

        // Handle keyboard shortcuts
        let (key_left, key_right, key_home, key_end) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::Home),
                i.key_pressed(egui::Key::End),
            )
        });
        if key_left {
            let mut st = self.state.write();
            let f = (st.current_frame - 1).max(0);
            st.set_frame(f);
        }
        if key_right {
            let mut st = self.state.write();
            let f = st.current_frame + 1;
            st.set_frame(f);
        }
        if key_home {
            self.state.write().set_frame(0);
        }
        if key_end {
            let mut st = self.state.write();
            let end = st.active_timeline().duration_frames.max(1) - 1;
            st.set_frame(end);
        }

        // Two-column layout: header | clip area
        ui.horizontal(|ui| {
            // LEFT: Track headers (fixed width)
            let header_height = available.y - ui.spacing().item_spacing.y;
            ui.vertical(|ui| {
                ui.set_min_width(HEADER_WIDTH);
                ui.set_max_width(HEADER_WIDTH);
                ui.set_min_height(header_height);

                // Ruler spacer
                ui.allocate_space(egui::vec2(HEADER_WIDTH, RULER_HEIGHT));

                // Track headers — sync scroll with clip area
                let header_clip = egui::Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(HEADER_WIDTH, header_height - RULER_HEIGHT),
                );
                ui.set_clip_rect(header_clip);

                for (i, track) in tracks_snapshot.iter().enumerate() {
                    let track_y = header_clip.top() - self.scroll_y + i as f32 * self.track_height;
                    if track_y + self.track_height < header_clip.top()
                        || track_y > header_clip.bottom()
                    {
                        continue; // off-screen
                    }

                    let track_rect = egui::Rect::from_min_size(
                        egui::pos2(header_clip.left(), track_y),
                        egui::vec2(HEADER_WIDTH, self.track_height),
                    );

                    let painter = ui.painter_at(header_clip);

                    let bg = if i % 2 == 0 {
                        egui::Color32::from_rgb(60, 60, 60)
                    } else {
                        egui::Color32::from_rgb(44, 44, 44)
                    };
                    painter.rect_filled(track_rect, 0.0, bg);

                    // Track name
                    painter.text(
                        egui::pos2(track_rect.left() + 6.0, track_rect.top() + 6.0),
                        egui::Align2::LEFT_TOP,
                        &track.name,
                        egui::FontId::proportional(11.0),
                        egui::Color32::from_rgb(200, 200, 200),
                    );

                    // Mute button
                    let mute_label = if track.muted { "M!" } else { "M" };
                    let mute_color = if track.muted {
                        egui::Color32::from_rgb(255, 100, 100)
                    } else {
                        egui::Color32::from_rgb(120, 120, 120)
                    };
                    painter.text(
                        egui::pos2(track_rect.left() + 6.0, track_rect.top() + 22.0),
                        egui::Align2::LEFT_TOP,
                        mute_label,
                        egui::FontId::proportional(10.0),
                        mute_color,
                    );

                    // Separator
                    painter.line_segment(
                        [
                            egui::pos2(header_clip.left(), track_rect.bottom()),
                            egui::pos2(header_clip.right(), track_rect.bottom()),
                        ],
                        egui::Stroke::new(0.5, egui::Color32::from_rgb(68, 68, 68)),
                    );
                }
            });

            // Vertical separator
            ui.separator();

            // RIGHT: Clip area with scroll
            let clip_area_width = available.x - HEADER_WIDTH - 12.0; // account for separator/spacing
            let clip_area_height = available.y - ui.spacing().item_spacing.y;

            let total_content_width =
                (duration_frames.max(300) as f32 * self.zoom_x).max(clip_area_width);
            let total_content_height =
                (tracks_snapshot.len() as f32 * self.track_height).max(clip_area_height - RULER_HEIGHT);

            // Allocate the clip area
            let (area_rect, area_response) = ui.allocate_exact_size(
                egui::vec2(clip_area_width, clip_area_height),
                egui::Sense::click_and_drag(),
            );

            // Handle Alt+Scroll zoom toward cursor
            if area_response.hovered() {
                let (alt_scroll, mid_pressed, mid_delta) = ui.input(|i| {
                    let alt_s = if i.modifiers.alt { i.smooth_scroll_delta.y } else { 0.0 };
                    let mid = i.pointer.button_down(egui::PointerButton::Middle);
                    let delta = i.pointer.delta();
                    (alt_s, mid, delta)
                });

                if alt_scroll != 0.0 {
                    let old_zoom = self.zoom_x;
                    self.zoom_x = (self.zoom_x * (1.0 + alt_scroll * 0.005)).clamp(0.5, 20.0);
                    // Keep the frame under cursor fixed
                    if let Some(hover_pos) = ui.input(|i| i.pointer.hover_pos()) {
                        let cursor_x = hover_pos.x - area_rect.left() + self.scroll_x;
                        let frame_under_cursor = cursor_x / old_zoom;
                        let new_x = frame_under_cursor * self.zoom_x;
                        self.scroll_x += new_x - cursor_x;
                        self.scroll_x = self.scroll_x.max(0.0);
                    }
                }

                // Middle-click pan
                if mid_pressed {
                    self.scroll_x = (self.scroll_x - mid_delta.x).max(0.0);
                    self.scroll_y = (self.scroll_y - mid_delta.y).max(0.0);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
            }

            // Clamp scroll
            self.scroll_x = self
                .scroll_x
                .clamp(0.0, (total_content_width - clip_area_width).max(0.0));
            self.scroll_y = self.scroll_y.clamp(
                0.0,
                (total_content_height - (clip_area_height - RULER_HEIGHT)).max(0.0),
            );

            let painter = ui.painter_at(area_rect);

            // Background
            painter.rect_filled(area_rect, 0.0, egui::Color32::from_rgb(40, 40, 40));

            // Ruler
            let ruler_rect = egui::Rect::from_min_size(
                area_rect.min,
                egui::vec2(clip_area_width, RULER_HEIGHT),
            );
            painter.rect_filled(ruler_rect, 0.0, egui::Color32::from_rgb(56, 56, 56));

            // Frame markers in ruler
            let frame_step = (30.0 / self.zoom_x).max(1.0) as i64;
            let visible_start_frame = (self.scroll_x / self.zoom_x) as i64;
            let visible_end_frame =
                ((self.scroll_x + clip_area_width) / self.zoom_x) as i64 + 1;

            let mut frame = (visible_start_frame / frame_step) * frame_step;
            while frame <= visible_end_frame {
                let x = area_rect.left() + frame as f32 * self.zoom_x - self.scroll_x;
                if x >= area_rect.left() && x <= area_rect.right() {
                    if frame % (frame_step * 5) == 0 {
                        painter.line_segment(
                            [
                                egui::pos2(x, ruler_rect.top()),
                                egui::pos2(x, ruler_rect.bottom()),
                            ],
                            egui::Stroke::new(1.0, egui::Color32::from_rgb(100, 100, 100)),
                        );
                        painter.text(
                            egui::pos2(x + 2.0, ruler_rect.top() + 2.0),
                            egui::Align2::LEFT_TOP,
                            format!("{frame}"),
                            egui::FontId::proportional(10.0),
                            egui::Color32::from_rgb(150, 150, 150),
                        );
                    } else if frame % frame_step == 0 {
                        painter.line_segment(
                            [
                                egui::pos2(x, ruler_rect.top() + RULER_HEIGHT * 0.5),
                                egui::pos2(x, ruler_rect.bottom()),
                            ],
                            egui::Stroke::new(0.5, egui::Color32::from_rgb(60, 60, 60)),
                        );
                    }
                }
                frame += frame_step;
            }

            // BPM grid lines
            if show_bpm_grid && bpm > 0.0 && fps > 0.0 {
                let frames_per_beat = fps * 60.0 / bpm;
                let tracks_rect = egui::Rect::from_min_max(
                    egui::pos2(area_rect.left(), area_rect.top() + RULER_HEIGHT),
                    area_rect.max,
                );
                let mut beat: f64 = 0.0;
                loop {
                    let beat_frame = (beat * frames_per_beat) as i64;
                    let x = area_rect.left() + beat_frame as f32 * self.zoom_x - self.scroll_x;
                    if x > area_rect.right() {
                        break;
                    }
                    if x >= area_rect.left() {
                        let is_bar = (beat as i64) % 4 == 0;
                        let stroke = if is_bar {
                            egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(200, 140, 60, 60))
                        } else {
                            egui::Stroke::new(0.5, egui::Color32::from_rgba_unmultiplied(200, 140, 60, 30))
                        };
                        painter.line_segment(
                            [
                                egui::pos2(x, tracks_rect.top()),
                                egui::pos2(x, tracks_rect.bottom()),
                            ],
                            stroke,
                        );
                    }
                    beat += 1.0;
                    if beat > 10000.0 {
                        break;
                    }
                }
            }

            // Tracks area below ruler
            let tracks_rect = egui::Rect::from_min_max(
                egui::pos2(area_rect.left(), area_rect.top() + RULER_HEIGHT),
                area_rect.max,
            );

            // Collect clip rects for hit-testing
            let mut clip_rects: Vec<(u64, egui::Rect, usize)> = Vec::new();

            // Draw tracks
            for (i, track) in tracks_snapshot.iter().enumerate() {
                let track_y =
                    tracks_rect.top() + i as f32 * self.track_height - self.scroll_y;
                if track_y + self.track_height < tracks_rect.top()
                    || track_y > tracks_rect.bottom()
                {
                    // Still need to collect clip rects for off-screen tracks
                    for clip in &track.clips {
                        let clip_x =
                            area_rect.left() + clip.timeline_start as f32 * self.zoom_x - self.scroll_x;
                        let clip_w = clip.duration as f32 * self.zoom_x;
                        let clip_rect = egui::Rect::from_min_size(
                            egui::pos2(clip_x, track_y + 2.0),
                            egui::vec2(clip_w, self.track_height - 4.0),
                        );
                        clip_rects.push((clip.id, clip_rect, i));
                    }
                    continue;
                }

                // Track background
                let track_color = if i % 2 == 0 {
                    egui::Color32::from_rgb(48, 48, 48)
                } else {
                    egui::Color32::from_rgb(44, 44, 44)
                };

                let visible_track_rect = egui::Rect::from_min_size(
                    egui::pos2(area_rect.left(), track_y),
                    egui::vec2(clip_area_width, self.track_height),
                )
                .intersect(tracks_rect);

                if visible_track_rect.is_positive() {
                    painter.rect_filled(visible_track_rect, 0.0, track_color);
                }

                // Draw clips
                for clip in &track.clips {
                    let clip_x =
                        area_rect.left() + clip.timeline_start as f32 * self.zoom_x - self.scroll_x;
                    let clip_w = clip.duration as f32 * self.zoom_x;
                    let clip_rect = egui::Rect::from_min_size(
                        egui::pos2(clip_x, track_y + 2.0),
                        egui::vec2(clip_w, self.track_height - 4.0),
                    );

                    clip_rects.push((clip.id, clip_rect, i));

                    // Only draw if visible
                    let draw_rect = clip_rect.intersect(tracks_rect);
                    if !draw_rect.is_positive() {
                        continue;
                    }

                    // Clip color based on type
                    let clip_color = clip_kind_color(&clip.kind);

                    // Muted track = dimmed clips
                    let clip_color = if track.muted {
                        clip_color.linear_multiply(0.4)
                    } else {
                        clip_color
                    };

                    painter.rect_filled(clip_rect, 3.0, clip_color);

                    // Selected clip gets gold border
                    let is_selected = selected_clip_id == Some(clip.id);
                    let border_stroke = if is_selected {
                        egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 200, 50))
                    } else {
                        egui::Stroke::new(1.0, clip_color.linear_multiply(1.3))
                    };
                    painter.rect_stroke(
                        clip_rect,
                        3.0,
                        border_stroke,
                        egui::StrokeKind::Outside,
                    );

                    // Clip name
                    let text_rect = clip_rect.shrink(4.0);
                    if text_rect.width() > 20.0 && text_rect.intersects(tracks_rect) {
                        painter.text(
                            text_rect.left_top(),
                            egui::Align2::LEFT_TOP,
                            &clip.name,
                            egui::FontId::proportional(10.0),
                            egui::Color32::WHITE,
                        );
                    }

                    // Audio waveform placeholder (draw flat line for audio clips)
                    if matches!(clip.kind, ClipKind::Audio { .. }) && clip_rect.width() > 10.0 {
                        let wave_y = clip_rect.center().y;
                        painter.line_segment(
                            [
                                egui::pos2(clip_rect.left() + 2.0, wave_y),
                                egui::pos2(clip_rect.right() - 2.0, wave_y),
                            ],
                            egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 80)),
                        );
                    }

                    // Draw midpoint markers
                    for &mp in &clip.properties.midpoints {
                        let mp_x = clip_x + mp as f32 * self.zoom_x;
                        if mp_x > clip_rect.left() && mp_x < clip_rect.right() {
                            let draw_mp_x = mp_x.clamp(tracks_rect.left(), tracks_rect.right());
                            painter.line_segment(
                                [
                                    egui::pos2(draw_mp_x, clip_rect.top()),
                                    egui::pos2(draw_mp_x, clip_rect.bottom()),
                                ],
                                egui::Stroke::new(
                                    1.0,
                                    egui::Color32::from_rgb(255, 255, 200),
                                ),
                            );
                        }
                    }
                }

                // Track separator
                let sep_y = track_y + self.track_height;
                if sep_y > tracks_rect.top() && sep_y < tracks_rect.bottom() {
                    painter.line_segment(
                        [
                            egui::pos2(area_rect.left(), sep_y),
                            egui::pos2(area_rect.right(), sep_y),
                        ],
                        egui::Stroke::new(0.5, egui::Color32::from_rgb(68, 68, 68)),
                    );
                }
            }

            // Playhead
            let playhead_x =
                area_rect.left() + current_frame as f32 * self.zoom_x - self.scroll_x;
            if playhead_x >= area_rect.left() && playhead_x <= area_rect.right() {
                // Triangular playhead marker in ruler
                let tri_size = 8.0;
                let tri_top = ruler_rect.top() + 2.0;
                let tri_points = vec![
                    egui::pos2(playhead_x, tri_top + tri_size),
                    egui::pos2(playhead_x - tri_size * 0.6, tri_top),
                    egui::pos2(playhead_x + tri_size * 0.6, tri_top),
                ];
                painter.add(egui::Shape::convex_polygon(
                    tri_points,
                    egui::Color32::from_rgb(255, 80, 80),
                    egui::Stroke::NONE,
                ));

                // Playhead line
                painter.line_segment(
                    [
                        egui::pos2(playhead_x, ruler_rect.bottom()),
                        egui::pos2(playhead_x, area_rect.bottom()),
                    ],
                    egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 80, 80)),
                );
            }

            // Snap indicator line
            if let Some(snap_x) = self.snap_line_x {
                if snap_x >= area_rect.left() && snap_x <= area_rect.right() {
                    painter.line_segment(
                        [
                            egui::pos2(snap_x, tracks_rect.top()),
                            egui::pos2(snap_x, area_rect.bottom()),
                        ],
                        egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 255, 100)),
                    );
                }
            }

            // --- Interactions ---
            self.snap_line_x = None;
            let pointer_pos = area_response.interact_pointer_pos();

            // Cursor icons (when not dragging)
            if !self.dragging_playhead
                && self.drag_clip_id.is_none()
                && self.resize_clip_id.is_none()
            {
                if let Some(hover) = ui.input(|i| i.pointer.hover_pos()) {
                    if area_rect.contains(hover) {
                        if hover.y < ruler_rect.bottom() {
                            // Ruler area — default cursor
                        } else {
                            let mut set_cursor = false;
                            for &(_, clip_rect, _) in clip_rects.iter().rev() {
                                if clip_rect.contains(hover) {
                                    let dist_left = (hover.x - clip_rect.left()).abs();
                                    let dist_right = (hover.x - clip_rect.right()).abs();
                                    if dist_left <= EDGE_THRESHOLD || dist_right <= EDGE_THRESHOLD {
                                        ui.ctx()
                                            .set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                    } else {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                                    }
                                    set_cursor = true;
                                    break;
                                }
                            }
                            if !set_cursor {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                            }
                        }
                    }
                }
            }

            // Handle playhead dragging
            if self.dragging_playhead {
                if area_response.dragged() {
                    if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                        let frame_at_pos =
                            ((pos.x - area_rect.left() + self.scroll_x) / self.zoom_x).max(0.0) as i64;
                        self.state.write().set_frame(frame_at_pos);
                    }
                }
                if area_response.drag_stopped() {
                    self.dragging_playhead = false;
                }
            }

            // Handle clip drag in progress
            if area_response.dragged() && !self.dragging_playhead {
                if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                    if let Some(drag_id) = self.drag_clip_id {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        let raw_frame =
                            ((pos.x - area_rect.left() + self.scroll_x) / self.zoom_x).max(0.0)
                                as i64;
                        let new_start = (raw_frame - self.drag_offset).max(0);

                        // Apply snapping
                        let snapped = if self.snapping_enabled {
                            self.snap_frame(
                                new_start,
                                &tracks_snapshot,
                                Some(drag_id),
                                current_frame,
                                area_rect.left(),
                            )
                        } else {
                            SnapResult {
                                frame: new_start,
                                snap_x: None,
                            }
                        };
                        self.snap_line_x = snapped.snap_x;

                        // Calculate target track from Y position (layer movement)
                        let target_track = ((pos.y - tracks_rect.top() + self.scroll_y)
                            / self.track_height)
                            .max(0.0) as usize;

                        let mut st = self.state.write();
                        let tl = st.active_timeline_mut();
                        let target_track =
                            target_track.min(tl.tracks.len().saturating_sub(1));

                        // Update horizontal position
                        let mut source_track_idx = None;
                        for (ti, track) in tl.tracks.iter_mut().enumerate() {
                            if let Some(clip) =
                                track.clips.iter_mut().find(|c| c.id == drag_id)
                            {
                                clip.timeline_start = snapped.frame;
                                source_track_idx = Some(ti);
                                break;
                            }
                        }

                        // Move between layers if target differs
                        if let Some(src) = source_track_idx {
                            if src != target_track && target_track < tl.tracks.len() {
                                if let Some(idx) = tl.tracks[src]
                                    .clips
                                    .iter()
                                    .position(|c| c.id == drag_id)
                                {
                                    let clip = tl.tracks[src].clips.remove(idx);
                                    tl.tracks[target_track].clips.push(clip);
                                }
                            }
                        }
                        // preview_dirty deferred to drag release (avoids stutter)
                    } else if let Some(resize_id) = self.resize_clip_id {
                        ui.ctx()
                            .set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        let frame_at_pos =
                            ((pos.x - area_rect.left() + self.scroll_x) / self.zoom_x).max(0.0)
                                as i64;
                        let mut st = self.state.write();
                        let tl = st.active_timeline_mut();
                        for track in &mut tl.tracks {
                            if let Some(clip) =
                                track.clips.iter_mut().find(|c| c.id == resize_id)
                            {
                                match self.resize_edge {
                                    Some(ResizeEdge::Left) => {
                                        let end = clip.timeline_start + clip.duration;
                                        let new_start = frame_at_pos.min(end - 1).max(0);
                                        clip.duration = end - new_start;
                                        clip.timeline_start = new_start;
                                    }
                                    Some(ResizeEdge::Right) => {
                                        let new_dur =
                                            (frame_at_pos - clip.timeline_start).max(1);
                                        clip.duration = new_dur;
                                    }
                                    None => {}
                                }
                                break;
                            }
                        }
                        // preview_dirty deferred to drag release
                    }
                }
            }

            // Handle drag/resize release
            if area_response.drag_stopped() {
                if self.drag_clip_id.is_some() || self.resize_clip_id.is_some() {
                    self.drag_clip_id = None;
                    self.resize_clip_id = None;
                    self.resize_edge = None;
                    self.snap_line_x = None;
                    // Recalculate timeline duration
                    let mut st = self.state.write();
                    let tl = st.active_timeline_mut();
                    tl.duration_frames = tl
                        .tracks
                        .iter()
                        .flat_map(|t| &t.clips)
                        .map(|c| c.timeline_start + c.duration)
                        .max()
                        .unwrap_or(0);
                    st.preview_dirty = true;
                }

                // Handle internal drag from media browser
                if drag_media_idx.is_some() {
                    self.state.write().drag_media_idx = None;
                }
            }

            // Capture right-click position for context menu
            if area_response.secondary_clicked() {
                if let Some(pos) = area_response.interact_pointer_pos() {
                    self.context_frame =
                        ((pos.x - area_rect.left() + self.scroll_x) / self.zoom_x)
                            .max(0.0) as i64;
                    self.context_track =
                        ((pos.y - tracks_rect.top() + self.scroll_y) / self.track_height)
                            .max(0.0) as usize;
                }
            }

            // Right-click context menu
            let ctx_frame = self.context_frame;
            let ctx_track = self.context_track;
            let mut add_image = false;
            let mut add_color = false;
            let mut add_shape: Option<ShapeType> = None;
            let mut add_text = false;
            let mut add_scene: Option<usize> = None;

            area_response.context_menu(|ui| {
                ui.menu_button("Add Media Object", |ui| {
                    if ui.button("\u{753b}\u{50cf} (Image)").clicked() {
                        add_image = true;
                        ui.close_menu();
                    }
                    if ui.button("\u{8272} (Color)").clicked() {
                        add_color = true;
                        ui.close_menu();
                    }
                    ui.menu_button("\u{56f3}\u{5f62} (Shape)", |ui| {
                        if ui
                            .button("\u{56db}\u{89d2}\u{5f62} (Rectangle)")
                            .clicked()
                        {
                            add_shape = Some(ShapeType::Rectangle);
                            ui.close_menu();
                        }
                        if ui.button("\u{5186} (Circle)").clicked() {
                            add_shape = Some(ShapeType::Circle);
                            ui.close_menu();
                        }
                        if ui
                            .button("\u{4e09}\u{89d2}\u{5f62} (Triangle)")
                            .clicked()
                        {
                            add_shape = Some(ShapeType::Triangle);
                            ui.close_menu();
                        }
                    });
                    if ui
                        .button("\u{30c6}\u{30ad}\u{30b9}\u{30c8} (Text)")
                        .clicked()
                    {
                        add_text = true;
                        ui.close_menu();
                    }
                    // Scene submenu — list available scenes to embed
                    let num_scenes = self.state.read().project.scenes.len();
                    if num_scenes > 1 {
                        let active_scene = self.state.read().active_scene;
                        ui.menu_button("\u{30b7}\u{30fc}\u{30f3} (Scene)", |ui| {
                            let st = self.state.read();
                            for (idx, scene) in st.project.scenes.iter().enumerate() {
                                if idx == active_scene {
                                    continue; // can't embed self
                                }
                                if ui.button(&scene.name).clicked() {
                                    add_scene = Some(idx);
                                    ui.close_menu();
                                }
                            }
                        });
                    }
                });
            });

            // Handle context menu actions
            if add_image {
                if let Some(paths) = rfd::FileDialog::new()
                    .add_filter(
                        "Images",
                        &["png", "jpg", "jpeg", "bmp", "gif", "webp", "tiff"],
                    )
                    .pick_files()
                {
                    let mut st = self.state.write();
                    for path in paths {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Image".to_string());
                        let clip_id = st.alloc_clip_id();
                        let kind = ClipKind::Image {
                            path: path.to_string_lossy().into_owned(),
                        };
                        let clip = Clip::new(clip_id, name, kind, ctx_frame, 150);
                        let tl = st.active_timeline_mut();
                        while tl.tracks.len() <= ctx_track {
                            let idx = tl.tracks.len();
                            tl.add_track(format!("Layer {}", idx + 1));
                        }
                        tl.add_clip(ctx_track, clip);
                    }
                    st.preview_dirty = true;
                }
            }
            if add_color {
                let mut st = self.state.write();
                let clip_id = st.alloc_clip_id();
                let kind = ClipKind::Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                };
                let clip = Clip::new(clip_id, "Color".to_string(), kind, ctx_frame, 150);
                let tl = st.active_timeline_mut();
                while tl.tracks.len() <= ctx_track {
                    let idx = tl.tracks.len();
                    tl.add_track(format!("Layer {}", idx + 1));
                }
                tl.add_clip(ctx_track, clip);
                st.preview_dirty = true;
            }
            if let Some(shape) = add_shape {
                let mut st = self.state.write();
                let clip_id = st.alloc_clip_id();
                let kind = ClipKind::Shape {
                    shape,
                    color: [1.0, 1.0, 1.0, 1.0],
                    size: 200,
                };
                let name = format!("Shape: {}", shape.label());
                let clip = Clip::new(clip_id, name, kind, ctx_frame, 150);
                let tl = st.active_timeline_mut();
                while tl.tracks.len() <= ctx_track {
                    let idx = tl.tracks.len();
                    tl.add_track(format!("Layer {}", idx + 1));
                }
                tl.add_clip(ctx_track, clip);
                st.preview_dirty = true;
            }
            if add_text {
                let mut st = self.state.write();
                let clip_id = st.alloc_clip_id();
                let kind = ClipKind::Text {
                    text: "Text".to_string(),
                    font_family: "Meiryo".to_string(),
                    font_size: 48.0,
                    bold: false,
                    italic: false,
                    color: [1.0, 1.0, 1.0, 1.0],
                };
                let clip = Clip::new(
                    clip_id,
                    "\u{30c6}\u{30ad}\u{30b9}\u{30c8}".to_string(),
                    kind,
                    ctx_frame,
                    150,
                );
                let tl = st.active_timeline_mut();
                while tl.tracks.len() <= ctx_track {
                    let idx = tl.tracks.len();
                    tl.add_track(format!("Layer {}", idx + 1));
                }
                tl.add_clip(ctx_track, clip);
                st.preview_dirty = true;
            }
            if let Some(scene_id) = add_scene {
                let mut st = self.state.write();
                let clip_id = st.alloc_clip_id();
                let scene_name = st.project.scenes[scene_id].name.clone();
                let kind = ClipKind::SceneClip { scene_id };
                let clip = Clip::new(clip_id, scene_name, kind, ctx_frame, 150);
                let tl = st.active_timeline_mut();
                while tl.tracks.len() <= ctx_track {
                    let idx = tl.tracks.len();
                    tl.add_track(format!("Layer {}", idx + 1));
                }
                tl.add_clip(ctx_track, clip);
                st.preview_dirty = true;
            }

            // Immediate click detection — select clip on pointer press (no drag threshold)
            let primary_pressed =
                ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
            if primary_pressed
                && self.drag_clip_id.is_none()
                && self.resize_clip_id.is_none()
                && !self.dragging_playhead
            {
                if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                    if area_rect.contains(pos) {
                        if pos.y >= ruler_rect.bottom() {
                            // Hit-test clips for immediate selection
                            let mut hit = false;
                            for &(clip_id, clip_rect, _) in clip_rects.iter().rev() {
                                if clip_rect.contains(pos) {
                                    self.state.write().selected_clip_id = Some(clip_id);
                                    hit = true;
                                    break;
                                }
                            }
                            if !hit {
                                // Empty area → deselect, move playhead
                                let frame_at_pos =
                                    ((pos.x - area_rect.left() + self.scroll_x) / self.zoom_x)
                                        .max(0.0) as i64;
                                let mut st = self.state.write();
                                st.set_frame(frame_at_pos);
                                st.selected_clip_id = None;
                            }
                        } else {
                            // Ruler → move playhead immediately
                            let frame_at_pos =
                                ((pos.x - area_rect.left() + self.scroll_x) / self.zoom_x)
                                    .max(0.0) as i64;
                            self.state.write().set_frame(frame_at_pos);
                        }
                    }
                }
            }

            // Handle drag start — initiate clip drag, resize, or playhead drag
            if area_response.drag_started() {
                if let Some(pos) = pointer_pos {
                    // Check if click is in ruler zone (playhead drag)
                    if pos.y < ruler_rect.bottom() && pos.y >= ruler_rect.top() {
                        self.dragging_playhead = true;
                        let frame_at_pos =
                            ((pos.x - area_rect.left() + self.scroll_x) / self.zoom_x).max(0.0)
                                as i64;
                        self.state.write().set_frame(frame_at_pos);
                    } else {
                        // Check clips
                        let mut hit_clip = false;

                        for &(clip_id, clip_rect, _track_idx) in clip_rects.iter().rev() {
                            if !clip_rect.contains(pos) {
                                continue;
                            }

                            let dist_left = (pos.x - clip_rect.left()).abs();
                            let dist_right = (pos.x - clip_rect.right()).abs();

                            if dist_left <= EDGE_THRESHOLD {
                                self.resize_clip_id = Some(clip_id);
                                self.resize_edge = Some(ResizeEdge::Left);
                                self.state.write().selected_clip_id = Some(clip_id);
                                hit_clip = true;
                                break;
                            } else if dist_right <= EDGE_THRESHOLD {
                                self.resize_clip_id = Some(clip_id);
                                self.resize_edge = Some(ResizeEdge::Right);
                                self.state.write().selected_clip_id = Some(clip_id);
                                hit_clip = true;
                                break;
                            } else {
                                // Drag clip body
                                let frame_at_pos =
                                    ((pos.x - area_rect.left() + self.scroll_x) / self.zoom_x)
                                        .max(0.0) as i64;
                                let st = self.state.read();
                                let clip_start = st
                                    .active_timeline()
                                    .tracks
                                    .iter()
                                    .flat_map(|t| &t.clips)
                                    .find(|c| c.id == clip_id)
                                    .map(|c| c.timeline_start)
                                    .unwrap_or(0);
                                drop(st);

                                self.drag_clip_id = Some(clip_id);
                                self.drag_offset = frame_at_pos - clip_start;
                                self.state.write().selected_clip_id = Some(clip_id);
                                hit_clip = true;
                                break;
                            }
                        }

                        if !hit_clip {
                            // Click on empty area → move playhead, deselect
                            let frame_at_pos = ((pos.x - area_rect.left() + self.scroll_x)
                                / self.zoom_x)
                                .max(0.0) as i64;
                            let mut st = self.state.write();
                            st.set_frame(frame_at_pos);
                            st.selected_clip_id = None;
                        }
                    }
                }
            }
        });
    }

    /// Draw scene tabs above the timeline.
    fn draw_scene_tabs(&mut self, ui: &mut egui::Ui) {
        let st = self.state.read();
        let num_scenes = st.project.scenes.len();
        let active = st.active_scene;
        let scene_names: Vec<_> = st.project.scenes.iter().map(|s| s.name.clone()).collect();
        drop(st);

        if num_scenes <= 1 {
            return; // Don't show tabs if there's only Root
        }

        ui.horizontal(|ui| {
            for (idx, name) in scene_names.iter().enumerate() {
                let selected = idx == active;
                if ui.selectable_label(selected, name).clicked() && !selected {
                    let mut st = self.state.write();
                    st.active_scene = idx;
                    st.current_frame = 0;
                    st.selected_clip_id = None;
                    st.preview_dirty = true;
                }
            }
        });
        ui.separator();
    }

    /// Snap a frame to nearby edges (playhead, other clip boundaries).
    fn snap_frame(
        &self,
        frame: i64,
        tracks: &[neoutl_core::Track],
        exclude_id: Option<u64>,
        playhead: i64,
        area_left: f32,
    ) -> SnapResult {
        let threshold_frames = (SNAP_THRESHOLD_PX / self.zoom_x).ceil() as i64;
        let mut best_frame = frame;
        let mut best_dist = i64::MAX;

        // Snap to playhead
        let d = (frame - playhead).abs();
        if d <= threshold_frames && d < best_dist {
            best_dist = d;
            best_frame = playhead;
        }

        // Snap to other clip edges
        for track in tracks {
            for clip in &track.clips {
                if Some(clip.id) == exclude_id {
                    continue;
                }
                // Snap to clip start
                let d = (frame - clip.timeline_start).abs();
                if d <= threshold_frames && d < best_dist {
                    best_dist = d;
                    best_frame = clip.timeline_start;
                }
                // Snap to clip end
                let end = clip.timeline_start + clip.duration;
                let d = (frame - end).abs();
                if d <= threshold_frames && d < best_dist {
                    best_dist = d;
                    best_frame = end;
                }
            }
        }

        let snap_x = if best_frame != frame {
            Some(area_left + best_frame as f32 * self.zoom_x - self.scroll_x)
        } else {
            None
        };

        SnapResult {
            frame: best_frame,
            snap_x,
        }
    }
}

/// Map ClipKind to timeline display color.
fn clip_kind_color(kind: &ClipKind) -> egui::Color32 {
    match kind {
        ClipKind::Video { .. } => egui::Color32::from_rgb(70, 130, 180),
        ClipKind::Audio { .. } => egui::Color32::from_rgb(70, 180, 70),
        ClipKind::Image { .. } => egui::Color32::from_rgb(180, 130, 70),
        ClipKind::Color { .. } => egui::Color32::from_rgb(150, 70, 180),
        ClipKind::Title { .. } => egui::Color32::from_rgb(180, 180, 70),
        ClipKind::Shape { .. } => egui::Color32::from_rgb(180, 100, 180),
        ClipKind::Text { .. } => egui::Color32::from_rgb(80, 200, 200),
        ClipKind::SceneClip { .. } => egui::Color32::from_rgb(200, 100, 60),
    }
}
