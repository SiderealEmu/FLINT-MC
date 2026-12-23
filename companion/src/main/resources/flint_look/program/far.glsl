// Land from afar, which the mod Distant Horizons draws: blocks of one colour, without pictures.
// Like the rest it only says what is there (solid.glsl, clear.glsl); the light comes later.
#include "/lib/common.glsl"
uniform mat4 gbufferModelViewInverse;
uniform vec3 cameraPosition;
#ifdef VSH
out vec4 tint;
out vec2 lit;
out vec3 player;
out vec3 normal;
flat out int stuff;
void main() {
    tint = gl_Color;
    lit = clamp((gl_TextureMatrix[1] * gl_MultiTexCoord1).xy, 0.0, 1.0);
    stuff = dhMaterialId;
    vec4 view = gl_ModelViewMatrix * gl_Vertex;
    player = (gbufferModelViewInverse * view).xyz;
    normal = mat3(gbufferModelViewInverse) * (gl_NormalMatrix * gl_Normal);
    gl_Position = gl_ProjectionMatrix * view;
}
#else
#include "/lib/water.glsl"
uniform float far;
uniform float viewWidth;
uniform float viewHeight;
uniform float frameTimeCounter;
uniform sampler2D depthtex0;
in vec4 tint;
in vec2 lit;
in vec3 player;
in vec3 normal;
flat in int stuff;
/* RENDERTARGETS: 0,1,2 */
layout(location = 0) out vec4 color;
layout(location = 1) out vec4 facing;
layout(location = 2) out vec4 material;

void main() {
    float away = length(player.xz);
    // The game's own land goes over it, a little further than it has to.
    if (away < far * 0.75) discard;
    vec3 n = normalize(normal);
    #ifdef CLEAR
    // (It is drawn after the game's own land, water and clouds.)
    if (texture(depthtex0, gl_FragCoord.xy / vec2(viewWidth, viewHeight)).r < 1.0) discard;
    if (stuff == DH_BLOCK_WATER) {
        // From far away waves are only a little roughness.
        if (n.y > 0.5) n = normalize(mix(waterNormal(player.xz + cameraPosition.xz, frameTimeCounter, away), vec3(0, 1, 0), smoothstep(100.0, 700.0, away)));
        color = vec4(toLinear(tint.rgb), 0.004);
        facing = vec4(packNormal(n), lit.y, lit.x);
        material = vec4(1.0, 0.02, 0.0, (float(KIND_WATER) + 0.5) / 16.0);
        return;
    }
    #endif
    vec3 c = tint.rgb;
    // What the pictures would do: a little change from block to block, up close.
    vec3 at = floor(player + cameraPosition - n * 0.01);
    c *= 1.0 + (hash12(at.xz + at.y * 17.0) - 0.5) * 0.14 * (1.0 - smoothstep(200.0, 900.0, away));
    int kind = stuff == DH_BLOCK_LEAVES ? KIND_LEAVES : stuff == DH_BLOCK_LAVA ? KIND_LAVA : KIND_PLAIN;
    float glow = stuff == DH_BLOCK_LAVA ? 0.8 : stuff == DH_BLOCK_ILLUMINATED ? 0.6 : 0.0;
    color = vec4(c, 1.0);
    facing = vec4(packNormal(n), lit.y, lit.x);
    material = vec4(0.0, 0.0, glow, (float(kind) + 0.5) / 16.0);
}
#endif
