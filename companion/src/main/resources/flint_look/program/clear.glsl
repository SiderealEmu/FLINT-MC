// Water, glass and the like, lit as they are drawn, over what is behind them. Water itself only
// says how its surface lies and what colour the biome gives it: how it looks comes from what one sees
// through it (composite.glsl).
#include "/lib/common.glsl"
#ifdef VSH
in vec4 mc_Entity;
in vec4 at_tangent;
uniform mat4 gbufferModelViewInverse;
uniform vec3 cameraPosition;
out vec2 uv;
out vec2 lit;
out vec4 tint;
out mat3 tangents;
out vec3 player;
flat out int kind;
void main() {
    uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy;
    lit = clamp((gl_TextureMatrix[1] * gl_MultiTexCoord1).xy * 1.0666 - 0.0333, 0.0, 1.0);
    tint = gl_Color;
    kind = abs(mc_Entity.x - 10005.0) < 0.5 ? KIND_WATER : KIND_PLAIN;
    vec4 view = gl_ModelViewMatrix * gl_Vertex;
    player = (gbufferModelViewInverse * view).xyz;
    gl_Position = gl_ProjectionMatrix * view;
    vec3 n = normalize(gl_NormalMatrix * gl_Normal);
    vec3 t = dot(at_tangent.xyz, at_tangent.xyz) > 0.01 ? normalize(gl_NormalMatrix * at_tangent.xyz) : normalize(cross(n, vec3(0.31, 0.77, 0.55)));
    tangents = mat3(gbufferModelViewInverse) * mat3(t, cross(t, n) * (at_tangent.w < 0.0 ? -1.0 : 1.0), n);
}
#else
#include "/lib/material.glsl"
#include "/lib/sky.glsl"
#include "/lib/shadow.glsl"
#include "/lib/light.glsl"
#include "/lib/water.glsl"
uniform vec3 cameraPosition;
uniform float frameTimeCounter;
in vec2 uv;
in vec2 lit;
in vec4 tint;
in mat3 tangents;
in vec3 player;
flat in int kind;
/* RENDERTARGETS: 0,1,2 */
layout(location = 0) out vec4 color;
layout(location = 1) out vec4 facing;
layout(location = 2) out vec4 material;
void main() {
    if (kind == KIND_WATER) {
        vec3 n = tangents[2];
        if (abs(n.y) > 0.5) {
            vec3 at = player + cameraPosition;
            n = waterNormal(at.xz, frameTimeCounter, length(player)) * sign(n.y);
        }
        color = vec4(toLinear(tint.rgb), 0.004);
        facing = vec4(packNormal(n), lit.y, lit.x);
        material = vec4(tint.rgb, (float(KIND_WATER) + 0.5) / 16.0);
        return;
    }
    vec4 c = texture(gtexture, uv) * tint;
    if (c.a < 0.004) discard;
    Look l = surface(uv, tangents, kind, c.rgb);
    Surface s;
    s.albedo = toLinear(c.rgb);
    s.normal = l.normal;
    s.rough = sq(1.0 - max(l.material.r, 0.6));
    s.f0 = vec3(0.05);
    s.metal = 0.0; s.glow = 0.0; s.through = 0.5;
    vec3 toSun = mat3(gbufferModelViewInverse) * normalize(shadowLightPosition);
    vec3 light = skyAmbient(s.normal) * skyLight(lit.y) + LOOK_LAMP_COLOR * blockLight(lit.x) + LOOK_DARK;
    #ifdef HAS_SUN
    vec3 shade = sunShadow(player, s.normal, abs(dot(s.normal, toSun)), dither(gl_FragCoord.xy));
    vec3 direct = directLight(s, -normalize(player), toSun) * sunColor() * shade * smoothstep(0.0, 0.15, lit.y);
    #else
    vec3 direct = vec3(0.0);
    #endif
    color = vec4(s.albedo * light + direct, c.a);
    facing = vec4(packNormal(s.normal), lit.y, lit.x);
    material = vec4(max(l.material.r, 0.85), 0.05, 0.0, 0.5 / 16.0);
}
#endif
