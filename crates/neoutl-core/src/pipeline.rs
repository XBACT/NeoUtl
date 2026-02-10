use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use neoutl_media::ImageDecoder;
use neoutl_plugin::{CpuFrame, FrameBuffer, PluginInstance, RenderContext};
use parking_lot::Mutex;
use tracing::{info, warn};

use crate::compositor::{BlendMode, CompositeLayer, Compositor};
use crate::gpu::GpuContext;
use crate::timeline::{Clip, ClipFilter, ClipKind, FilterType, Scene, ShapeType, Timeline};

/// Cached decoded image.
struct CachedImage {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

/// Cache for decoded media sources, keyed by file path.
pub struct MediaCache {
    images: Mutex<HashMap<PathBuf, CachedImage>>,
}

impl MediaCache {
    pub fn new() -> Self {
        Self {
            images: Mutex::new(HashMap::new()),
        }
    }

    /// Get or load an image, returning a reference to the cached RGBA data.
    fn get_or_load_image(&self, path: &Path) -> Result<CpuFrame, Box<dyn std::error::Error>> {
        let mut cache = self.images.lock();
        if let Some(cached) = cache.get(path) {
            let mut frame = CpuFrame::new_rgba8(cached.width, cached.height);
            frame.data.copy_from_slice(&cached.data);
            return Ok(frame);
        }

        let decoded = ImageDecoder::load(path)?;
        cache.insert(
            path.to_owned(),
            CachedImage {
                width: decoded.width,
                height: decoded.height,
                data: decoded.data.clone(),
            },
        );

        let mut frame = CpuFrame::new_rgba8(decoded.width, decoded.height);
        frame.data = decoded.data;
        Ok(frame)
    }
}

impl Default for MediaCache {
    fn default() -> Self {
        Self::new()
    }
}

// ── Helper: render shapes ──────────────────────────────────────────

fn render_shape(shape: ShapeType, color: [f32; 4], size: u32) -> CpuFrame {
    let s = size.max(1);
    let mut frame = CpuFrame::new_rgba8(s, s);
    let pixel = [
        (color[0] * 255.0) as u8,
        (color[1] * 255.0) as u8,
        (color[2] * 255.0) as u8,
        (color[3] * 255.0) as u8,
    ];

    match shape {
        ShapeType::Rectangle => {
            for chunk in frame.data.chunks_exact_mut(4) {
                chunk.copy_from_slice(&pixel);
            }
        }
        ShapeType::Circle => {
            let center = s as f64 / 2.0;
            let radius = center - 0.5;
            for y in 0..s {
                for x in 0..s {
                    let dx = x as f64 - center;
                    let dy = y as f64 - center;
                    if dx * dx + dy * dy <= radius * radius {
                        let i = (y as usize * s as usize + x as usize) * 4;
                        frame.data[i..i + 4].copy_from_slice(&pixel);
                    }
                }
            }
        }
        ShapeType::Triangle => {
            let h = s as f64;
            let half_w = s as f64 / 2.0;
            for y in 0..s {
                let progress = y as f64 / h;
                let row_half = half_w * progress;
                let left = (half_w - row_half).max(0.0) as u32;
                let right = (half_w + row_half).min(s as f64) as u32;
                for x in left..right {
                    let i = (y as usize * s as usize + x as usize) * 4;
                    frame.data[i..i + 4].copy_from_slice(&pixel);
                }
            }
        }
    }
    frame
}

// ── Helper: render text ────────────────────────────────────────────

/// System font paths to try for text rendering.
const FONT_PATHS: &[&str] = &[
    r"C:\Windows\Fonts\meiryo.ttc",
    r"C:\Windows\Fonts\msgothic.ttc",
    r"C:\Windows\Fonts\YuGothM.ttc",
    r"C:\Windows\Fonts\arial.ttf",
];

fn render_text(
    text: &str,
    font_size: f64,
    color: [f32; 4],
    bold: bool,
    _italic: bool,
) -> CpuFrame {
    // Try loading a system font
    let font_data = FONT_PATHS
        .iter()
        .find_map(|p| std::fs::read(p).ok());

    let Some(font_data) = font_data else {
        // Fallback: colored rectangle with estimated size
        let w = (text.len() as f64 * font_size * 0.6).max(16.0) as u32;
        let h = (font_size * 1.4).max(16.0) as u32;
        let mut frame = CpuFrame::new_rgba8(w, h);
        let pixel = [
            (color[0] * 255.0) as u8,
            (color[1] * 255.0) as u8,
            (color[2] * 255.0) as u8,
            (color[3] * 255.0) as u8,
        ];
        for chunk in frame.data.chunks_exact_mut(4) {
            chunk.copy_from_slice(&pixel);
        }
        return frame;
    };

    let font = match FontRef::try_from_slice(&font_data) {
        Ok(f) => f,
        Err(_) => {
            let w = (text.len() as f64 * font_size * 0.6).max(16.0) as u32;
            let h = (font_size * 1.4).max(16.0) as u32;
            return CpuFrame::new_rgba8(w, h);
        }
    };

    let scale = PxScale::from(font_size as f32);
    let scaled_font = font.as_scaled(scale);

    // Measure text
    let mut total_width: f32 = 0.0;
    let mut prev_glyph: Option<ab_glyph::GlyphId> = None;
    let glyphs: Vec<_> = text
        .chars()
        .map(|ch| {
            let glyph_id = scaled_font.glyph_id(ch);
            if let Some(prev) = prev_glyph {
                total_width += scaled_font.kern(prev, glyph_id);
            }
            let x = total_width;
            total_width += scaled_font.h_advance(glyph_id);
            prev_glyph = Some(glyph_id);
            (glyph_id, x)
        })
        .collect();

    let ascent = scaled_font.ascent();
    let descent = scaled_font.descent();
    let line_height = ascent - descent;

    let w = (total_width.ceil() as u32).max(1);
    let h = (line_height.ceil() as u32).max(1);
    let mut frame = CpuFrame::new_rgba8(w, h);

    let pixel_r = (color[0] * 255.0) as u8;
    let pixel_g = (color[1] * 255.0) as u8;
    let pixel_b = (color[2] * 255.0) as u8;
    let pixel_a = color[3];
    let weight = if bold { 1.3_f32 } else { 1.0 };

    for (glyph_id, x_offset) in &glyphs {
        let glyph = ab_glyph::Glyph {
            id: *glyph_id,
            scale,
            position: ab_glyph::point(*x_offset, ascent),
        };

        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds: ab_glyph::Rect = outlined.px_bounds();
            outlined.draw(|gx: u32, gy: u32, coverage: f32| {
                let px = (bounds.min.x as i32 + gx as i32) as usize;
                let py = (bounds.min.y as i32 + gy as i32) as usize;
                if px < w as usize && py < h as usize {
                    let idx = (py * w as usize + px) * 4;
                    let alpha = (coverage * weight).min(1.0) * pixel_a;
                    // Alpha compositing
                    let dst_a = frame.data[idx + 3] as f32 / 255.0;
                    let out_a = alpha + dst_a * (1.0 - alpha);
                    if out_a > 0.0 {
                        for c in 0..3 {
                            let src_c = [pixel_r, pixel_g, pixel_b][c] as f32 / 255.0;
                            let dst_c = frame.data[idx + c] as f32 / 255.0;
                            let blended = (src_c * alpha + dst_c * dst_a * (1.0 - alpha)) / out_a;
                            frame.data[idx + c] = (blended * 255.0).clamp(0.0, 255.0) as u8;
                        }
                    }
                    frame.data[idx + 3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
                }
            });
        }
    }

    frame
}

// ── Helper: render with affine transform ───────────────────────────

/// Render a source image into a project-sized frame using AviUtl-style transform.
/// x, y: offset from canvas center. scale: percent (100 = native). rotation: degrees. opacity: percent.
fn render_with_transform(
    source: &CpuFrame,
    output_w: u32,
    output_h: u32,
    x: f64,
    y: f64,
    scale_pct: f64,
    rotation_deg: f64,
    opacity_pct: f64,
) -> CpuFrame {
    let mut output = CpuFrame::new_rgba8(output_w, output_h);

    let scale_factor = scale_pct / 100.0;
    if scale_factor <= 0.0 {
        return output;
    }

    let angle = rotation_deg.to_radians();
    let cos_a = angle.cos();
    let sin_a = angle.sin();

    let src_cx = source.width as f64 / 2.0;
    let src_cy = source.height as f64 / 2.0;

    // Clip center in output space (AviUtl: 0,0 = canvas center)
    let out_cx = output_w as f64 / 2.0 + x;
    let out_cy = output_h as f64 / 2.0 + y;

    let alpha_mult = (opacity_pct / 100.0).clamp(0.0, 1.0);
    if alpha_mult <= 0.0 {
        return output;
    }

    // Compute bounding box in output space to avoid scanning all pixels
    let half_w = src_cx * scale_factor;
    let half_h = src_cy * scale_factor;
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
    for &(cx, cy) in &corners {
        let rx = cx * cos_a - cy * sin_a + out_cx;
        let ry = cx * sin_a + cy * cos_a + out_cy;
        min_x = min_x.min(rx);
        max_x = max_x.max(rx);
        min_y = min_y.min(ry);
        max_y = max_y.max(ry);
    }
    let start_x = (min_x.floor() as i64).max(0) as u32;
    let end_x = (max_x.ceil() as i64).min(output_w as i64) as u32;
    let start_y = (min_y.floor() as i64).max(0) as u32;
    let end_y = (max_y.ceil() as i64).min(output_h as i64) as u32;

    for dy in start_y..end_y {
        let row = output.row_mut(dy);
        for dx in start_x..end_x {
            let rx = dx as f64 - out_cx;
            let ry = dy as f64 - out_cy;

            // Inverse rotation
            let urx = rx * cos_a + ry * sin_a;
            let ury = -rx * sin_a + ry * cos_a;

            // Inverse scale
            let sx = urx / scale_factor + src_cx;
            let sy = ury / scale_factor + src_cy;

            let sxi = sx.round() as i64;
            let syi = sy.round() as i64;

            if sxi >= 0 && sxi < source.width as i64 && syi >= 0 && syi < source.height as i64 {
                let si = (syi as usize * source.width as usize + sxi as usize) * 4;
                let di = dx as usize * 4;

                let src_alpha = source.data[si + 3] as f64 / 255.0 * alpha_mult;
                if src_alpha > 0.0 {
                    let dst_alpha = row[di + 3] as f64 / 255.0;
                    let out_alpha = src_alpha + dst_alpha * (1.0 - src_alpha);
                    if out_alpha > 0.0 {
                        for c in 0..3 {
                            let s = source.data[si + c] as f64 / 255.0;
                            let d = row[di + c] as f64 / 255.0;
                            let blended = (s * src_alpha + d * dst_alpha * (1.0 - src_alpha)) / out_alpha;
                            row[di + c] = (blended * 255.0).clamp(0.0, 255.0) as u8;
                        }
                    }
                    row[di + 3] = (out_alpha * 255.0).clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    output
}

// ── Filter rendering ───────────────────────────────────────────────

fn apply_filters(source: &CpuFrame, filters: &[ClipFilter]) -> CpuFrame {
    let mut current = source.clone();
    for filter in filters {
        if !filter.enabled {
            continue;
        }
        current = match &filter.filter_type {
            FilterType::Blur { radius } => apply_blur(&current, *radius),
            FilterType::Border { width, color } => apply_border(&current, *width, *color),
            FilterType::Shadow { x, y, opacity, color } => {
                apply_shadow(&current, *x, *y, *opacity, *color)
            }
        };
    }
    current
}

fn apply_blur(src: &CpuFrame, radius: f64) -> CpuFrame {
    let r = radius.round() as i32;
    if r <= 0 {
        return src.clone();
    }
    let w = src.width as i32;
    let h = src.height as i32;
    let mut temp = src.clone();
    let mut output = src.clone();

    // Horizontal pass
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for dx in -r..=r {
                let sx = (x + dx).clamp(0, w - 1) as usize;
                let si = (y as usize * w as usize + sx) * 4;
                for c in 0..4 {
                    sum[c] += src.data[si + c] as u32;
                }
                count += 1;
            }
            let di = (y as usize * w as usize + x as usize) * 4;
            for c in 0..4 {
                temp.data[di + c] = (sum[c] / count) as u8;
            }
        }
    }
    // Vertical pass
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for dy in -r..=r {
                let sy = (y + dy).clamp(0, h - 1) as usize;
                let si = (sy * w as usize + x as usize) * 4;
                for c in 0..4 {
                    sum[c] += temp.data[si + c] as u32;
                }
                count += 1;
            }
            let di = (y as usize * w as usize + x as usize) * 4;
            for c in 0..4 {
                output.data[di + c] = (sum[c] / count) as u8;
            }
        }
    }
    output
}

fn apply_border(src: &CpuFrame, width: f64, color: [f32; 3]) -> CpuFrame {
    let bw = width.round() as i32;
    if bw <= 0 {
        return src.clone();
    }
    let ow = src.width as i32;
    let oh = src.height as i32;
    let nw = (ow + 2 * bw) as u32;
    let nh = (oh + 2 * bw) as u32;
    let mut output = CpuFrame::new_rgba8(nw, nh);
    let border_pixel = [
        (color[0] * 255.0) as u8,
        (color[1] * 255.0) as u8,
        (color[2] * 255.0) as u8,
        255u8,
    ];
    let bw2 = bw * bw;

    for dy in 0..nh as i32 {
        for dx in 0..nw as i32 {
            let sx = dx - bw;
            let sy = dy - bw;
            let di = (dy as usize * nw as usize + dx as usize) * 4;

            // Check if any source pixel within border distance has alpha > 0
            let mut has_opaque = false;
            let check_r = bw.min(8); // limit for performance
            'search: for ky in -check_r..=check_r {
                for kx in -check_r..=check_r {
                    if kx * kx + ky * ky > bw2 {
                        continue;
                    }
                    let cx = sx + kx;
                    let cy = sy + ky;
                    if cx >= 0 && cx < ow && cy >= 0 && cy < oh {
                        let si = (cy as usize * ow as usize + cx as usize) * 4;
                        if src.data[si + 3] > 0 {
                            has_opaque = true;
                            break 'search;
                        }
                    }
                }
            }

            if has_opaque {
                output.data[di..di + 4].copy_from_slice(&border_pixel);
            }

            // Draw source on top
            if sx >= 0 && sx < ow && sy >= 0 && sy < oh {
                let si = (sy as usize * ow as usize + sx as usize) * 4;
                let alpha = src.data[si + 3];
                if alpha > 0 {
                    let sa = alpha as f32 / 255.0;
                    for c in 0..3 {
                        output.data[di + c] = (src.data[si + c] as f32 * sa
                            + output.data[di + c] as f32 * (1.0 - sa))
                            as u8;
                    }
                    output.data[di + 3] =
                        (alpha as f32 + output.data[di + 3] as f32 * (1.0 - sa)).min(255.0) as u8;
                }
            }
        }
    }
    output
}

