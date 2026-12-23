// The clouds' picture (program/clouds.glsl) at a place on the screen.
uniform sampler2D colortex4;
uniform sampler2D depthtex1;
uniform float viewWidth;
uniform float viewHeight;

vec4 cloudPicture(vec2 at) {
    vec2 px = 2.0 / vec2(viewWidth, viewHeight);
    bool sky = texture(depthtex1, at).r >= 1.0;
    vec4 sum = vec4(0.0);
    float all = 0.0;
    // The nine starts of program/clouds.glsl together.
    for (int x = -1; x <= 1; x++) for (int y = -1; y <= 1; y++) {
        vec2 there = at + vec2(x, y) * px;
        float w = (texture(depthtex1, there).r >= 1.0) == sky ? 1.0 : 0.001;
        sum += textureLod(colortex4, there, 0.0) * w;
        all += w;
    }
    return sum / all;
}
