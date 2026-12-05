// A bent drawing as `bend.wgsl` lays it, colour times alpha in 16-bit floats, made straight
// colour in sRGB rounded to 8 bits as `iskra_render::bend` rounds it.

struct Settle {
    unused: vec4<f32>,
};

@group(0) @binding(0) var<uniform> settle: Settle;
@group(0) @binding(1) var laid: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the whole picture.
    var corners = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    return vec4<f32>(corners[index], 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let seen = textureLoad(laid, vec2<i32>(at.xy), 0);
    if (seen.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    let colour = floor(clamp(seen.rgb / seen.a, vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0 + vec3<f32>(0.5));
    return vec4<f32>(colour, floor(clamp(seen.a, 0.0, 1.0) * 255.0 + 0.5)) / 255.0;
}
