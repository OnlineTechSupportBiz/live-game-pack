// Ring Royale: shapes, pictures and lettering of the stage. Colors stay in screen (gamma) space.
struct Stage {
    size: vec2<f32>,
    pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> stage: Stage;
@group(0) @binding(1) var letters: texture_2d<f32>;
@group(0) @binding(2) var smooth_sampler: sampler;
@group(1) @binding(0) var picture: texture_2d<f32>;

struct FlatIn {
    @location(0) pos: vec2<f32>,
    @location(1) z: f32,
    @location(2) kind: f32,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) edge: f32,
    @location(6) range: f32,
};
struct FlatOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) lettering: vec3<f32>,
};

@vertex
fn vs_flat(in: FlatIn) -> FlatOut {
    var out: FlatOut;
    out.position = vec4<f32>(in.pos.x / stage.size.x * 2.0 - 1.0, 1.0 - in.pos.y / stage.size.y * 2.0, in.z, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    out.lettering = vec3<f32>(in.kind, in.edge, in.range);
    return out;
}

@fragment
fn fs_flat(in: FlatOut) -> @location(0) vec4<f32> {
    let pic = textureSample(picture, smooth_sampler, in.uv);
    let field = textureSample(letters, smooth_sampler, in.uv).r;
    let kind = in.lettering.x;
    let flat_color = vec4<f32>(in.color.rgb * in.color.a, in.color.a);
    let cover = clamp((field - in.lettering.y) * in.lettering.z + 0.5, 0.0, 1.0);
    if (kind > 1.5) {
        return flat_color * cover;
    }
    if (kind > 0.5) {
        return pic * in.color.a;
    }
    return flat_color;
}
