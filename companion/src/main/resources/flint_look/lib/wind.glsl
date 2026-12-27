// How far leaves and plants stand off their place in the wind, in blocks. Rain and thunder are
// those the server gives this player, so there is more of it near a storm.
uniform float frameTimeCounter;
uniform float rainStrength;
uniform float thunderStrength;

// How much of it a corner of a plant goes along with. `upper` corners do so more, and roots stay put.
float looseness(int block, bool upper) {
    if (block == KIND_LEAVES) return 1.0;
    return block == STIFF_PLANT ? 0.0 : float(upper) + float(block == UPPER_HALF);
}

vec3 windSway(vec3 at, int kind, float loose, float sky) {
    float storm = clamp(rainStrength * 0.45 + thunderStrength * 0.55, 0.0, 1.0);
    float t = frameTimeCounter;
    // Gusts wander over the land, faster ones in a storm. (The time runs at one speed: were it
    // multiplied by the storm, all would jump as it comes up.)
    float gust = mix(valueNoise(at.xz * 0.06 - t * 0.35), valueNoise(at.xz * 0.05 - t * 1.3), storm);
    vec3 slow = vec3(sin(t * 1.7 + at.x * 1.1 + at.z * 0.7 + at.y), 0.5 * sin(t * 1.3 + at.x * 0.9 - at.z * 1.2), cos(t * 1.4 + at.z * 1.3 + at.y * 0.5));
    vec3 fast = vec3(sin(t * 7.3 + at.x * 1.9 + at.y * 1.4), 0.6 * sin(t * 8.9 + at.z * 1.7 + at.x), cos(t * 6.1 + at.z * 1.6 - at.y * 1.1));
    vec3 to = slow * mix(0.030, 0.035, storm) * (0.5 + gust) + storm * (fast * 0.035 * (0.3 + gust) + vec3(0.09, 0.0, 0.05) * gust);
    if (kind == KIND_PLANT) to.y = 0.0;
    return to * loose * smoothstep(0.2, 0.9, sky);
}
