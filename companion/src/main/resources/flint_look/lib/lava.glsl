// Lava: plates of dark crust drift on it, and it glows brightest in the cracks between them. All of it goes by
// the place in the world, in the squares of the game's pictures, so no block looks like the next one.

struct Lava {
    vec3 color; // as on a screen
    float glow;
    vec3 slope; // of the plates' edges, in the world
};

// The nearest of the plates around `p`: the way from its middle (xy), how far its edge is (z), and a number of its own (w).
vec4 plate(vec2 p, float t) {
    vec2 cell = floor(p), in_ = p - cell, way = vec2(0.0);
    float first = 9.0, second = 9.0, own = 0.0;
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
        vec2 next = vec2(x, y);
        float seed = hash12(cell + next);
        vec2 at = next + 0.5 + 0.36 * sin(vec2(seed * 41.0, seed * 73.0) + t * (0.25 + 0.3 * seed)) - in_;
        float d = dot(at, at);
        if (d < first) { second = first; first = d; way = -at; own = seed; }
        else second = min(second, d);
    }
    return vec4(way, sqrt(second) - sqrt(first), own);
}

// `at`: where in the world, `n`: which way the block's face looks, `picture`: the game's own colour there, `away`: how
// far off it is (plates too small to see would flicker).
Lava lavaAt(vec3 at, vec3 n, vec3 picture, float away, float t) {
    bool falls = abs(n.y) < 0.4;
    vec2 p = falls ? vec2(dot(at, normalize(vec3(-n.z, 0.0, n.x) + 1e-5)), at.y * 0.45 + t * 0.35) : at.xz + vec2(0.05, 0.03) * t;
    p = (floor(p * 16.0) + 0.5) / 16.0;
    // Plates are never round.
    vec2 q = p * (falls ? 0.8 : 0.42);
    q += (vec2(valueNoise(p * 0.9 + 7.0), valueNoise(p * 0.9 + 31.0)) - 0.5) * 0.7 + (vec2(valueNoise(p * 2.7), valueNoise(p * 2.7 + 11.0)) - 0.5) * 0.22;
    vec4 it = plate(q, t);
    // Some places are too hot for a crust, and they wander. What falls hardly has any.
    float hot = smoothstep(0.35, 0.75, valueNoise(p * 0.11 + vec2(t * 0.012, 3.0)) + (falls ? 0.12 : -0.08));
    float crust = smoothstep(0.04, 0.34, it.z) * (0.55 + 0.45 * it.w) * (1.0 - 0.6 * hot) * LOOK_LAVA_CRUST;
    // The game's picture goes on in it: its bright spots are hotter.
    float bright = clamp((luma(picture) - 0.28) * 2.2, 0.0, 1.0);
    float heat = clamp(1.0 - crust * 1.05 + (bright - 0.35) * 0.45, 0.0, 1.0);
    Lava l;
    l.color = mix(vec3(0.24, 0.09, 0.07), vec3(0.86, 0.25, 0.05), smoothstep(0.05, 0.5, heat));
    l.color = mix(l.color, vec3(1.0, 0.52, 0.12), smoothstep(0.6, 1.1, heat));
    l.glow = 0.04 + 0.4 * smoothstep(0.1, 1.0, heat);
    float far = 0.85 * smoothstep(60.0, 280.0, away);
    l.color = mix(l.color, vec3(0.86, 0.33, 0.08), far);
    l.glow = mix(l.glow, 0.24, far) * LOOK_LAVA_GLOW;
    float edge = smoothstep(0.0, 0.2, it.z) * (1.0 - smoothstep(0.2, 0.45, it.z)) * crust * (1.0 - far);
    vec2 off = normalize(it.xy + 1e-4) * edge * 0.55;
    l.slope = falls ? vec3(-n.z * off.x, off.y, n.x * off.x) : vec3(off.x, 0.0, off.y);
    return l;
}
