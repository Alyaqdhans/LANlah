struct Window {
    transform: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> window: Window;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
}

@vertex
fn place(@location(0) position: vec2<f32>, @location(1) color: vec4<f32>) -> Corner {
    var corner: Corner;
    corner.position = window.transform * vec4<f32>(position, 0.0, 1.0);
    corner.color = vec4<f32>(color.rgb * color.a, color.a);
    return corner;
}

@fragment
fn fill(corner: Corner) -> @location(0) vec4<f32> {
    return corner.color;
}
