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
