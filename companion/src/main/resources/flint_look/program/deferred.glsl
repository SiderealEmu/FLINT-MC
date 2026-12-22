// The light: sun or moon with shadows, the sky, lamps; and the sky itself where nothing is.
#include "/lib/common.glsl"
#include "/lib/sky.glsl"
#include "/lib/shadow.glsl"
#include "/lib/light.glsl"
#include "/lib/water.glsl"
/*
const int colortex0Format = RGBA16F;
const int colortex1Format = RGBA16;
const int colortex2Format = RGBA8;
const int colortex3Format = RGBA16F;
const bool colortex0Clear = true;
const vec4 colortex0ClearColor = vec4(0.0, 0.0, 0.0, 1.0);
*/
const float ambientOcclusionLevel = 1.0;
const float eyeBrightnessHalflife = 6.0;
uniform sampler2D colortex0;
uniform sampler2D colortex1;
uniform sampler2D colortex2;
uniform sampler2D depthtex0;
uniform sampler2D depthtex1;
uniform mat4 gbufferProjectionInverse;
uniform mat4 gbufferProjection;
uniform vec3 cameraPosition;
uniform float frameTimeCounter;
uniform float viewWidth;
uniform float viewHeight;
uniform float nightVision;
uniform int isEyeInWater;
uniform int heldBlockLightValue;
uniform int heldBlockLightValue2;
in vec2 uv;
/* RENDERTARGETS: 0,3 */
layout(location = 0) out vec4 color;
layout(location = 1) out vec4 own; // the picture itself: what metal mirrors has its colour

vec3 viewAt(vec2 at, float depth) {
    vec4 v = gbufferProjectionInverse * vec4(vec3(at, depth) * 2.0 - 1.0, 1.0);
    return v.xyz / v.w;
}

// Dark where surfaces meet: how much of the half sphere above is filled by what is near.
float corners(vec3 view, vec3 n, float noise) {
    float reach = min(1.1 / -view.z, 0.25), sum = 0.0;
    vec2 shape = vec2(gbufferProjection[0][0], gbufferProjection[1][1]) * 0.5;
    for (int i = 0; i < 8; i++) {
        float a = (float(i) + noise) * 2.39996, r = (float(i) + noise + 0.2) / 8.2;
        vec2 at = uv + vec2(cos(a), sin(a)) * r * reach * shape;
        vec3 to = viewAt(at, texture(depthtex1, at).r) - view;
        float far = length(to);
        sum += max(dot(to / max(far, 1e-3), n) - 0.12, 0.0) * (1.0 - smoothstep(0.2, 1.4, far));
    }
    return clamp(1.0 - sum / 8.0 * 2.2, 0.0, 1.0);
}

vec3 stars(vec3 dir) {
    if (dir.y < 0.0) return vec3(0.0);
    vec3 sun = mat3(gbufferModelViewInverse) * normalize(sunPosition);
    // They turn with the sky.
    vec2 p = vec2(atan(dir.x, dir.y) - atan(sun.x, sun.y), dir.z) * 90.0;
    vec2 cell = floor(p);
    float pick = hash12(cell);
    vec2 at = vec2(hash12(cell + 7.1), hash12(cell + 3.3)) * 0.6 + 0.2;
    float dot_ = (1.0 - smoothstep(0.0, 0.11, length(fract(p) - at) / (0.6 + pick)));
    return vec3(0.8, 0.9, 1.0) * dot_ * step(0.93, pick) * (pick - 0.92) * 14.0;
}

