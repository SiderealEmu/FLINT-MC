// How a surface takes light: diffuse and a GGX highlight.
struct Surface {
    vec3 albedo;
    vec3 normal;
    float rough;
    vec3 f0;
    float metal;
    float glow;
    float through; // how much light comes through it (leaves)
};

vec3 fresnel(vec3 f0, float c) { return f0 + (1.0 - f0) * pow(clamp(1.0 - c, 1e-4, 1.0), 5.0); }

vec3 directLight(Surface s, vec3 toEye, vec3 toSun) {
    float nl = dot(s.normal, toSun);
    float lit = max(nl, 0.0);
    vec3 h = normalize(toEye + toSun);
    float a2 = sq(max(sq(s.rough), 0.004));
    float nh = max(dot(s.normal, h), 0.0), nv = max(dot(s.normal, toEye), 1e-3);
    float d = a2 / (PI * sq(nh * nh * (a2 - 1.0) + 1.0));
    float k = sq(s.rough + 1.0) / 8.0;
    float g = 1.0 / ((nv * (1.0 - k) + k) * (lit * (1.0 - k) + k) * 4.0);
    vec3 f = fresnel(s.f0, max(dot(h, toEye), 0.0));
    vec3 diffuse = s.albedo * (1.0 - 0.6 * s.metal); // (game metal keeps a part of its own colour)
    vec3 c = (diffuse * (1.0 - f) + min(d * g, 12.0) * f) * lit;
    // Leaves and grass glow when the sun is behind them.
    float behind = pow(max(dot(-toEye, toSun), 1e-4), 6.0);
    c += diffuse * s.through * (0.45 * max(-nl, 0.0) + 0.18 + 1.1 * behind);
    return c;
}
