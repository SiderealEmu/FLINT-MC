// The pictures of a surface: `_n` and `_s` next to its own, as the labPBR 1.3 rules have them.
uniform sampler2D gtexture;
uniform sampler2D normals;
uniform sampler2D specular;

/* The G-buffer:
 * colortex0  the picture (gbuffers), then the lit scene
 * colortex1  direction of the surface (rg), light of the sky and of blocks (ba)
 * colortex2  smoothness, reflectance (labPBR), glow, kind / 16; of water the biome's colour, kind / 16
 */
struct Look {
    vec3 normal;
    float shade;
    vec4 material;
};

Look surface(vec2 uv, mat3 tangents, int kind, vec3 albedo) {
    Look l;
    vec4 n = texture(normals, uv);
    vec2 slope = n.xy * 2.0 - 1.0;
    // (Without a picture of its own the game may give nothing at all.)
    if (n.x + n.y < 0.01) { slope = vec2(0.0); n.z = 1.0; }
    slope *= LOOK_RELIEF;
    l.normal = normalize(tangents * vec3(slope, sqrt(max(1.0 - dot(slope, slope), 0.05))));
    l.shade = mix(1.0, n.z, 0.6);
    vec4 s = texture(specular, uv);
    float glow = s.a > 0.995 ? 0.0 : s.a;
    float bright = max(albedo.r, max(albedo.g, albedo.b));
    if (glow == 0.0 && kind == KIND_LIGHT) glow = smoothstep(0.55, 0.95, bright);
    if (kind == KIND_LAVA) glow = 0.35 + 0.65 * bright;
    if (kind == KIND_PLANT) s.r = 0.0;
    if (kind >= KIND_METAL && s.r == 0.0) {
        // Bright parts of the picture are worn smooth, dark ones are joints and scratches.
        float worn = smoothstep(0.05, 0.55, bright) - 0.5;
        if (kind == KIND_METAL) s.rg = vec2(0.74 + 0.14 * worn, 1.0);
        if (kind == KIND_STONE) s.rg = vec2(0.80 + 0.16 * worn, 0.16);
        if (kind == KIND_GEM) s.rg = vec2(0.82 + 0.12 * worn, 0.24);
        if (kind == KIND_GLAZE) s.rg = vec2(0.90, 0.14);
    }
    l.material = vec4(s.r, s.g, glow, (float(kind) + 0.5) / 16.0);
    return l;
}
