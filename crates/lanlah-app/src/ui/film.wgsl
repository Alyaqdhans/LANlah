// Turns the brightness and colour of a picture into what a screen shows.

@group(0) @binding(0) var brightness: texture_2d<f32>;
@group(0) @binding(1) var colour: texture_2d<f32>;
@group(0) @binding(2) var smooth_edges: sampler;

// Whether the window wants light instead of numbers.
override is_linear: bool = false;
// Whether a processor does all of this. It would need a tenth of a second for a good picture.
override is_plain: bool = false;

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

// How much four pixels in a row count for a place between the two in the middle. Edges stay sharp,
// and some of the contrast comes back that was lost when the picture was made smaller.
fn weights(part: f32) -> vec4<f32> {
    let near = vec2<f32>(part, 1.0 - part);
    let far = near + 1.0;
    let inner = (7.5 * near - 15.0) * near * near + 7.0;
    let outer = ((42.0 - 8.5 * far) * far - 66.0) * far + 32.0;
    return vec4<f32>(outer.x, inner.x, inner.y, outer.y) / 6.0;
}

// The brightness where a picture is seen larger than it is, from the sixteen pixels around it. They
// come in four squares, because that takes a quarter of the time.
fn enlarged(place: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(brightness));
    let at = place * size - 0.5;
    let first = floor(at);
    let across = weights(at.x - first.x);
    let down = weights(at.y - first.y);
    // Between four pixels. Each of these begins at the lower left and goes around: x, y, z, w.
    let above = textureGather(0, brightness, smooth_edges, first / size);
    let above_next = textureGather(0, brightness, smooth_edges, (first + vec2<f32>(2.0, 0.0)) / size);
    let below = textureGather(0, brightness, smooth_edges, (first + vec2<f32>(0.0, 2.0)) / size);
    let below_next = textureGather(0, brightness, smooth_edges, (first + 2.0) / size);
    let rows = vec4<f32>(
        dot(vec4<f32>(above.wz, above_next.wz), across),
        dot(vec4<f32>(above.xy, above_next.xy), across),
        dot(vec4<f32>(below.wz, below_next.wz), across),
        dot(vec4<f32>(below.xy, below_next.xy), across),
    );
    let near = vec4<f32>(above.y, above_next.x, below.z, below_next.w);
    let low = min(min(near.x, near.y), min(near.z, near.w));
    let high = max(max(near.x, near.y), max(near.z, near.w));
    // Much brighter or darker than what is around it would be a halo.
    let room = 0.1 * (high - low);
    return clamp(dot(rows, down), low - room, high + room);
}

// Brightness and colour of a pixel of the screen.
fn look(place: vec2<f32>) -> vec3<f32> {
    // How much of the picture belongs to it, as a share and in pixels of the picture.
    let share = abs(vec2<f32>(dpdx(place.x), dpdy(place.y)));
    let dense = share * vec2<f32>(textureDimensions(brightness));
    let most = max(dense.x, dense.y);
    if is_plain || most <= 1.01 {
        let c = textureSampleLevel(colour, smooth_edges, place, 0.0).rg;
        var y = textureSampleLevel(brightness, smooth_edges, place, 0.0).r;
        // In its own size it is shown as it is, and there is no jump from that to a larger one.
        // To return early here and to mix both afterwards is too much for the software renderer
        // of Windows 10, which loses its device.
        if !is_plain && most < 0.999 {
            let gain = min((1.0 / most - 1.0) * 4.0, 1.0);
            y += (enlarged(place) - y) * gain;
        }
        return vec3<f32>(y, c);
    }
    // The average of everything that belongs to it. Whoever only looks at the middle misses thin
    // lines, and letters get holes.
    let steps = vec2<i32>(clamp(ceil(dense - 0.01), vec2<f32>(1.0), vec2<f32>(8.0)));
    var sum = vec3<f32>(0.0);
    for (var row = 0; row < steps.y; row += 1) {
        for (var column = 0; column < steps.x; column += 1) {
            let step = (vec2<f32>(vec2<i32>(column, row)) + 0.5) / vec2<f32>(steps) - 0.5;
            let at = place + step * share;
            sum += vec3<f32>(
                textureSampleLevel(brightness, smooth_edges, at, 0.0).r,
                textureSampleLevel(colour, smooth_edges, at, 0.0).rg,
            );
        }
    }
    return sum / f32(steps.x * steps.y);
}

@fragment
fn develop(corner: Corner) -> @location(0) vec4<f32> {
    let seen = look(corner.place);
    let y = (seen.r - 16.0 / 255.0) * 255.0 / 219.0;
    let c = (seen.gb - 128.0 / 255.0) * 255.0 / 224.0;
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