fn apply_shadow(src: &CpuFrame, offset_x: f64, offset_y: f64, opacity: f64, color: [f32; 3]) -> CpuFrame {
    let ox = offset_x.round() as i32;
    let oy = offset_y.round() as i32;
    let expand_left = (-ox).max(0) as u32;
    let expand_right = ox.max(0) as u32;
    let expand_top = (-oy).max(0) as u32;
    let expand_bottom = oy.max(0) as u32;

    let nw = src.width + expand_left + expand_right;
    let nh = src.height + expand_top + expand_bottom;
    let mut output = CpuFrame::new_rgba8(nw, nh);
    let shadow_pixel = [
        (color[0] * 255.0) as u8,
        (color[1] * 255.0) as u8,
        (color[2] * 255.0) as u8,
    ];
    let opacity_f = (opacity / 100.0).clamp(0.0, 1.0);

    // Draw shadow
    for sy in 0..src.height {
        for sx in 0..src.width {
            let si = (sy as usize * src.width as usize + sx as usize) * 4;
            let alpha = src.data[si + 3];
            if alpha > 0 {
                let dx = (sx as i32 + ox + expand_left as i32) as usize;
                let dy = (sy as i32 + oy + expand_top as i32) as usize;
                if dx < nw as usize && dy < nh as usize {
                    let di = (dy * nw as usize + dx) * 4;
                    output.data[di] = shadow_pixel[0];
                    output.data[di + 1] = shadow_pixel[1];
                    output.data[di + 2] = shadow_pixel[2];
                    output.data[di + 3] = (alpha as f64 * opacity_f) as u8;
                }
            }
        }
    }

    // Draw original on top
    for sy in 0..src.height {
        for sx in 0..src.width {
            let si = (sy as usize * src.width as usize + sx as usize) * 4;
            let sa = src.data[si + 3] as f32 / 255.0;
            if sa <= 0.0 {
                continue;
            }
            let dx = (sx as i32 + expand_left as i32) as usize;
            let dy = (sy as i32 + expand_top as i32) as usize;
            let di = (dy * nw as usize + dx) * 4;
            let da = output.data[di + 3] as f32 / 255.0;
            let out_a = sa + da * (1.0 - sa);
            if out_a > 0.0 {
                for c in 0..3 {
                    output.data[di + c] = ((src.data[si + c] as f32 * sa
                        + output.data[di + c] as f32 * da * (1.0 - sa))
                        / out_a) as u8;
                }
            }
            output.data[di + 3] = (out_a * 255.0).min(255.0) as u8;
        }
    }
    output
}

