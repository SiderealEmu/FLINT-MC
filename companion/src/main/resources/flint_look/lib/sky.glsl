// The sky and the light that comes from it, from the server's colours for noon, dusk and night.
uniform vec3 sunPosition;
uniform vec3 shadowLightPosition;
uniform mat4 gbufferModelViewInverse;
uniform float rainStrength;
uniform float lookHeat; // the biome, slowly (shaders.properties)
uniform float lookRain;

// How high the sun is: 1 straight above, 0 on the horizon, below 0 at night.
float sunHeight() { return (mat3(gbufferModelViewInverse) * normalize(sunPosition)).y; }
float dayPart(float h) { return smoothstep(-0.08, 0.30, h); }
float duskPart(float h) { return exp(-sq((h - 0.02) / 0.17)); }

// Hot dry land has dusty air, wet land mist: read from the biome, so plugins' biomes have it too.
float dryness() { return smoothstep(1.0, 1.8, lookHeat) * (1.0 - smoothstep(0.1, 0.5, lookRain)); }
float dampness() { return smoothstep(0.75, 0.95, lookRain) * smoothstep(0.4, 0.8, lookHeat); }

vec3 sunColor() {
    float h = sunHeight();
    vec3 c = mix(LOOK_SUN_LOW, LOOK_SUN_HIGH, smoothstep(0.0, 0.45, h)) * LOOK_SUN_STRENGTH * smoothstep(-0.02, 0.12, h);
    vec3 m = LOOK_MOON_COLOR * LOOK_MOON_STRENGTH * smoothstep(0.02, 0.15, -h);
    return (c + m) * (1.0 - 0.88 * rainStrength);
}

// The sky without the sun's disc. `dir` is in the world's directions.
vec3 skyColor(vec3 dir) {
    vec3 sun = mat3(gbufferModelViewInverse) * normalize(sunPosition);
    float h = sun.y, day = dayPart(h), dusk = duskPart(h);
    float up = max(dir.y, 0.0);
    float toZenith = 1.0 - exp(-up * 3.4);
    vec3 horizon = mix(LOOK_NIGHT_HORIZON, LOOK_DAY_HORIZON, day);
    vec3 zenith = mix(LOOK_NIGHT_ZENITH, LOOK_DAY_ZENITH, day);
    // The glow of a low sun lies on the side it is on.
    float side = 0.5 + 0.5 * dot(normalize(dir.xz + 1e-4), normalize(sun.xz + 1e-4));
    horizon = mix(horizon, LOOK_DUSK_HORIZON * (0.35 + 0.95 * side * side), dusk * (0.55 + 0.45 * side));
    zenith = mix(zenith, LOOK_DUSK_ZENITH, dusk * 0.8);
    vec3 c = mix(horizon, zenith, toZenith);
    // Dust and droplets scatter the sun's light forward.
    float toward = max(dot(dir, sun), 0.0);
    float mie = pow(toward, 8.0) * 0.18 + pow(toward, 90.0) * 0.55;
    c += mix(LOOK_SUN_LOW, LOOK_SUN_HIGH, smoothstep(0.0, 0.5, h)) * mie * LOOK_GLARE * smoothstep(-0.12, 0.05, h) * (1.0 + 1.5 * dusk);
    c += LOOK_MOON_COLOR * pow(max(-dot(dir, sun), 1e-4), 40.0) * 0.04 * (1.0 - day);
    c = mix(c, LOOK_DUST_COLOR * luma(c) * 1.3, 0.55 * dryness() * exp(-up * 5.0));
    vec3 grey = vec3(luma(c)) * vec3(0.92, 0.97, 1.05) * mix(0.9, 0.55, day);
    return mix(c, grey, rainStrength * 0.9);
}

// What the whole sky gives a surface that looks along `n`.
vec3 skyAmbient(vec3 n) {
    vec3 above = skyColor(normalize(vec3(0.3, 1.0, 0.2)));
    vec3 around = skyColor(normalize(vec3(n.x + 0.01, 0.25, n.z + 0.01)));
    vec3 below = around * vec3(0.32, 0.30, 0.24);
    vec3 c = n.y > 0.0 ? mix(around, above, n.y) : mix(around, below, -n.y);
    // Clouds, haze and the ground take some of the blue out of what arrives.
    c = mix(c, vec3(luma(c)) * vec3(1.06, 1.0, 0.92), 0.42);
    return c * LOOK_AMBIENT;
}
