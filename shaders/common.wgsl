// Common shader utilities for NeoUtl

// Clamp a float to [0, 1]
fn saturate(x: f32) -> f32 {
    return clamp(x, 0.0, 1.0);
}

// Linear interpolation
fn lerp3(a: vec3f, b: vec3f, t: f32) -> vec3f {
    return a + (b - a) * t;
}

// sRGB to linear conversion
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        return c / 12.92;
    } else {
        return pow((c + 0.055) / 1.055, 2.4);
    }
}

// Linear to sRGB conversion
fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        return c * 12.92;
    } else {
        return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
    }
}

fn srgb_to_linear_rgb(color: vec3f) -> vec3f {
    return vec3f(
        srgb_to_linear(color.r),
        srgb_to_linear(color.g),
        srgb_to_linear(color.b),
    );
}

fn linear_to_srgb_rgb(color: vec3f) -> vec3f {
    return vec3f(
        linear_to_srgb(color.r),
        linear_to_srgb(color.g),
        linear_to_srgb(color.b),
    );
}
