#import bevy_pbr::forward_io::{VertexOutput, FragmentOutput}
#import bevy_pbr::mesh_view_bindings::view

@group(2) @binding(0) var sky_faces: texture_2d_array<f32>;
@group(2) @binding(1) var sky_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    var out: FragmentOutput;
    let dir = normalize(in.world_position.xyz - view.world_position.xyz);
    let ad = abs(dir);

    var uv = vec2<f32>(0.5, 0.5);
    var layer: i32 = 0;

    if (ad.x >= ad.y && ad.x >= ad.z) {
        if (dir.x > 0.0) {
            // 0: rt (+X)
            layer = 0;
            uv = vec2<f32>(0.5 * (dir.z / dir.x + 1.0), 0.5 * (1.0 - dir.y / dir.x));
        } else {
            // 1: lf (-X)
            layer = 1;
            uv = vec2<f32>(0.5 * (1.0 + dir.z / dir.x), 0.5 * (1.0 + dir.y / dir.x));
        }
    } else if (ad.y >= ad.x && ad.y >= ad.z) {
        if (dir.y > 0.0) {
            // 4: up (+Y)
            layer = 4;
            uv = vec2<f32>(0.5 * (1.0 + dir.z / dir.y), 0.5 * (1.0 + dir.x / dir.y));
        } else {
            // 5: dn (-Y)
            layer = 5;
            uv = vec2<f32>(0.5 * (1.0 - dir.z / dir.y), 0.5 * (1.0 + dir.x / dir.y));
        }
    } else {
        if (dir.z > 0.0) {
            // 3: ft (+Z)
            layer = 3;
            uv = vec2<f32>(0.5 * (1.0 - dir.x / dir.z), 0.5 * (1.0 - dir.y / dir.z));
        } else {
            // 2: bk (-Z)
            layer = 2;
            uv = vec2<f32>(0.5 * (1.0 - dir.x / dir.z), 0.5 * (1.0 + dir.y / dir.z));
        }
    }

    uv = clamp(uv, vec2<f32>(0.001, 0.001), vec2<f32>(0.999, 0.999));
    out.color = textureSampleLevel(sky_faces, sky_sampler, uv, layer, 0.0);
    return out;
}
