// Glow, brightness, the server's colours, and smoother edges.
#include "/lib/common.glsl"
uniform sampler2D colortex0;
uniform float viewWidth;
uniform float viewHeight;
uniform float lookInside;
uniform float screenBrightness;
in vec2 uv;
layout(location = 0) out vec4 color;
const bool colortex0MipmapEnabled = true;

// A coarse copy of the picture without its squares showing (four samples of a B-spline).
vec3 soft(vec2 at, float lod) {
    vec2 size = vec2(viewWidth, viewHeight) / exp2(lod);
    vec2 p = at * size - 0.5, i = floor(p), f = p - i;
    vec2 w0 = f * (f * (-f + 3.0) - 3.0) + 1.0, w1 = f * f * (3.0 * f - 6.0) + 4.0, w3 = f * f * f, w2 = 6.0 - w0 - w1 - w3;
    vec2 a = w0 + w1, b = w2 + w3;
    vec2 pa = (i - 0.5 + w1 / a) / size, pb = (i + 1.5 + w3 / b) / size;
    return (textureLod(colortex0, vec2(pa.x, pa.y), lod).rgb * a.x * a.y + textureLod(colortex0, vec2(pb.x, pa.y), lod).rgb * b.x * a.y
        + textureLod(colortex0, vec2(pa.x, pb.y), lod).rgb * a.x * b.y + textureLod(colortex0, vec2(pb.x, pb.y), lod).rgb * b.x * b.y) / 36.0;
}

vec3 toneMap(vec3 c) {
    // ACES, as Narkowicz fitted it, but gentler on strong colours.
    c *= 0.72;
    vec3 each = c * (2.51 * c + 0.03) / (c * (2.43 * c + 0.59) + 0.14);
    float l = luma(c), tl = l * (2.51 * l + 0.03) / (l * (2.43 * l + 0.59) + 0.14);
    return clamp(mix(c * tl / max(l, 1e-4), each, 0.65), 0.0, 1.0);
}

vec3 shown(vec2 at) {
    vec3 c = textureLod(colortex0, at, 0.0).rgb;
    // Eyes get used to the dark, but not all the way.
    c *= EXPOSURE * LOOK_EXPOSURE * mix(1.55, 1.0, lookInside) * (0.85 + 0.3 * screenBrightness);
    return toScreen(toneMap(c));
}

void main() {
    vec2 px = 1.0 / vec2(viewWidth, viewHeight);
    vec3 m = shown(uv);
    // Edges: blend along them (after Lottes' FXAA).
    float lm = luma(m), nw = luma(shown(uv + vec2(-1, -1) * px)), ne = luma(shown(uv + vec2(1, -1) * px));
    float sw = luma(shown(uv + vec2(-1, 1) * px)), se = luma(shown(uv + vec2(1, 1) * px));
    float lo = min(lm, min(min(nw, ne), min(sw, se))), hi = max(lm, max(max(nw, ne), max(sw, se)));
    if (hi - lo > max(0.05, hi * 0.12)) {
        vec2 d = vec2(-(nw + ne) + (sw + se), (nw + sw) - (ne + se));
        d = clamp(d / (min(abs(d.x), abs(d.y)) + max((nw + ne + sw + se) * 0.03, 0.008)), -6.0, 6.0) * px;
        vec3 a = 0.5 * (shown(uv - d / 6.0) + shown(uv + d / 6.0));
        vec3 b = a * 0.5 + 0.25 * (shown(uv - d * 0.5) + shown(uv + d * 0.5));
        float lb = luma(b);
        m = lb < lo || lb > hi ? a : b;
    }
    #if BLOOM == 1
    vec3 glow = soft(uv, 3.0) * 0.30 + soft(uv, 4.0) * 0.28 + soft(uv, 5.0) * 0.22 + soft(uv, 6.0) * 0.20;
    glow = glow * LOOK_BLOOM * smoothstep(0.5, 2.4, luma(glow));
    m = 1.0 - (1.0 - m) * (1.0 - clamp(toScreen(toneMap(glow)), 0.0, 0.85) * 0.6);
    #endif
    // The server's colours.
    #ifdef NETHER
    // (Red rock in warm light: a screen can show no more red than this, so everything would be one colour.)
    m = mix(vec3(luma(m)), m, LOOK_SATURATION * 0.72);
    #else
    m = mix(vec3(luma(m)), m, LOOK_SATURATION);
    #endif
    m = clamp((m - 0.45) * LOOK_CONTRAST + 0.45, 0.0, 1.0) * LOOK_TINT;
    m += (dither(gl_FragCoord.xy) - 0.5) / 255.0;
    color = vec4(m, 1.0);
}
