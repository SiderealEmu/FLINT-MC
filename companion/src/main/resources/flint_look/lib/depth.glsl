// Where things on the screen are. Land from afar (the mod Distant Horizons) has a depth and a
// projection of its own: where the game itself shows nothing, that counts.
uniform sampler2D depthtex0;
uniform sampler2D depthtex1;
uniform mat4 gbufferProjectionInverse;
#ifdef DISTANT_HORIZONS
uniform sampler2D dhDepthTex0;
uniform sampler2D dhDepthTex1;
uniform mat4 dhProjectionInverse;
#endif

vec3 unproject(mat4 back, vec2 at, float depth) {
    vec4 v = back * vec4(vec3(at, depth) * 2.0 - 1.0, 1.0);
    return v.xyz / v.w;
}
vec3 viewAt(vec2 at, float depth) { return unproject(gbufferProjectionInverse, at, depth); }

// The place (seen from the camera) and 1, or 0 where there is only sky; 2 for land from afar.
vec4 placed(vec2 at, float depth, float farDepth) {
    #ifdef DISTANT_HORIZONS
    if (depth >= 1.0 && farDepth < 1.0) return vec4(unproject(dhProjectionInverse, at, farDepth), 2.0);
    #endif
    return vec4(viewAt(at, depth), depth < 1.0 ? 1.0 : 0.0);
}
#ifdef DISTANT_HORIZONS
vec4 inFront(vec2 at) { return placed(at, texture(depthtex0, at).r, texture(dhDepthTex0, at).r); }
vec4 behindClear(vec2 at) { return placed(at, texture(depthtex1, at).r, texture(dhDepthTex1, at).r); }
#else
vec4 inFront(vec2 at) { return placed(at, texture(depthtex0, at).r, 1.0); }
vec4 behindClear(vec2 at) { return placed(at, texture(depthtex1, at).r, 1.0); }
#endif
