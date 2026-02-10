use neoutl_core::{Project, Timeline};
use neoutl_plugin::CpuFrame;

/// Editable project settings for the settings dialog.
pub struct ProjectSettingsEdit {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub bg_color: [f32; 4],
}

/// Shared application state accessed by all panels.
pub struct AppState {
    pub project: Project,
    pub current_frame: i64,
    pub playing: bool,
    pub selected_clip_id: Option<u64>,
    pub next_clip_id: u64,
    pub preview_dirty: bool,
    /// The last rendered frame, ready for display.
    pub preview_frame: Option<CpuFrame>,
    /// True while OS files are hovering over the window.
    pub drop_hover: bool,
    /// Index of media item being dragged from the media browser.
    pub drag_media_idx: Option<usize>,
    /// Whether the project settings dialog is visible.
    pub show_project_settings: bool,
    /// Editable copy of project settings for the dialog.
    pub settings_edit: Option<ProjectSettingsEdit>,
    /// Currently active scene index (0 = Root).
    pub active_scene: usize,
    /// Show XY guide grid on preview canvas.
    pub show_preview_grid: bool,
    /// Show BPM grid lines on timeline.
    pub show_bpm_grid: bool,
    /// BPM value for timeline grid.
    pub bpm: f64,
}

impl AppState {
    pub fn new(project: Project) -> Self {
        // Compute the next clip id from existing clips across all scenes
        let max_id = project
            .scenes
            .iter()
            .flat_map(|s| &s.timeline.tracks)
            .flat_map(|t| &t.clips)
            .map(|c| c.id)
            .max()
            .unwrap_or(0);

        Self {
            project,
            current_frame: 0,
            playing: false,
            selected_clip_id: None,
            next_clip_id: max_id + 1,
            preview_dirty: true,
            preview_frame: None,
            drop_hover: false,
            drag_media_idx: None,
            show_project_settings: false,
            settings_edit: None,
            active_scene: 0,
            show_preview_grid: false,
            show_bpm_grid: false,
            bpm: 120.0,
        }
    }

    pub fn set_frame(&mut self, frame: i64) {
        self.current_frame = frame.max(0);
        self.preview_dirty = true;
    }

    pub fn alloc_clip_id(&mut self) -> u64 {
        let id = self.next_clip_id;
        self.next_clip_id += 1;
        id
    }

    /// Get the timeline of the currently active scene.
    pub fn active_timeline(&self) -> &Timeline {
        &self.project.scenes[self.active_scene].timeline
    }

    /// Get mutable access to the timeline of the currently active scene.
    pub fn active_timeline_mut(&mut self) -> &mut Timeline {
        &mut self.project.scenes[self.active_scene].timeline
    }
}
