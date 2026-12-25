// The colour of water is its biome's. The look's own (LOOK_WATER_COLOR, LOOK_WATER_TAKES) is that of
// the temperate ocean, whose biome has this colour; the others differ from it as their biomes do.
#define WATER_USUAL toLinear(vec3(0.2196, 0.5686, 0.8353))
vec3 waterColor(vec3 biome) { return LOOK_WATER_COLOR * biome / WATER_USUAL; }
// What a block of it takes of the light: most of what the water has least of, but in all as much as
// everywhere. How murky it is, is another matter.
vec3 waterTakes(vec3 biome) {
    vec3 takes = LOOK_WATER_TAKES * sqrt(WATER_USUAL / max(biome, vec3(0.01)));
    return takes * luma(LOOK_WATER_TAKES) / max(luma(takes), 1e-5);
}
// How murky water is, seen from above: a surface only knows its biome's colour, so it goes by that.
// Dark water that is as green as blue is full of something (swamps, kelp, cold seas).
float waterMurk(vec3 biome) {
    vec3 seen = pow(biome, vec3(1.0 / 2.2));
    float m = smoothstep(0.72, 1.15, seen.g / max(seen.b, 0.01)) * (1.0 - smoothstep(0.2, 0.5, luma(biome)));
    return 1.0 + 4.0 * m * m;
}
// The light that makes water shine in its colour. A blue sky would make every water blue, so little of
// the light's own colour is left in it.
vec3 waterLight(vec3 light) { return mix(vec3(luma(light) * 1.5), light, 0.25); }
// The biome's colour for eyes under water, from its fog there: only the hue, as the game makes that fog
// brighter and darker. The game's own biomes mostly have a dark violet that is meant for nothing in
// particular: there the water is the usual.
vec3 waterAround(vec3 fog) {
    vec3 hue = toLinear(max(fog, vec3(0.0))) + 1e-5;
    float said = smoothstep(0.08, 0.25, hue.g / hue.b);
    return mix(WATER_USUAL, hue * luma(WATER_USUAL) / luma(hue), said);
}
// Waves: a few layers of noise that move over each other.
float waveHeight(vec2 p, float t) {
    float h = 0.0, strong = 0.5;
    vec2 go = vec2(0.8, 0.6);
    for (int i = 0; i < 5; i++) {
        h += valueNoise(p * vec2(1.0, 0.75) + go * t) * strong;
        p = mat2(1.5, 1.1, -1.1, 1.5) * p;
        go = mat2(0.3, 0.95, -0.95, 0.3) * go * 1.15;
        strong *= 0.48;
    }
    return h;
}
vec3 waterNormal(vec2 p, float t, float away) {
    p *= 0.9; t *= LOOK_WAVE_SPEED;
    float e = 0.04 + away * 0.002;
    float h = waveHeight(p, t);
    vec2 d = vec2(waveHeight(p + vec2(e, 0), t) - h, waveHeight(p + vec2(0, e), t) - h) / e;
    return normalize(vec3(-d.x * LOOK_WAVE_HEIGHT, 1.0, -d.y * LOOK_WAVE_HEIGHT));
}
// Light that waves gather on the ground below. It comes in from the side the sun is on, so it
// is followed back up to one height; straight down, it would run down walls in stripes.
float caustics(vec3 at, vec3 toSun, float t) {
    vec2 p = at.xz - toSun.xz / max(toSun.y, 0.25) * at.y;
    float a = waveHeight(p * 1.9, t * 0.9), b = waveHeight(p * 1.9 + 3.7, -t * 0.8);
    float c = max(1.0 - abs(a - b) * 2.4, 0.0);
    return c * c * c * c;
}
