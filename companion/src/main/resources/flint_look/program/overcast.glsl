// Puts the clouds into the picture: smoothed, but not across the edges of what is in front.
#include "/lib/common.glsl"
#include "/lib/cloudpicture.glsl"
uniform sampler2D colortex0;
in vec2 uv;
/* RENDERTARGETS: 0 */
layout(location = 0) out vec4 color;

void main() {
    vec4 c = texture(colortex0, uv);
    #ifdef HAS_SUN
    vec4 clouds = cloudPicture(uv);
    c.rgb = c.rgb * clouds.a + clouds.rgb;
    #endif
    color = c;
}
