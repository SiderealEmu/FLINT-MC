// Everything solid (and the hand, creatures, particles): it only says what is there. The light
// falls on it later, all at once (deferred.glsl).
#include "/lib/common.glsl"
#ifdef VSH
in vec4 mc_Entity;
in vec4 at_tangent;
uniform mat4 gbufferModelView;
uniform mat4 gbufferModelViewInverse;
uniform vec3 cameraPosition;
#if defined TERRAIN && WAVING == 1
#include "/lib/wind.glsl"
#endif
in vec2 mc_midTexCoord;
out vec2 uv;
out vec2 lit;
out vec4 tint;
out mat3 tangents;
#ifdef TERRAIN
out vec3 place;
#endif
flat out int kind;

void main() {
    uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy;
    lit = clamp((gl_TextureMatrix[1] * gl_MultiTexCoord1).xy * 1.0666 - 0.0333, 0.0, 1.0);
    tint = gl_Color;
    kind = KIND_PLAIN;
    #ifdef TERRAIN
    if (mc_Entity.x > 10000.0 && mc_Entity.x < 10014.0) kind = int(mc_Entity.x + 0.5) - 10000;
    int block = kind;
    if (block == UPPER_HALF || block == STIFF_PLANT) kind = KIND_PLANT;
    #endif
    #ifdef HAND
    kind = KIND_HAND;
    #endif
    #ifdef CREATURE
    kind = KIND_CREATURE;
    #endif
    vec4 view = gl_ModelViewMatrix * gl_Vertex;
    #ifdef TERRAIN
    place = (gbufferModelViewInverse * view).xyz + cameraPosition;
    #endif
    #if defined TERRAIN && WAVING == 1
    if (kind == KIND_LEAVES || kind == KIND_PLANT) {
        vec4 player = gbufferModelViewInverse * view;
        vec3 at = player.xyz + cameraPosition;
        float loose = looseness(block, gl_MultiTexCoord0.y < mc_midTexCoord.y);
        player.xyz += windSway(at, kind, loose, lit.y);
        view = gbufferModelView * player;
    }
    #endif
    gl_Position = gl_ProjectionMatrix * view;
    vec3 n = normalize(gl_NormalMatrix * gl_Normal);
    vec3 t = at_tangent.xyz;
    t = dot(t, t) > 0.01 ? normalize(gl_NormalMatrix * t) : normalize(cross(n, vec3(0.31, 0.77, 0.55)));
    vec3 b = cross(t, n) * (at_tangent.w < 0.0 ? -1.0 : 1.0);
    // The world's directions, which stay when the player turns.
    tangents = mat3(gbufferModelViewInverse) * mat3(t, b, n);
}
#else
#include "/lib/material.glsl"
#ifdef TERRAIN
#include "/lib/lava.glsl"
uniform float frameTimeCounter;
uniform vec3 cameraPosition;
in vec3 place;
#endif
uniform float alphaTestRef;
uniform vec4 entityColor;
in vec2 uv;
in vec2 lit;
in vec4 tint;
in mat3 tangents;
flat in int kind;
#if defined CLOUDS && defined DISTANT_HORIZONS
#include "/lib/depth.glsl"
uniform float viewWidth;
uniform float viewHeight;
#endif
/* RENDERTARGETS: 0,1,2 */
layout(location = 0) out vec4 color;
layout(location = 1) out vec4 facing;
layout(location = 2) out vec4 material;

void main() {
    #if defined CLOUDS && defined DISTANT_HORIZONS
    // Behind a mountain far away, which the game knows nothing of.
    vec2 at = gl_FragCoord.xy / vec2(viewWidth, viewHeight);
    float land = texture(dhDepthTex1, at).r;
    if (land < 1.0 && unproject(dhProjectionInverse, at, land).z > viewAt(at, gl_FragCoord.z).z) discard;
    #endif
    #ifdef PLAIN
    vec4 c = tint;
    #else
    vec4 c = texture(gtexture, uv) * vec4(tint.rgb, 1.0);
    #ifndef TERRAIN
    c.a *= tint.a;
    #endif
    if (c.a < alphaTestRef) discard;
    #endif
    #ifdef CREATURE
    c.rgb = mix(c.rgb, entityColor.rgb, entityColor.a);
    #endif
    mat3 way = tangents;
    if (!gl_FrontFacing) way[2] = -way[2];
    #ifdef PLAIN
    Look l = Look(vec3(0, 1, 0), 1.0, vec4(0.0, 0.04, 0.0, 0.5 / 16.0));
    #else
    Look l = surface(uv, way, kind, c.rgb);
    #endif
    #ifdef TERRAIN
    // (The corners' shade, which the game puts into the alpha of the colour.)
    l.shade *= tint.a;
    if (kind == KIND_PLANT) l.normal = normalize(l.normal * 0.25 + vec3(0, 1, 0));
    #endif
    #ifdef TERRAIN
    if (kind == KIND_LAVA) {
        Lava lava = lavaAt(place, way[2], c.rgb, length(place - cameraPosition), frameTimeCounter);
        c.rgb = lava.color;
        l = Look(normalize(way[2] + lava.slope), 1.0, vec4(0.25, 0.04, lava.glow, l.material.a));
    }
    #endif
    #ifdef GLOWS
    l.material.b = 0.7;
    #endif
    color = vec4(c.rgb, 1.0);
    facing = vec4(packNormal(normalize(l.normal)), lit.y, lit.x);
    material = vec4(l.material.rg, l.material.b, l.material.a);
    // The shade goes along with the picture: only light from all around cares for it.
    color.a = clamp(l.shade, 0.02, 1.0);
}
#endif
