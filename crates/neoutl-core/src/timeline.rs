use serde::{Deserialize, Serialize};

// ── Interpolation & Animation ──────────────────────────────────────

/// AviUtl-style interpolation modes for property animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InterpolationType {
    /// 移動なし — constant value (uses start_value only).
    None,
    /// 直線移動 — linear interpolation.
    Linear,
    /// 曲線移動 — smooth (cubic hermite) interpolation.
    Curve,
    /// 加減速移動 — sine ease-in-out.
    EaseInOut,
}

impl InterpolationType {
    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "移動なし",
            Self::Linear => "直線移動",
            Self::Curve => "曲線移動",
            Self::EaseInOut => "加減速移動",
        }
    }

    pub const ALL: [InterpolationType; 4] = [
        InterpolationType::None,
        InterpolationType::Linear,
        InterpolationType::Curve,
        InterpolationType::EaseInOut,
    ];
}

/// A single segment of an animated property (between two midpoints).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PropertySegment {
    pub start_value: f64,
    pub end_value: f64,
    pub interpolation: InterpolationType,
}

impl PropertySegment {
    pub fn constant(value: f64) -> Self {
        Self {
            start_value: value,
            end_value: value,
            interpolation: InterpolationType::None,
        }
    }

    /// Interpolate at normalized time t ∈ [0, 1] within this segment.
    pub fn interpolate(&self, t: f64) -> f64 {
        match self.interpolation {
            InterpolationType::None => self.start_value,
            InterpolationType::Linear => {
                self.start_value + (self.end_value - self.start_value) * t
            }
            InterpolationType::Curve => {
                // Cubic Hermite (smoothstep)
                let t2 = t * t;
                let t3 = t2 * t;
                let s = 3.0 * t2 - 2.0 * t3;
                self.start_value + (self.end_value - self.start_value) * s
            }
            InterpolationType::EaseInOut => {
                let s = 0.5 * (1.0 - (std::f64::consts::PI * t).cos());
                self.start_value + (self.end_value - self.start_value) * s
            }
        }
    }
}

/// An animated property with one or more segments separated by midpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatedProperty {
    pub segments: Vec<PropertySegment>,
}

impl AnimatedProperty {
    /// Create a constant (non-animated) property.
    pub fn constant(value: f64) -> Self {
        Self {
            segments: vec![PropertySegment::constant(value)],
        }
    }

    /// Evaluate the property at `local_frame` within a clip of `clip_duration` frames.
    /// `midpoints` are frame offsets from the clip start.
    pub fn evaluate(&self, local_frame: i64, clip_duration: i64, midpoints: &[i64]) -> f64 {
        if self.segments.is_empty() {
            return 0.0;
        }

        // Build boundaries: [0, mp1, mp2, ..., clip_duration]
        let mut boundaries: Vec<i64> = Vec::with_capacity(midpoints.len() + 2);
        boundaries.push(0);
        boundaries.extend_from_slice(midpoints);
        boundaries.push(clip_duration);

        let n = self.segments.len().min(boundaries.len() - 1);
        for i in 0..n {
            let seg_start = boundaries[i];
            let seg_end = boundaries[i + 1];
            if local_frame >= seg_start && (local_frame < seg_end || i == n - 1) {
                let seg_len = seg_end - seg_start;
                let t = if seg_len > 0 {
                    (local_frame - seg_start) as f64 / seg_len as f64
                } else {
                    0.0
                };
                return self.segments[i].interpolate(t.clamp(0.0, 1.0));
            }
        }

        // Fallback
        self.segments.last().unwrap().end_value
    }

    /// Add a segment when a midpoint is inserted.
    /// Splits the segment at `seg_idx` at position `t` ∈ (0,1).
    pub fn split_segment(&mut self, seg_idx: usize, t: f64) {
        if seg_idx >= self.segments.len() {
            return;
        }
        let seg = &self.segments[seg_idx];
        let mid_val = seg.interpolate(t);
        let new_seg = PropertySegment {
            start_value: mid_val,
            end_value: seg.end_value,
            interpolation: seg.interpolation,
        };
        self.segments[seg_idx].end_value = mid_val;
        self.segments.insert(seg_idx + 1, new_seg);
    }

    /// Remove a segment when a midpoint is deleted.
    /// Merges segment at `seg_idx` with the next.
    pub fn merge_segment(&mut self, seg_idx: usize) {
        if seg_idx + 1 >= self.segments.len() {
            return;
        }
        let end_val = self.segments[seg_idx + 1].end_value;
        self.segments[seg_idx].end_value = end_val;
        self.segments.remove(seg_idx + 1);
    }
}

