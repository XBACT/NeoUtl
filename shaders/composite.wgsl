// Alpha compositing compute shader
// Composites a source layer onto a destination using various blend modes

struct Params {
    width: u32,
    height: u32,
    opacity: f32,
    // 0=Normal, 1=Add, 2=Multiply, 3=Screen, 4=Overlay
    blend_mode: u32,
    // Source offset (for positioned layers)
    src_offset_x: i32,
    src_offset_y: i32,
    src_width: u32,
    src_height: u32,
}

@group(0) @binding(0) var src_texture: texture_2d<f32>;
@group(0) @binding(1) var dst_texture: texture_2d<f32>;
@group(0) @binding(2) var output_texture: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: Params;

fn blend_normal(src: vec3f, dst: vec3f) -> vec3f {
    return src;
}

fn blend_add(src: vec3f, dst: vec3f) -> vec3f {
    return clamp(src + dst, vec3f(0.0), vec3f(1.0));
}

fn blend_multiply(src: vec3f, dst: vec3f) -> vec3f {
    return src * dst;
}

fn blend_screen(src: vec3f, dst: vec3f) -> vec3f {
    return vec3f(1.0) - (vec3f(1.0) - src) * (vec3f(1.0) - dst);
}

fn overlay_channel(s: f32, d: f32) -> f32 {
    if d < 0.5 {
        return 2.0 * s * d;
    } else {
        return 1.0 - 2.0 * (1.0 - s) * (1.0 - d);
    }
}

fn blend_overlay(src: vec3f, dst: vec3f) -> vec3f {
    return vec3f(
        overlay_channel(src.r, dst.r),
        overlay_channel(src.g, dst.g),
        overlay_channel(src.b, dst.b),
    );
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) gid: vec3u) {
    let x = gid.x;
    let y = gid.y;

    if x >= params.width || y >= params.height {
        return;
    }

    let dst_coord = vec2i(i32(x), i32(y));
    let dst_pixel = textureLoad(dst_texture, dst_coord, 0);

    // Calculate source coordinate with offset
    let src_x = i32(x) - params.src_offset_x;
    let src_y = i32(y) - params.src_offset_y;

    // Check if source pixel is within bounds
    if src_x < 0 || src_y < 0 || u32(src_x) >= params.src_width || u32(src_y) >= params.src_height {
        // Outside source bounds — keep destination as-is
        textureStore(output_texture, dst_coord, dst_pixel);
        return;
    }

    let src_coord = vec2i(src_x, src_y);
    let src_pixel = textureLoad(src_texture, src_coord, 0);

    let src_alpha = src_pixel.a * params.opacity;
    let dst_alpha = dst_pixel.a;

    // Apply blend mode
    var blended: vec3f;
    switch params.blend_mode {
        case 0u: { blended = blend_normal(src_pixel.rgb, dst_pixel.rgb); }
        case 1u: { blended = blend_add(src_pixel.rgb, dst_pixel.rgb); }
        case 2u: { blended = blend_multiply(src_pixel.rgb, dst_pixel.rgb); }
        case 3u: { blended = blend_screen(src_pixel.rgb, dst_pixel.rgb); }
        case 4u: { blended = blend_overlay(src_pixel.rgb, dst_pixel.rgb); }
        default: { blended = blend_normal(src_pixel.rgb, dst_pixel.rgb); }
    }

    // Porter-Duff "over" compositing
    let out_alpha = src_alpha + dst_alpha * (1.0 - src_alpha);
    var out_rgb: vec3f;
    if out_alpha > 0.0 {
        out_rgb = (blended * src_alpha + dst_pixel.rgb * dst_alpha * (1.0 - src_alpha)) / out_alpha;
    } else {
        out_rgb = vec3f(0.0);
    }

    textureStore(output_texture, dst_coord, vec4f(out_rgb, out_alpha));
}
