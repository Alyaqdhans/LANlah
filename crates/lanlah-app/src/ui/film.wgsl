// Turns the brightness and colour of a picture into what a screen shows.

@group(0) @binding(0) var brightness: texture_2d<f32>;
@group(0) @binding(1) var colour: texture_2d<f32>;
@group(0) @binding(2) var smooth_edges: sampler;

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
    corner.place = place;
    return corner;
}

@fragment
fn develop(corner: Corner) -> @location(0) vec4<f32> {
    let y = (textureSample(brightness, smooth_edges, corner.place).r - 16.0 / 255.0) * 255.0 / 219.0;
    let c = (textureSample(colour, smooth_edges, corner.place).rg - 128.0 / 255.0) * 255.0 / 224.0;
    let light = vec3<f32>(
        y + 1.5748 * c.g,
        y - 0.1873 * c.r - 0.4681 * c.g,
        y + 1.8556 * c.r,
    );
    let shown = clamp(light, vec3<f32>(0.0), vec3<f32>(1.0));
    if is_linear {
        return vec4<f32>(pow(shown, vec3<f32>(2.2)), 1.0);
    }
    return vec4<f32>(shown, 1.0);
}
