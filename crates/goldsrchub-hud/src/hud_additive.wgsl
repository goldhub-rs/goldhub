#import bevy_ui::ui_vertex_output::UiVertexOutput

struct HudAdditiveUniform {
    color: vec4<f32>,
    uv_rect: vec4<f32>,
};

@group(1) @binding(0) var<uniform> material: HudAdditiveUniform;
@group(1) @binding(1) var sprite_texture: texture_2d<f32>;
@group(1) @binding(2) var sprite_sampler: sampler;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let uv = mix(material.uv_rect.xy, material.uv_rect.zw, in.uv);
    let tex = textureSample(sprite_texture, sprite_sampler, uv);
    return vec4<f32>(material.color.rgb * tex.rgb, saturate(material.color.a * tex.a));
}
