#import bevy_pbr::forward_io::{VertexOutput, FragmentOutput}
#import bevy_pbr::mesh_view_bindings::view

@group(2) @binding(0) var sky_cubemap: texture_cube<f32>;
@group(2) @binding(1) var sky_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    var out: FragmentOutput;
    let dir = normalize(in.world_position.xyz - view.world_position.xyz);
    out.color = textureSample(sky_cubemap, sky_sampler, dir);
    return out;
}