// ── Render Pipeline ────────────────────────────────────────────────

/// The main render pipeline that processes timeline frames.
pub struct RenderPipeline {
    gpu: Arc<GpuContext>,
    compositor: Compositor,
    effects: Vec<ActiveEffect>,
}

struct ActiveEffect {
    clip_id: u64,
    effect_index: usize,
    instance: Mutex<Box<dyn PluginInstance>>,
}

impl RenderPipeline {
    pub fn new(gpu: Arc<GpuContext>, width: u32, height: u32) -> Self {
        Self {
            gpu,
            compositor: Compositor::new(width, height),
            effects: Vec::new(),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.compositor = Compositor::new(width, height);
    }

    pub fn add_effect(
        &mut self,
        clip_id: u64,
        effect_index: usize,
        instance: Box<dyn PluginInstance>,
    ) {
        info!(
            clip_id,
            effect_index,
            plugin = %instance.plugin_info().name,
            "Added effect to render pipeline"
        );
        self.effects.push(ActiveEffect {
            clip_id,
            effect_index,
            instance: Mutex::new(instance),
        });
    }

    pub fn has_effect(&self, clip_id: u64, effect_index: usize) -> bool {
        self.effects
            .iter()
            .any(|e| e.clip_id == clip_id && e.effect_index == effect_index)
    }

    /// Render a single frame from the given scene, with recursive scene support.
    pub fn render_frame(
        &self,
        scenes: &[Scene],
        scene_idx: usize,
        frame: i64,
        media_cache: &MediaCache,
    ) -> CpuFrame {
        let mut visited = vec![scene_idx];
        self.render_scene(scenes, scene_idx, frame, media_cache, &mut visited)
    }

    /// Internal recursive scene renderer with cycle detection.
    fn render_scene(
        &self,
        scenes: &[Scene],
        scene_idx: usize,
        frame: i64,
        media_cache: &MediaCache,
        visited: &mut Vec<usize>,
    ) -> CpuFrame {
        let Some(scene) = scenes.get(scene_idx) else {
            return CpuFrame::new_rgba8(1, 1);
        };
        let timeline = &scene.timeline;
        let clips = timeline.clips_at_frame(frame);
        let mut layers = Vec::new();

        for (_track_idx, clip) in clips {
            match self.render_clip_transformed(scenes, timeline, clip, frame, media_cache, visited)
            {
                Ok(frame_data) => {
                    layers.push(CompositeLayer {
                        frame: frame_data,
                        opacity: 1.0, // opacity already baked into transform
                        blend_mode: BlendMode::Normal,
                        visible: true,
                    });
                }
                Err(e) => {
                    warn!(clip = %clip.name, error = %e, "Failed to render clip");
                }
            }
        }

        if layers.is_empty() {
            let mut bg = CpuFrame::new_rgba8(timeline.width, timeline.height);
            let pixel = [
                (timeline.bg_color[0] * 255.0) as u8,
                (timeline.bg_color[1] * 255.0) as u8,
                (timeline.bg_color[2] * 255.0) as u8,
                (timeline.bg_color[3] * 255.0) as u8,
            ];
            for chunk in bg.data.chunks_exact_mut(4) {
                chunk.copy_from_slice(&pixel);
            }
            bg
        } else {
            self.compositor.composite_with_bg(&layers, timeline.bg_color)
        }
    }

    /// Render a clip with animated properties, filters, and transform.
    fn render_clip_transformed(
        &self,
        scenes: &[Scene],
        timeline: &Timeline,
        clip: &Clip,
        frame: i64,
        media_cache: &MediaCache,
        visited: &mut Vec<usize>,
    ) -> Result<CpuFrame, Box<dyn std::error::Error>> {
        let local_frame = frame - clip.timeline_start;
        let local_time = local_frame as f64 / timeline.fps;

        // Evaluate animated properties
        let props = &clip.properties;
        let mp = &props.midpoints;
        let dur = clip.duration;
        let x = props.x.evaluate(local_frame, dur, mp);
        let y = props.y.evaluate(local_frame, dur, mp);
        let _z = props.z.evaluate(local_frame, dur, mp);
        let scale = props.scale.evaluate(local_frame, dur, mp);
        let opacity = props.opacity.evaluate(local_frame, dur, mp);
        let rotation = props.rotation.evaluate(local_frame, dur, mp);

        // Step 1: Decode source at native resolution
        let mut source = self.decode_source_native(
            clip, scenes, timeline, frame, media_cache, visited,
        )?;

        // Step 2: Apply built-in filters (before transform)
        if !clip.filters.is_empty() {
            source = apply_filters(&source, &clip.filters);
        }

        // Step 3: Apply external plugin effects
        for (effect_idx, _effect) in clip.effects.iter().enumerate() {
            if let Some(active) = self.find_effect(clip.id, effect_idx) {
                let mut ctx = RenderContext {
                    fps: timeline.fps,
                    project_width: timeline.width,
                    project_height: timeline.height,
                    device: &self.gpu.device,
                    queue: &self.gpu.queue,
                };
                let input = FrameBuffer::Cpu(source);
                let mut instance = active.instance.lock();
                match instance.render(&mut ctx, local_time, input) {
                    Ok(output) => {
                        source = output.into_cpu_frame()?;
                    }
                    Err(e) => {
                        warn!(
                            plugin = %instance.plugin_info().name,
                            error = %e,
                            "Effect render failed, passing through"
                        );
                        source = CpuFrame::new_rgba8(timeline.width, timeline.height);
                    }
                }
            }
        }

        // Step 4: Apply transform (scale, rotation, position, opacity)
        let output = render_with_transform(
            &source,
            timeline.width,
            timeline.height,
            x,
            y,
            scale,
            rotation,
            opacity,
        );

        Ok(output)
    }

    /// Decode clip source at native resolution (not scaled to project size).
    fn decode_source_native(
        &self,
        clip: &Clip,
        scenes: &[Scene],
        timeline: &Timeline,
        frame: i64,
        media_cache: &MediaCache,
        visited: &mut Vec<usize>,
    ) -> Result<CpuFrame, Box<dyn std::error::Error>> {
        match &clip.kind {
            ClipKind::Color { r, g, b, a } => {
                // Color fills the entire canvas at scale 100%
                let mut frame = CpuFrame::new_rgba8(timeline.width, timeline.height);
                let pixel = [
                    (r * 255.0) as u8,
                    (g * 255.0) as u8,
                    (b * 255.0) as u8,
                    (a * 255.0) as u8,
                ];
                for chunk in frame.data.chunks_exact_mut(4) {
                    chunk.copy_from_slice(&pixel);
                }
                Ok(frame)
            }
            ClipKind::Image { path } => {
                let img_path = PathBuf::from(path);
                media_cache.get_or_load_image(&img_path)
            }
            ClipKind::Shape { shape, color, size } => {
                Ok(render_shape(*shape, *color, *size))
            }
            ClipKind::Text {
                text,
                font_size,
                bold,
                italic,
                color,
                ..
            } => {
                Ok(render_text(text, *font_size, *color, *bold, *italic))
            }
            ClipKind::SceneClip { scene_id } => {
                // Recursive scene rendering with cycle detection
                if visited.contains(scene_id) {
                    warn!(scene_id, "Scene cycle detected, skipping");
                    return Ok(CpuFrame::new_rgba8(timeline.width, timeline.height));
                }
                visited.push(*scene_id);
                let result = self.render_scene(scenes, *scene_id, frame, media_cache, visited);
                visited.pop();
                Ok(result)
            }
            ClipKind::Video { .. } | ClipKind::Audio { .. } | ClipKind::Title { .. } => {
                Ok(CpuFrame::new_rgba8(timeline.width, timeline.height))
            }
        }
    }

    fn find_effect(&self, clip_id: u64, effect_index: usize) -> Option<&ActiveEffect> {
        self.effects
            .iter()
            .find(|e| e.clip_id == clip_id && e.effect_index == effect_index)
    }
}
