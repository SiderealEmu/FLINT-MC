// Shadows of the sun or moon: sharp where they start, softer further away, with coloured light
// through stained glass.
uniform mat4 shadowModelView;
uniform mat4 shadowProjection;
uniform sampler2D shadowtex0;
uniform sampler2D shadowtex1;
uniform sampler2D shadowcolor0;

const int shadowMapResolution = 3072; // [1024 2048 3072 4096]
const float shadowDistance = 112.0; // [64.0 112.0 160.0]
const float shadowDistanceRenderMul = 1.0;
// (`sunPathRotation` is in lib/look.glsl: the game reads it as a plain number.)

// The map has more room for what is near.
float stretch(vec2 p) { return length(p) * 0.88 + 0.12; }
vec3 shadowClip(vec3 player) {
    vec4 v = shadowProjection * (shadowModelView * vec4(player, 1.0));
    return v.xyz;
}
vec3 shadowScreen(vec3 clip) {
    clip.xy /= stretch(clip.xy);
    clip.z *= 0.25;
    return clip * 0.5 + 0.5;
}

vec3 shadowTap(vec3 s) {
    float solid = step(s.z, texture(shadowtex1, s.xy).r);
    if (solid < 0.5) return vec3(0.0);
    if (s.z <= texture(shadowtex0, s.xy).r) return vec3(1.0);
    vec4 glass = texture(shadowcolor0, s.xy);
    return toLinear(glass.rgb) * (1.0 - glass.a * 0.6);
}

// `player` is relative to the camera, `n` the surface's direction in the world, `noise` 0 to 1.
vec3 sunShadow(vec3 player, vec3 n, float facing, float noise) {
    float away = length(player);
    float fade = smoothstep(shadowDistance * 0.8, shadowDistance * 0.98, away);
    if (fade >= 1.0) return vec3(1.0);
    vec3 clip = shadowClip(player);
    float warp = stretch(clip.xy);
    clip = shadowClip(player + n * (0.035 + 0.10 * warp) * (1.4 - facing));
    #if SHADOW_QUALITY == 0
    return mix(shadowTap(shadowScreen(clip) - vec3(0, 0, 0.0002)), vec3(1.0), fade);
    #else
    int taps = SHADOW_QUALITY * 8;
    float turn = noise * 2.0 * PI;
    // How far away what throws the shadow is.
    float gap = 0.0, found = 0.0;
    for (int i = 0; i < 6; i++) {
        float a = turn + float(i) * 2.39996, r = sqrt((float(i) + 0.5) / 6.0) * 1.2 / shadowDistance;
        vec3 s = shadowScreen(clip + vec3(cos(a), sin(a), 0.0) * r);
        float d = texture(shadowtex1, s.xy).r;
        if (d < s.z - 0.0003) { gap += s.z - d; found += 1.0; }
    }
    float wide = found > 0.0 ? gap / found : 0.0;
    float radius = clamp(wide * 5.5 * LOOK_SHADOW_SOFTNESS, 0.035, 0.9) / shadowDistance;
    vec3 sum = vec3(0.0);
    for (int i = 0; i < taps; i++) {
        float a = turn + float(i) * 2.39996, r = sqrt((float(i) + 0.5) / float(taps)) * radius;
        sum += shadowTap(shadowScreen(clip + vec3(cos(a), sin(a), 0.0) * r) - vec3(0, 0, 0.00015));
    }
    return mix(sum / float(taps), vec3(1.0), fade);
    #endif
}
