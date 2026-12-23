// Soft clouds that the light goes through, drawn by walking along each line of sight. They drift
// as the game's own do. (Whoever includes this has `cameraPosition` and lib/sky.glsl already.)
#define CLOUD_STEPS 24 // [0 12 16 24 40]
uniform sampler2D noisetex;
uniform float cloudTime;
uniform float thunderStrength;
const int noiseTextureResolution = 256;
const float CLOUDS_END = 7000.0;

float cloudNoise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    return textureLod(noisetex, (i + f * f * (3.0 - 2.0 * f) + 0.5) / 256.0, 0.0).r;
}
float cloudNoise(vec3 p) {
    float i = floor(p.y), f = p.y - i;
    vec2 off = vec2(37.0, 17.0);
    return mix(cloudNoise(p.xz + off * i), cloudNoise(p.xz + off * (i + 1.0)), f * f * (3.0 - 2.0 * f));
}

// How far they have drifted, in blocks. The game's count starts over after 3072 (some 85 minutes);
// before it does, they turn into the clouds that come then.
const float DRIFT_END = 3072.0;
float driftOver() { return smoothstep(DRIFT_END - 220.0, DRIFT_END - 4.0, cloudTime); }
vec2 cloudDrift(float over) { return vec2((cloudTime - over * DRIFT_END) * LOOK_CLOUD_SPEED, 0.0); }

float cloudField(vec2 xz) {
    return cloudNoise(xz / 310.0) * 0.42 + cloudNoise(xz / 120.0 + 9.3) * 0.36 + cloudNoise(xz / 47.0 + 41.7) * 0.22;
}

// How much cloud stands over a place: 0 none, 1 a tall one. Rain closes the gaps.
float cloudCover(vec2 xz) {
    float n = cloudField(xz + cloudDrift(0.0)), over = driftOver();
    if (over > 0.0) n = mix(n, cloudField(xz + cloudDrift(1.0)), over);
    float open = 1.0 - mix(LOOK_CLOUD_COVER, 0.86, rainStrength);
    // (The noise is mostly between a quarter and three quarters.)
    return clamp((n - mix(0.12, 0.72, open)) / 0.26, 0.0, 1.0);
}

float cloudDensity(vec3 p, bool fine) {
    float h = (p.y - LOOK_CLOUD_HEIGHT) / LOOK_CLOUD_THICK;
    if (h <= 0.0 || h >= 1.0) return 0.0;
    float cover = cloudCover(p.xz);
    if (cover <= 0.0) return 0.0;
    // Flat below, round above, and the taller the more there is.
    float top = 0.25 + 0.75 * sqrt(cover);
    float d = cover * 1.6 * smoothstep(0.0, 0.10, h) * (1.0 - smoothstep(top * 0.35, top, h));
    p.xz += cloudDrift(step(0.5, driftOver()));
    float puffs = cloudNoise(p / 36.0);
    if (fine) puffs = puffs * 0.38 + cloudNoise(p / 15.0 + 5.1) * 0.30 + cloudNoise(p / 6.3 + 2.7) * 0.20 + cloudNoise(p / 2.6 + 7.9) * 0.12;
    return clamp((d - puffs * mix(1.02, 0.62, rainStrength)) * 2.1, 0.0, 1.0);
}

// The light on them: the sun or the moon, a little after it has left the ground.
vec3 cloudSun(out vec3 to) {
    vec3 sun = mat3(gbufferModelViewInverse) * normalize(sunPosition);
    float h = sun.y + 0.07;
    to = h > 0.0 ? sun : -sun;
    vec3 c = mix(LOOK_SUN_LOW, LOOK_SUN_HIGH, smoothstep(0.02, 0.42, h)) * LOOK_SUN_STRENGTH * smoothstep(0.0, 0.14, h);
    c += LOOK_MOON_COLOR * LOOK_MOON_STRENGTH * 0.9 * smoothstep(0.0, 0.15, -h);
    c = mix(c, luma(c) * vec3(0.90, 0.98, 1.10), rainStrength);
    return c * (1.0 - 0.80 * rainStrength) * (1.0 - 0.5 * thunderStrength);
}