void main() {
    vec4 there = texture(colortex0, uv);
    own = vec4(toLinear(there.rgb), 1.0);
    float depth = texture(depthtex0, uv).r;
    vec3 view = viewAt(uv, depth);
    vec3 player = (gbufferModelViewInverse * vec4(view, 1.0)).xyz;
    vec3 dir = normalize(mat3(gbufferModelViewInverse) * view);
    if (depth >= 1.0) {
        #ifdef HAS_SUN
        vec3 c = skyColor(dir);
        vec3 sun = mat3(gbufferModelViewInverse) * normalize(sunPosition);
        float clear = 1.0 - rainStrength;
        float disc = smoothstep(0.99925, 0.9995, dot(dir, sun));
        c += mix(LOOK_SUN_LOW, LOOK_SUN_HIGH, smoothstep(0.0, 0.5, sun.y)) * disc * 42.0 * clear * smoothstep(-0.06, 0.0, dir.y);
        float moon = smoothstep(0.99955, 0.9997, dot(dir, -sun));
        c += LOOK_MOON_COLOR * moon * 2.2 * clear * smoothstep(-0.06, 0.0, dir.y);
        c += stars(dir) * (1.0 - dayPart(sun.y + 0.12)) * clear * (1.0 - moon);
        #else
        vec3 c = toLinear(there.rgb) * 0.0 + AIR_COLOR;
        #endif
        color = vec4(c, 1.0);
        return;
    }
    vec4 facing = texture(colortex1, uv), material = texture(colortex2, uv);
    int kind = int(material.a * 16.0);
    Surface s;
    s.albedo = toLinear(there.rgb);
    s.normal = unpackNormal(facing.xy);
    s.rough = max(sq(1.0 - material.r), 0.02);
    int f0 = int(material.g * 255.0 + 0.5);
    s.metal = f0 >= 230 ? 1.0 : 0.0;
    s.f0 = s.metal > 0.5 ? s.albedo : vec3(max(material.g, 0.02));
    s.glow = material.b;
    s.through = kind == KIND_LEAVES ? 0.65 : kind == KIND_PLANT ? 0.9 : 0.0;
    float sky = facing.z, lamp = facing.w, noise = dither(gl_FragCoord.xy);

    float shade = there.a * corners(view, transpose(mat3(gbufferModelViewInverse)) * s.normal, noise);
    vec3 light = LOOK_LAMP_COLOR * blockLight(lamp) + LOOK_DARK + nightVision * 0.35;
    float held = max(heldBlockLightValue, heldBlockLightValue2) / 15.0;
    light += LOOK_LAMP_COLOR * held * held * 1.4 / (1.0 + dot(player, player) * 0.45) * (0.35 + 0.65 * max(dot(s.normal, -dir), 0.0));
    #ifdef HAS_SUN
    light += skyAmbient(s.normal) * skyLight(sky);
    vec3 toSun = mat3(gbufferModelViewInverse) * normalize(shadowLightPosition);
    vec3 shadow = sunShadow(player, s.normal, max(dot(s.normal, toSun), 0.0), noise);
    // (Beyond the map's reach what the sky's light says has to do.)
    shadow *= smoothstep(0.0, 0.2, sky + float(length(player) < 24.0) * 0.2);
    if (isEyeInWater == 1) shadow *= 0.5 + caustics(player + cameraPosition, toSun, frameTimeCounter);
    vec3 direct = directLight(s, -dir, toSun) * sunColor() * shadow;
    // A little sunlight comes back off the ground.
    light += sunColor() * skyLight(sky) * 0.035 * vec3(1.0, 0.92, 0.78) * (0.6 - 0.4 * s.normal.y);
    #else
    // Without a sun the air gives the light, but paler than it looks: red light on red rock would
    // leave nothing to tell apart.
    light += mix(vec3(luma(AIR_COLOR)), AIR_COLOR, 0.35) * 2.4 * (0.75 + 0.25 * s.normal.y) + LOOK_DARK * 3.0;
    vec3 direct = vec3(0.0);
    #endif
    // Real metal has no colour but in what it mirrors (composite.glsl adds that). Blocks of it would
    // often look black that way, so they keep a part of their own.
    vec3 body = s.albedo * (1.0 - 0.6 * s.metal);
    vec3 c = body * light * shade + direct;
    c += s.albedo * s.glow * LOOK_GLOW * (kind == KIND_LAVA ? 1.6 : 1.0);
    color = vec4(c, 1.0);
}
