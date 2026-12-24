// Ring Royale: comic shading for the wrestlers. Three flat tones, a rim light in the corner's
// color and a hard highlight, with an ink outline drawn from the back faces.
struct Wrestler {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    joints: array<mat4x4<f32>, 15>,
    // Light direction, then the white flash of a hit.
    key: vec4<f32>,
    // Rim color, then the extra glow of a charged finisher.
    rim: vec4<f32>,
    // Screen shake, then 1 while the head is close to the mat, then the outline width.
    extra: vec4<f32>,
};
@group(0) @binding(0) var<uniform> me: Wrestler;

struct BodyIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) joint: u32,
};
struct BodyOut {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) at: vec3<f32>,
};

fn place(in: BodyIn, grow: f32) -> BodyOut {
    let m = me.joints[in.joint];
    var world = m * vec4<f32>(in.pos, 1.0);
    if (in.joint == 2u && me.extra.z > 0.5) {
        // Long hair fans out along the mat instead of sinking through it.
        world.y = max(world.y, 0.008);
    }
    let turned = m * vec4<f32>(in.normal, 0.0);
    let n = normalize((me.view * vec4<f32>(turned.xyz, 0.0)).xyz);
    let seen = (me.view * world).xyz + n * grow;
    var clip = me.proj * vec4<f32>(seen, 1.0);
    clip.x += me.extra.x * clip.w;
    clip.y += me.extra.y * clip.w;
    // Depth runs from 0.5 up close to 0.1 far away: in front of the ring, behind the signs.
    clip.z = 0.1 * clip.w + 0.2 * (clip.w - clip.z);
    var out: BodyOut;
    out.position = clip;
    out.normal = n;
    out.color = in.color;
    out.at = seen;
    return out;
}

@vertex
fn vs_skin(in: BodyIn) -> BodyOut {
    return place(in, 0.0);
}

@vertex
fn vs_ink(in: BodyIn) -> BodyOut {
    return place(in, me.extra.w);
}

fn to_screen(c: vec3<f32>) -> vec3<f32> {
    let low = c * 12.92;
    let high = pow(max(c, vec3<f32>(0.0)), vec3<f32>(0.41666)) * 1.055 - vec3<f32>(0.055);
    return select(high, low, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs_skin(in: BodyOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var n = normalize(in.normal);
    if (!front) {
        n = -n;
    }
    let v = normalize(-in.at);
    let light = dot(n, me.key.xyz);
    var tone = mix(vec3<f32>(0.42, 0.35, 0.62), vec3<f32>(0.93, 0.91, 0.98), smoothstep(-0.02, 0.03, light));
    tone = mix(tone, vec3<f32>(1.17, 1.13, 1.07), smoothstep(0.52, 0.57, light));
    var c = in.color * tone;
    let turn = 1.0 - max(dot(n, v), 0.0);
    let edge = smoothstep(0.55, 0.61, turn * (0.62 + 0.42 * abs(n.x) + 0.28 * n.y));
    c = mix(c, me.rim.rgb * (1.05 + me.rim.w * 0.8) + in.color * 0.35, edge * (0.78 + 0.2 * me.rim.w));
    c += vec3<f32>(smoothstep(0.93, 0.95, dot(n, normalize(me.key.xyz + v))) * 0.16);
    c = mix(c, vec3<f32>(1.0, 0.96, 0.9), me.key.w);
    return vec4<f32>(to_screen(c), 1.0);
}

@fragment
fn fs_ink(in: BodyOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.03, 0.018, 0.06, 1.0);
}
