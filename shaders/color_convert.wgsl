// Color space conversion compute shader
// Converts between YUV (NV12/YUV420p) and RGBA

struct Params {
    width: u32,
    height: u32,
    // 0 = YUV→RGBA, 1 = RGBA→YUV
    direction: u32,
    // 0 = BT.601, 1 = BT.709
    color_space: u32,
}

@group(0) @binding(0) var input_texture: texture_2d<f32>;
@group(0) @binding(1) var output_texture: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> params: Params;

// BT.601 coefficients
const BT601_KR: f32 = 0.299;
const BT601_KG: f32 = 0.587;
const BT601_KB: f32 = 0.114;

// BT.709 coefficients
const BT709_KR: f32 = 0.2126;
const BT709_KG: f32 = 0.7152;
const BT709_KB: f32 = 0.0722;

fn yuv_to_rgb_bt601(y: f32, u: f32, v: f32) -> vec3f {
    let r = y + 1.402 * v;
    let g = y - 0.344136 * u - 0.714136 * v;
    let b = y + 1.772 * u;
    return clamp(vec3f(r, g, b), vec3f(0.0), vec3f(1.0));
}

fn yuv_to_rgb_bt709(y: f32, u: f32, v: f32) -> vec3f {
    let r = y + 1.5748 * v;
    let g = y - 0.1873 * u - 0.4681 * v;
    let b = y + 1.8556 * u;
    return clamp(vec3f(r, g, b), vec3f(0.0), vec3f(1.0));
}

fn rgb_to_yuv_bt601(r: f32, g: f32, b: f32) -> vec3f {
    let y = BT601_KR * r + BT601_KG * g + BT601_KB * b;
    let u = (b - y) / (2.0 * (1.0 - BT601_KB));
    let v = (r - y) / (2.0 * (1.0 - BT601_KR));
    return vec3f(y, u, v);
}

fn rgb_to_yuv_bt709(r: f32, g: f32, b: f32) -> vec3f {
    let y = BT709_KR * r + BT709_KG * g + BT709_KB * b;
    let u = (b - y) / (2.0 * (1.0 - BT709_KB));
    let v = (r - y) / (2.0 * (1.0 - BT709_KR));
    return vec3f(y, u, v);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) gid: vec3u) {
    let x = gid.x;
    let y = gid.y;

    if x >= params.width || y >= params.height {
        return;
    }

    let coord = vec2i(i32(x), i32(y));

    if params.direction == 0u {
        // YUV → RGBA
        // Input texture stores YUV packed as: R=Y, G=U, B=V
        let yuv_pixel = textureLoad(input_texture, coord, 0);
        let y_val = yuv_pixel.r;
        let u_val = yuv_pixel.g - 0.5;  // Unbias from [0,1] to [-0.5, 0.5]
        let v_val = yuv_pixel.b - 0.5;

        var rgb: vec3f;
        if params.color_space == 0u {
            rgb = yuv_to_rgb_bt601(y_val, u_val, v_val);
        } else {
            rgb = yuv_to_rgb_bt709(y_val, u_val, v_val);
        }

        textureStore(output_texture, coord, vec4f(rgb, 1.0));
    } else {
        // RGBA → YUV
        let rgba = textureLoad(input_texture, coord, 0);

        var yuv: vec3f;
        if params.color_space == 0u {
            yuv = rgb_to_yuv_bt601(rgba.r, rgba.g, rgba.b);
        } else {
            yuv = rgb_to_yuv_bt709(rgba.r, rgba.g, rgba.b);
        }

        // Bias U/V to [0,1] for storage
        textureStore(output_texture, coord, vec4f(yuv.x, yuv.y + 0.5, yuv.z + 0.5, 1.0));
    }
}
