#include "/lib/common.glsl"
#ifdef VSH
in vec4 mc_Entity;
uniform mat4 shadowProjection;
out vec2 uv;
out vec4 tint;
flat out int kind;
void main() {
    uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy;
    tint = gl_Color;
    kind = abs(mc_Entity.x - 10005.0) < 0.5 ? KIND_WATER : KIND_PLAIN;
    gl_Position = gl_ProjectionMatrix * (gl_ModelViewMatrix * gl_Vertex);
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
