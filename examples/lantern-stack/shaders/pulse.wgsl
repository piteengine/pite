struct VertexInput {
    @location(0) quad_pos: vec2<f32>,
    @location(1) unit_uv: vec2<f32>,
};

struct InstanceInput {
    @location(2) center_ndc: vec2<f32>,
    @location(3) size_px: vec2<f32>,
    @location(4) inv_viewport: vec2<f32>,
    @location(5) uv_rect: vec4<f32>,
    @location(6) rotation: f32,
    @location(7) color: vec4<f32>,
    @location(8) depth: f32,
    @location(9) alpha_cutoff: f32,
};

struct VertexOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha_cutoff: f32,
};

struct PiteUniforms {
    time: f32,
    _pad: f32,
    resolution: vec2<f32>,
    custom: vec4<f32>,
};

@group(0) @binding(0) var sprite_tex: texture_2d<f32>;
@group(0) @binding(1) var sprite_smp: sampler;
@group(1) @binding(0) var<uniform> pite: PiteUniforms;

@vertex
fn vs(vert: VertexInput, inst: InstanceInput) -> VertexOut {
    var out: VertexOut;
    let c = cos(inst.rotation);
    let s = sin(inst.rotation);
    let local_px = vert.quad_pos * inst.size_px;
    let rot_px = vec2<f32>(
        local_px.x * c - local_px.y * s,
        local_px.x * s + local_px.y * c,
    );
    let ndc = inst.center_ndc + vec2<f32>(rot_px.x * inst.inv_viewport.x, -rot_px.y * inst.inv_viewport.y);
    out.pos = vec4<f32>(ndc, inst.depth, 1.0);
    out.uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, vert.unit_uv);
    out.color = inst.color;
    out.alpha_cutoff = inst.alpha_cutoff;
    return out;
}

@fragment
fn fs(in: VertexOut) -> @location(0) vec4<f32> {
    let base = textureSample(sprite_tex, sprite_smp, in.uv) * in.color;
    if base.a < in.alpha_cutoff {
        discard;
    }
    let pulse = 0.78 + 0.28 * sin(pite.time * 4.0 + in.uv.y * 6.0);
    return vec4<f32>(base.rgb * pulse, base.a);
}
