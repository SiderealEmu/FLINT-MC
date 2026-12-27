// What every program shares: the player's choices, the server's look (lib/look.glsl, which the
// mod writes from what the server sends) and small helpers. Light is linear; pictures are not.
#include "/lib/look.glsl"

#define SHADOW_QUALITY 2 // [0 1 2 3]
#define SHAFT_STEPS 10 // [0 6 10 16 24]
#define REFLECTION_STEPS 20 // [0 12 20 32]
#define BLOOM 1 // [0 1]
#define WAVING 1 // [0 1]
#define EXPOSURE 1.0 // [0.6 0.7 0.8 0.9 1.0 1.1 1.2 1.3 1.4 1.6]

const float PI = 3.14159265;

// Kinds of things, as block.properties numbers them and the G-buffer keeps them (divided by 16).
#define KIND_PLAIN 0
#define KIND_LEAVES 1
#define KIND_PLANT 2
#define KIND_LIGHT 3
#define KIND_LAVA 4
#define KIND_WATER 5
#define KIND_HAND 6
#define KIND_CREATURE 7
// What a block is made of, for the game's own pictures, which say nothing about it.
#define KIND_METAL 8
#define KIND_STONE 9 // polished
#define KIND_GEM 10
#define KIND_GLAZE 11 // ice, obsidian, glazed clay

// (Two more in block.properties alone, both KIND_PLANT: the upper halves of plants two blocks high, which
// go on from where the lower ones have swayed to, and sugar cane, which stands still.)
#define UPPER_HALF 12
#define STIFF_PLANT 13

float sq(float x) { return x * x; }
float luma(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }
vec3 toLinear(vec3 c) { return pow(max(c, 1e-4), vec3(2.2)); }
vec3 toScreen(vec3 c) { return pow(max(c, 1e-4), vec3(1.0 / 2.2)); }

// A direction in two numbers (octahedron).
vec2 packNormal(vec3 n) {
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    vec2 p = n.z >= 0.0 ? n.xy : (1.0 - abs(n.yx)) * vec2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
    return p * 0.5 + 0.5;
}
vec3 unpackNormal(vec2 e) {
    e = e * 2.0 - 1.0;
    vec3 n = vec3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = clamp(-n.z, 0.0, 1.0);
    n.x += n.x >= 0.0 ? -t : t;
    n.y += n.y >= 0.0 ? -t : t;
    return normalize(n);
}

// Noise that is even over the screen (Jimenez) and value noise in the world.
float dither(vec2 p) { return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715)))); }
float hash12(vec2 p) {
    vec3 q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
float valueNoise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash12(i), hash12(i + vec2(1, 0)), f.x), mix(hash12(i + vec2(0, 1)), hash12(i + vec2(1, 1)), f.x), f.y);
}

// The light map the game gives (0 to 1), as light: it falls off with the distance. The first part
// is what carries faint light: it stands out from the dark as much as in the game itself, so magma
// (3 of 15), amethyst or a far torch still light what is around them.
float blockLight(float l) { l = max(l, 1e-4); return l * 0.5 + pow(l, 4.0) * 0.7 + pow(l, 10.0) * 1.15; }
float skyLight(float l) { return l * l * (0.35 + 0.65 * l); }