/// Determine which segment index `local_frame` falls into.
pub fn current_segment_index(local_frame: i64, clip_duration: i64, midpoints: &[i64]) -> usize {
    let mut boundaries: Vec<i64> = Vec::with_capacity(midpoints.len() + 2);
    boundaries.push(0);
    boundaries.extend_from_slice(midpoints);
    boundaries.push(clip_duration);

    for i in 0..boundaries.len() - 1 {
        let seg_end = boundaries[i + 1];
        if local_frame < seg_end || i == boundaries.len() - 2 {
            return i;
        }
    }
    0
}

// ── Clip Properties ────────────────────────────────────────────────

/// AviUtl-style base transform properties for a clip.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipProperties {
    /// X position (0 = canvas center, AviUtl convention).
    pub x: AnimatedProperty,
    /// Y position (0 = canvas center).
    pub y: AnimatedProperty,
    /// Z depth (for future 3D compositing; 0 = default plane).
    pub z: AnimatedProperty,
    /// Scale in percent (100.0 = native size).
    pub scale: AnimatedProperty,
    /// Opacity in percent (100.0 = fully opaque).
    pub opacity: AnimatedProperty,
    /// Rotation in degrees.
    pub rotation: AnimatedProperty,
    /// Midpoint frame offsets from clip start. Shared by all properties.
    pub midpoints: Vec<i64>,
}

impl Default for ClipProperties {
    fn default() -> Self {
        Self {
            x: AnimatedProperty::constant(0.0),
            y: AnimatedProperty::constant(0.0),
            z: AnimatedProperty::constant(0.0),
            scale: AnimatedProperty::constant(100.0),
            opacity: AnimatedProperty::constant(100.0),
            rotation: AnimatedProperty::constant(0.0),
            midpoints: Vec::new(),
        }
    }
}

impl ClipProperties {
    /// Add a midpoint at `frame_offset` from clip start.
    /// Splits all property segments accordingly.
    pub fn add_midpoint(&mut self, frame_offset: i64, clip_duration: i64) {
        // Don't allow duplicate or out-of-range midpoints
        if frame_offset <= 0 || frame_offset >= clip_duration || self.midpoints.contains(&frame_offset) {
            return;
        }

        // Find insertion index and the segment index being split
        let seg_idx = current_segment_index(frame_offset, clip_duration, &self.midpoints);

        // Calculate normalized position within the segment
        let mut boundaries: Vec<i64> = Vec::with_capacity(self.midpoints.len() + 2);
        boundaries.push(0);
        boundaries.extend_from_slice(&self.midpoints);
        boundaries.push(clip_duration);
        let seg_start = boundaries[seg_idx];
        let seg_end = boundaries[seg_idx + 1];
        let t = if seg_end > seg_start {
            (frame_offset - seg_start) as f64 / (seg_end - seg_start) as f64
        } else {
            0.5
        };

        // Split all properties
        self.x.split_segment(seg_idx, t);
        self.y.split_segment(seg_idx, t);
        self.z.split_segment(seg_idx, t);
        self.scale.split_segment(seg_idx, t);
        self.opacity.split_segment(seg_idx, t);
        self.rotation.split_segment(seg_idx, t);

        // Insert the midpoint in sorted order
        let insert_pos = self.midpoints.iter().position(|&mp| mp > frame_offset).unwrap_or(self.midpoints.len());
        self.midpoints.insert(insert_pos, frame_offset);
    }

    /// Remove the midpoint at index `mp_idx`.
    pub fn remove_midpoint(&mut self, mp_idx: usize) {
        if mp_idx >= self.midpoints.len() {
            return;
        }
        // The midpoint at mp_idx separates segments mp_idx and mp_idx+1.
        // Merge them: keep segment mp_idx, remove mp_idx+1.
        self.x.merge_segment(mp_idx);
        self.y.merge_segment(mp_idx);
        self.z.merge_segment(mp_idx);
        self.scale.merge_segment(mp_idx);
        self.opacity.merge_segment(mp_idx);
        self.rotation.merge_segment(mp_idx);

        self.midpoints.remove(mp_idx);
    }
}

// ── Filters ────────────────────────────────────────────────────────

/// Built-in AviUtl-style filters that can be stacked on a clip.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipFilter {
    pub filter_type: FilterType,
    pub enabled: bool,
}

/// Filter types with their parameters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FilterType {
    /// ぼかし
    Blur { radius: f64 },
    /// 縁取り
    Border { width: f64, color: [f32; 3] },
    /// シャドー
    Shadow {
        x: f64,
        y: f64,
        opacity: f64,
        color: [f32; 3],
    },
}

impl FilterType {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Blur { .. } => "ぼかし",
            Self::Border { .. } => "縁取り",
            Self::Shadow { .. } => "シャドー",
        }
    }
}

// ── Shapes ─────────────────────────────────────────────────────────

/// Shape types for the 図形 media object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeType {
    /// 四角形
    Rectangle,
    /// 円
    Circle,
    /// 三角形
    Triangle,
}

impl ShapeType {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Rectangle => "四角形",
            Self::Circle => "円",
            Self::Triangle => "三角形",
        }
    }
}

