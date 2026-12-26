// Puts a part of a picture on the screen.

struct Look {
    // Where the part begins, and how large it is, from 0 to 1.
    part: vec4<f32>,
    opacity: f32,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smooth_edges: sampler;
@group(1) @binding(0) var<uniform> look: Look;

// Whether the window wants light instead of numbers.
override is_linear: bool = false;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) place: vec2<f32>,
}

@vertex
fn stretch(@builtin(vertex_index) index: u32) -> Corner {
    let place = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    var corner: Corner;
    corner.position = vec4<f32>(place.x * 2.0 - 1.0, 1.0 - place.y * 2.0, 0.0, 1.0);
    corner.place = look.part.xy + place * look.part.zw;
    return corner;
}

@fragment
fn develop(corner: Corner) -> @location(0) vec4<f32> {
    let dot = textureSample(picture, smooth_edges, corner.place);
    if is_linear && dot.a > 0.0 {
        let light = pow(dot.rgb / dot.a, vec3<f32>(2.2)) * dot.a;
        return vec4<f32>(light, dot.a) * look.opacity;
    }
    return dot * look.opacity;
}
