#include "/lib/common.glsl"
#ifdef VSH
in vec4 mc_Entity;
uniform mat4 shadowProjection;
#if WAVING == 1
uniform mat4 shadowModelView;
uniform mat4 shadowModelViewInverse;
uniform vec3 cameraPosition;
in vec2 mc_midTexCoord;
#include "/lib/wind.glsl"
#endif
out vec2 uv;
out vec4 tint;
flat out int kind;
void main() {
    uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy;
    tint = gl_Color;
    kind = abs(mc_Entity.x - 10005.0) < 0.5 ? KIND_WATER : KIND_PLAIN;
    vec4 view = gl_ModelViewMatrix * gl_Vertex;
    #if WAVING == 1
    // The shade goes along with what sways (solid.glsl).
    int block = int(mc_Entity.x + 0.5) - 10000;
    int sways = block == UPPER_HALF ? KIND_PLANT : block;
    if (sways == KIND_LEAVES || sways == KIND_PLANT) {
        vec4 player = shadowModelViewInverse * view;
        float loose = looseness(block, gl_MultiTexCoord0.y < mc_midTexCoord.y);
        float sky = clamp((gl_TextureMatrix[1] * gl_MultiTexCoord1).y * 1.0666 - 0.0333, 0.0, 1.0);
        player.xyz += windSway(player.xyz + cameraPosition, sways, loose, sky);
        view = shadowModelView * player;
    }
    #endif
    gl_Position = gl_ProjectionMatrix * view;
    // As shadowScreen in lib/shadow.glsl has it.
    gl_Position.xy /= length(gl_Position.xy) * 0.88 + 0.12;
    gl_Position.z *= 0.25;
}
#else
uniform sampler2D gtexture;
in vec2 uv;
in vec4 tint;
flat in int kind;
layout(location = 0) out vec4 color;
void main() {
    // (Water lets light through; what it does to it is worked out where it lands.)
    if (kind == KIND_WATER) discard;
    color = texture(gtexture, uv) * tint;
    if (color.a < 0.1) discard;
}
#endif
