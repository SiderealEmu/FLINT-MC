// The clouds, on a picture of half the size (lib/clouds.glsl).
#include "/lib/common.glsl"
#include "/lib/sky.glsl"
#include "/lib/depth.glsl"
uniform vec3 cameraPosition;
#include "/lib/clouds.glsl"
/*
const int colortex4Format = RGBA16F;
*/
in vec2 uv;
/* RENDERTARGETS: 4 */
layout(location = 0) out vec4 clouds;

// Nine different starts in each three by three, which lib/cloudpicture.glsl puts together again.
float start() {
    ivec2 p = ivec2(gl_FragCoord.xy) % 3;
    return (float((p.x * 4 + p.y * 3) % 9) + 0.5) / 9.0;
}

void main() {
    clouds = vec4(0.0, 0.0, 0.0, 1.0);
    #if defined HAS_SUN && CLOUD_STEPS > 0
    vec4 place = inFront(uv);
    vec3 dir = normalize(mat3(gbufferModelViewInverse) * place.xyz);
    clouds = cloudsAlong(dir, place.w > 0.0 ? length(place.xyz) : 1e6, start());
    #endif
}