// ── Scene ──────────────────────────────────────────────────────────

/// A scene — AviUtl's シーン.
/// Contains its own timeline. Scenes can be embedded in other scenes
/// via `ClipKind::SceneClip`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub timeline: Timeline,
}

impl Scene {
    pub fn new(name: String, width: u32, height: u32, fps: f64) -> Self {
        Self {
            name,
            timeline: Timeline::new(width, height, fps),
        }
    }
}

// ── Timeline / Track / Clip ────────────────────────────────────────

fn default_bg_color() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

/// Represents the entire timeline with multiple layers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Timeline {
    pub tracks: Vec<Track>,
    pub fps: f64,
    pub duration_frames: i64,
    pub width: u32,
    pub height: u32,
    #[serde(default = "default_bg_color")]
    pub bg_color: [f32; 4],
}

impl Timeline {
    pub fn new(width: u32, height: u32, fps: f64) -> Self {
        Self {
            tracks: vec![Track::new("Layer 1".to_string())],
            fps,
            duration_frames: 0,
            width,
            height,
            bg_color: default_bg_color(),
        }
    }

    pub fn duration_seconds(&self) -> f64 {
        self.duration_frames as f64 / self.fps
    }

    /// Add a new layer and return its index.
    pub fn add_track(&mut self, name: String) -> usize {
        self.tracks.push(Track::new(name));
        self.tracks.len() - 1
    }

    /// Add a clip to a specific layer.
    pub fn add_clip(&mut self, track_index: usize, clip: Clip) {
        if let Some(track) = self.tracks.get_mut(track_index) {
            let end = clip.timeline_start + clip.duration;
            if end > self.duration_frames {
                self.duration_frames = end;
            }
            track.clips.push(clip);
            track.clips.sort_by_key(|c| c.timeline_start);
        }
    }

    /// Get all clips that overlap a specific frame.
    /// Layer 0 = background (drawn first), higher layers drawn on top.
    pub fn clips_at_frame(&self, frame: i64) -> Vec<(usize, &Clip)> {
        let mut result = Vec::new();
        for (track_idx, track) in self.tracks.iter().enumerate() {
            if track.muted {
                continue;
            }
            for clip in &track.clips {
                if frame >= clip.timeline_start
                    && frame < clip.timeline_start + clip.duration
                {
                    result.push((track_idx, clip));
                }
            }
        }
        result
    }
}

/// A single layer (track) in the timeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub name: String,
    pub clips: Vec<Clip>,
    pub visible: bool,
    pub locked: bool,
    pub volume: f32,
    #[serde(default)]
    pub muted: bool,
}

impl Track {
    pub fn new(name: String) -> Self {
        Self {
            name,
            clips: Vec::new(),
            visible: true,
            locked: false,
            volume: 1.0,
            muted: false,
        }
    }
}

fn default_properties() -> ClipProperties {
    ClipProperties::default()
}

/// A clip (media object) placed on the timeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub name: String,
    pub kind: ClipKind,
    /// Frame number where this clip starts on the timeline.
    pub timeline_start: i64,
    /// Duration in frames.
    pub duration: i64,
    /// Offset into the source media (in frames).
    pub source_offset: i64,
    /// Speed multiplier (1.0 = normal).
    pub speed: f64,
    /// Applied effects (external plugin instances).
    pub effects: Vec<ClipEffect>,
    /// AviUtl-style animated transform properties.
    #[serde(default = "default_properties")]
    pub properties: ClipProperties,
    /// Built-in filter stack.
    #[serde(default)]
    pub filters: Vec<ClipFilter>,
}

impl Clip {
    pub fn new(id: u64, name: String, kind: ClipKind, start: i64, duration: i64) -> Self {
        Self {
            id,
            name,
            kind,
            timeline_start: start,
            duration,
            source_offset: 0,
            speed: 1.0,
            effects: Vec::new(),
            properties: ClipProperties::default(),
            filters: Vec::new(),
        }
    }
}

/// The type of source for a clip.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ClipKind {
    Video { path: String },
    Audio { path: String },
    Image { path: String },
    Color { r: f32, g: f32, b: f32, a: f32 },
    Title { text: String },
    /// 図形 — a procedural shape.
    Shape { shape: ShapeType, color: [f32; 4], size: u32 },
    /// テキスト — text object with font and style options.
    Text {
        text: String,
        font_family: String,
        font_size: f64,
        #[serde(default)]
        bold: bool,
        #[serde(default)]
        italic: bool,
        #[serde(default = "default_text_color")]
        color: [f32; 4],
    },
    /// シーン — embeds another scene as a clip.
    SceneClip { scene_id: usize },
}

fn default_text_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

/// An effect instance applied to a clip (external plugin).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipEffect {
    pub plugin_id: String,
    pub enabled: bool,
    pub params: Vec<neoutl_plugin::ParamValue>,
}
