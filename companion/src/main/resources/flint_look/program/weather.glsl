// Rain and snow: thin, over what is lit already. They leave no mark in the other buffers, so
// what is behind them still shines as it should.
#include "/lib/common.glsl"
#ifdef VSH
out vec2 uv;
out vec2 lit;
out vec4 tint;
void main() {
    uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy;
    lit = clamp((gl_TextureMatrix[1] * gl_MultiTexCoord1).xy * 1.0666 - 0.0333, 0.0, 1.0);
    tint = gl_Color;
    gl_Position = gl_ProjectionMatrix * (gl_ModelViewMatrix * gl_Vertex);
}
#else
#include "/lib/sky.glsl"
uniform sampler2D gtexture;
in vec2 uv;
in vec2 lit;
in vec4 tint;
/* RENDERTARGETS: 0 */
layout(location = 0) out vec4 color;
void main() {
    vec4 c = texture(gtexture, uv) * tint;
    if (c.a < 0.01) discard;
    vec3 grey = mix(vec3(luma(c.rgb)), c.rgb, 0.3);
    vec3 light = skyColor(vec3(0, 1, 0)) * skyLight(lit.y) + LOOK_LAMP_COLOR * blockLight(lit.x) * 0.5 + LOOK_DARK;
    color = vec4(toLinear(grey) * light * 1.4, c.a * 0.32);
}
#endif