// What there is of clouds along `dir` up to `reach` blocks: their light, and how much of what is
// behind them still shows.
vec4 cloudsAlong(vec3 dir, float reach, float noise) {
    vec4 none = vec4(0.0, 0.0, 0.0, 1.0);
    float low = LOOK_CLOUD_HEIGHT - cameraPosition.y, high = low + LOOK_CLOUD_THICK;
    float y = abs(dir.y) < 1e-4 ? 1e-4 : dir.y;
    float a = low / y, b = high / y;
    float from = max(min(a, b), 0.0), to = min(max(a, b), min(reach, CLOUDS_END));
    if (from >= to) return none;
    vec3 toLight, sun = cloudSun(toLight);
    vec3 above = skyColor(vec3(0.0, 1.0, 0.0)), around = skyColor(normalize(vec3(dir.x, 0.12, dir.z)));
    // (Haze takes the blue out, and a storm the light.)
    vec3 sky = mix(above, around, 0.5);
    sky = mix(sky, vec3(luma(sky)), 0.45 + 0.10 * rainStrength) * (1.0 - 0.25 * thunderStrength);
    // Looking towards the sun their edges shine.
    float c = dot(dir, toLight);
    float lobe = 0.55 + 0.45 * c * c + 1.5 * pow(max(c, 1e-4), 12.0);
    // Long steps through clear air, a third of that inside a cloud.
    float long_ = min(to - from, 1300.0) / float(CLOUD_STEPS), step_ = long_, t = from + long_ * noise;
    float left = 1.0, first = -1.0;
    int clear = 0;
    vec3 light = vec3(0.0);
    for (int i = 0; i < CLOUD_STEPS * 2 && left > 0.03 && t < to; i++) {
        vec3 p = cameraPosition + dir * t;
        float d = cloudDensity(p, t < 1800.0);
        if (d > 0.0) {
            if (step_ == long_) {
                // Back to where it began.
                step_ = long_ / 3.0;
                t = max(t - step_ * 2.0, from);
                clear = 0;
                continue;
            }
            clear = 0;
            if (first < 0.0) first = t;
            float h = (p.y - LOOK_CLOUD_HEIGHT) / LOOK_CLOUD_THICK;
            float shade = 0.0;
            for (int k = 1; k <= 4; k++) shade += cloudDensity(p + toLight * float(k * k) * 3.2, false) * float(2 * k - 1) * 3.2;
            // Light scatters many times in there: the deep parts are dim, not black.
            float lit = max(exp(-shade * 0.085 * LOOK_CLOUD_DENSITY), 0.32 * exp(-shade * 0.018 * LOOK_CLOUD_DENSITY));
            vec3 here = sun * lit * lobe * 0.44 + sky * (0.42 + 0.70 * h + 0.25 * rainStrength) * 0.92;
            float gone = exp(-d * step_ * 0.16 * LOOK_CLOUD_DENSITY);
            light += here * left * (1.0 - gone);
            left *= gone;
        } else if (step_ < long_ && ++clear > 3) {
            step_ = long_;
        }
        t += step_;
    }
    if (first < 0.0) return none;
    // Far ones melt into the sky.
    float far_ = 1.0 - exp(-sq(first / mix(3400.0, 620.0, rainStrength)));
    far_ = max(far_, smoothstep(0.75, 1.0, first / CLOUDS_END));
    left = mix(left, 1.0, far_);
    light *= 1.0 - far_;
    return vec4(light, left);
}

// How much sun gets through to a place in the world.
float cloudShade(vec3 world) {
    #if CLOUD_STEPS == 0
    return 1.0;
    #else
    vec3 toLight = mat3(gbufferModelViewInverse) * normalize(shadowLightPosition);
    float up = LOOK_CLOUD_HEIGHT + LOOK_CLOUD_THICK * 0.3 - world.y;
    if (up <= 0.0) return 1.0;
    float cover = cloudCover(world.xz + toLight.xz / max(toLight.y, 0.15) * up);
    return 1.0 - LOOK_CLOUD_SHADE * smoothstep(0.15, 0.75, cover) * (1.0 - rainStrength);
    #endif
}

// Clouds as water and metal show them: only a layer, but in the right places.
vec3 cloudsMirrored(vec3 c, vec3 dir) {
    #if CLOUD_STEPS > 0
    float up = LOOK_CLOUD_HEIGHT + LOOK_CLOUD_THICK * 0.25 - cameraPosition.y;
    if (up <= 0.0 || dir.y < 0.02) return c;
    float away = up / dir.y;
    float cover = smoothstep(0.12, 0.6, cloudCover(cameraPosition.xz + dir.xz * away)) * exp(-sq(away / 3400.0));
    vec3 toLight, sun = cloudSun(toLight);
    vec3 sky = skyColor(vec3(0.0, 1.0, 0.0));
    c = mix(c, sun * 0.34 + mix(sky, vec3(luma(sky)), 0.45) * 0.9, cover * 0.85);
    #endif
    return c;
}
