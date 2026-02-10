use neoutl_plugin::{CpuFrame, PixelFormat};

/// Blend mode for compositing layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    Normal,
    Add,
    Multiply,
    Screen,
    Overlay,
}

/// Composites multiple layers into a single output frame.
pub struct Compositor {
    width: u32,
    height: u32,
}

impl Compositor {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Composite a stack of layers (bottom to top) into a single frame.
    pub fn composite(&self, layers: &[CompositeLayer]) -> CpuFrame {
        let mut output = CpuFrame::new_rgba8(self.width, self.height);

        for layer in layers {
            if !layer.visible || layer.opacity <= 0.0 {
                continue;
            }
            self.blend_layer(&mut output, layer);
        }

        output
    }

    /// Composite layers onto a background color.
    pub fn composite_with_bg(&self, layers: &[CompositeLayer], bg_color: [f32; 4]) -> CpuFrame {
        let mut output = CpuFrame::new_rgba8(self.width, self.height);
        let pixel = [
            (bg_color[0] * 255.0) as u8,
            (bg_color[1] * 255.0) as u8,
            (bg_color[2] * 255.0) as u8,
            (bg_color[3] * 255.0) as u8,
        ];
        for chunk in output.data.chunks_exact_mut(4) {
            chunk.copy_from_slice(&pixel);
        }

        for layer in layers {
            if !layer.visible || layer.opacity <= 0.0 {
                continue;
            }
            self.blend_layer(&mut output, layer);
        }

        output
    }

    fn blend_layer(&self, output: &mut CpuFrame, layer: &CompositeLayer) {
        let src = &layer.frame;
        if src.format != PixelFormat::Rgba8 || output.format != PixelFormat::Rgba8 {
            return; // Only RGBA8 compositing for now
        }

        let opacity = layer.opacity.clamp(0.0, 1.0);
        let min_w = self.width.min(src.width) as usize;
        let min_h = self.height.min(src.height) as usize;

        for y in 0..min_h {
            let src_row = src.row(y as u32);
            let dst_row = output.row_mut(y as u32);
            for x in 0..min_w {
                let si = x * 4;
                let di = x * 4;

                let sa = src_row[si + 3] as f32 / 255.0 * opacity;
                let da = dst_row[di + 3] as f32 / 255.0;

                match layer.blend_mode {
                    BlendMode::Normal => {
                        let out_a = sa + da * (1.0 - sa);
                        if out_a > 0.0 {
                            for c in 0..3 {
                                let s = src_row[si + c] as f32 / 255.0;
                                let d = dst_row[di + c] as f32 / 255.0;
                                let blended = (s * sa + d * da * (1.0 - sa)) / out_a;
                                dst_row[di + c] = (blended * 255.0).clamp(0.0, 255.0) as u8;
                            }
                        }
                        dst_row[di + 3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
                    }
                    BlendMode::Add => {
                        for c in 0..3 {
                            let s = src_row[si + c] as f32 * opacity;
                            let d = dst_row[di + c] as f32;
                            dst_row[di + c] = (s + d).clamp(0.0, 255.0) as u8;
                        }
                        dst_row[di + 3] = ((sa + da).min(1.0) * 255.0) as u8;
                    }
                    BlendMode::Multiply => {
                        for c in 0..3 {
                            let s = src_row[si + c] as f32 / 255.0;
                            let d = dst_row[di + c] as f32 / 255.0;
                            let m = s * d;
                            let blended = m * sa + d * (1.0 - sa);
                            dst_row[di + c] = (blended * 255.0).clamp(0.0, 255.0) as u8;
                        }
                    }
                    BlendMode::Screen => {
                        for c in 0..3 {
                            let s = src_row[si + c] as f32 / 255.0;
                            let d = dst_row[di + c] as f32 / 255.0;
                            let m = 1.0 - (1.0 - s) * (1.0 - d);
                            let blended = m * sa + d * (1.0 - sa);
                            dst_row[di + c] = (blended * 255.0).clamp(0.0, 255.0) as u8;
                        }
                    }
                    BlendMode::Overlay => {
                        for c in 0..3 {
                            let s = src_row[si + c] as f32 / 255.0;
                            let d = dst_row[di + c] as f32 / 255.0;
                            let m = if d < 0.5 {
                                2.0 * s * d
                            } else {
                                1.0 - 2.0 * (1.0 - s) * (1.0 - d)
                            };
                            let blended = m * sa + d * (1.0 - sa);
                            dst_row[di + c] = (blended * 255.0).clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
        }
    }
}

/// A single layer to be composited.
pub struct CompositeLayer {
    pub frame: CpuFrame,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub visible: bool,
}
