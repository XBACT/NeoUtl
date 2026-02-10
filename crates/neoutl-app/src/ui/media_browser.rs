use std::path::PathBuf;
use std::sync::Arc;

use neoutl_core::{Clip, ClipKind};
use parking_lot::RwLock;

use crate::state::AppState;

/// Media browser panel — shows imported media files.
pub struct MediaBrowserPanel {
    state: Arc<RwLock<AppState>>,
    media_items: Vec<MediaItem>,
    filter: String,
}

struct MediaItem {
    name: String,
    path: PathBuf,
    kind: MediaItemKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MediaItemKind {
    Video,
    Audio,
    Image,
}

impl MediaBrowserPanel {
    pub fn new(state: Arc<RwLock<AppState>>) -> Self {
        Self {
            state,
            media_items: Vec::new(),
            filter: String::new(),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Media");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Import").clicked() {
                    self.import_media();
                }
            });
        });
        ui.separator();

        // Search filter
        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.text_edit_singleline(&mut self.filter);
        });

        ui.separator();

        if self.media_items.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label("No media imported.\nClick Import to add files.");
            });
        } else {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut add_to_timeline: Option<usize> = None;

                for (idx, item) in self.media_items.iter().enumerate() {
                    if !self.filter.is_empty()
                        && !item
                            .name
                            .to_lowercase()
                            .contains(&self.filter.to_lowercase())
                    {
                        continue;
                    }

                    let response = ui.horizontal(|ui| {
                        let icon = match item.kind {
                            MediaItemKind::Video => "[V]",
                            MediaItemKind::Audio => "[A]",
                            MediaItemKind::Image => "[I]",
                        };
                        ui.label(icon);
                        let r = ui.selectable_label(false, &item.name);

                        if ui.small_button("+ Timeline").clicked() {
                            add_to_timeline = Some(idx);
                        }
                        r
                    }).inner;

                    if response.drag_started() {
                        self.state.write().drag_media_idx = Some(idx);
                    }
                }

                if let Some(idx) = add_to_timeline {
                    self.add_item_to_timeline(idx);
                }
            });
        }
    }

    fn import_media(&mut self) {
        let files = rfd::FileDialog::new()
            .add_filter(
                "Media Files",
                &[
                    "png", "jpg", "jpeg", "bmp", "gif", "webp", "tiff", "tif",
                    "mp4", "avi", "mkv", "mov", "wmv", "webm",
                    "mp3", "wav", "flac", "ogg", "aac",
                ],
            )
            .add_filter("Images", &["png", "jpg", "jpeg", "bmp", "gif", "webp", "tiff"])
            .add_filter("Video", &["mp4", "avi", "mkv", "mov", "wmv", "webm"])
            .add_filter("Audio", &["mp3", "wav", "flac", "ogg", "aac"])
            .pick_files();

        if let Some(paths) = files {
            for path in paths {
                self.add_media(path);
            }
        }
    }

    /// Add a media file from an OS file drop.
    pub fn add_media_from_drop(&mut self, path: PathBuf) {
        self.add_media(path);
    }

    fn add_media(&mut self, path: PathBuf) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Unknown".to_string());

        let kind = match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase()
            .as_str()
        {
            "mp4" | "avi" | "mkv" | "mov" | "wmv" | "webm" => MediaItemKind::Video,
            "mp3" | "wav" | "flac" | "ogg" | "aac" => MediaItemKind::Audio,
            "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "tiff" | "tif" => {
                MediaItemKind::Image
            }
            _ => MediaItemKind::Video,
        };

        // Also add to project media_paths
        {
            let mut st = self.state.write();
            if !st.project.media_paths.contains(&path) {
                st.project.media_paths.push(path.clone());
            }
        }

        self.media_items.push(MediaItem { name, path, kind });
    }

    fn add_item_to_timeline(&mut self, idx: usize) {
        let item = &self.media_items[idx];
        let path_str = item.path.to_string_lossy().into_owned();

        let clip_kind = match item.kind {
            MediaItemKind::Video => ClipKind::Video { path: path_str },
            MediaItemKind::Audio => ClipKind::Audio { path: path_str },
            MediaItemKind::Image => ClipKind::Image { path: path_str },
        };

        // Default duration: images get 150 frames (5 seconds at 30fps), video placeholder 300
        let duration = match item.kind {
            MediaItemKind::Image => 150,
            _ => 300,
        };

        let mut st = self.state.write();
        let clip_id = st.alloc_clip_id();

        // Find the end of track 0 to append
        let append_at = st
            .active_timeline()
            .tracks
            .first()
            .map(|t| {
                t.clips
                    .iter()
                    .map(|c| c.timeline_start + c.duration)
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0);

        let clip = Clip::new(clip_id, item.name.clone(), clip_kind, append_at, duration);

        // Ensure track 0 exists
        let tl = st.active_timeline_mut();
        if tl.tracks.is_empty() {
            tl.add_track("Video 1".to_string());
        }

        tl.add_clip(0, clip);
        st.preview_dirty = true;
    }
}
