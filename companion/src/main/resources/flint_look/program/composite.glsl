// What one sees through water, what shiny things mirror, mist, and shafts of light in it.
#include "/lib/common.glsl"
#include "/lib/sky.glsl"
#include "/lib/shadow.glsl"
#include "/lib/light.glsl"
#include "/lib/water.glsl"
#include "/lib/depth.glsl"
uniform sampler2D colortex0;
uniform sampler2D colortex1;
uniform sampler2D colortex2;
uniform sampler2D colortex3;
uniform mat4 gbufferProjection;
uniform mat4 gbufferModelView;
uniform vec3 cameraPosition;
uniform float far;
#ifdef DISTANT_HORIZONS
uniform int dhRenderDistance;
#endif
uniform float lookInside;
uniform float blindness;
uniform float darknessFactor;
uniform int isEyeInWater;
uniform float frameTimeCounter;
uniform float nightVision;
uniform vec3 fogColor;
uniform float fogStart;
in vec2 uv;
/* RENDERTARGETS: 0 */
layout(location = 0) out vec4 color;

vec3 screenOf(vec3 view) {
    vec4 c = gbufferProjection * vec4(view, 1.0);
    return c.xyz / c.w * 0.5 + 0.5;
}

// The light that is left after some blocks of water.
vec3 throughWater(vec3 biome, float blocks) { return exp(-waterTakes(biome) * max(blocks, 0.0)); }

// How murky the water is around the eyes: more with the depth, as on Bedrock (Daybreak's pack), and
// less for who sees in the dark. (Iris counts a conduit's power as that, which diving gear gives.)
// How far one sees there is the biome's: 96 blocks, unless it says otherwise. Its fog begins a twelfth of
// that behind the eyes, as the game's own does (its end the game moves, for eyes new to the water).
float biomeMurk() { return fogStart < -0.5 ? clamp(-8.0 / fogStart, 0.6, 8.0) : 1.0; }
float murk() {
    #ifdef HAS_SUN
    float deep = clamp((55.0 - cameraPosition.y) / 55.0, 0.0, 1.0);
    #else
    float deep = 0.0;
    #endif
    float gear = clamp(nightVision, 0.0, 1.0);
    float biome = biomeMurk();
    return mix(biome, min(biome, 1.6), gear) * (1.0 + 1.5 * LOOK_WATER_DEEP * deep) * mix(1.0, 0.3, gear);
}

// Mist lies in low places and gathers far away.
float mist(vec3 player, float length_) {
    float low = clamp((LOOK_MIST_TOP - cameraPosition.y - player.y * 0.5) / 48.0, 0.0, 1.0);
    float thick = LOOK_MIST * (0.35 + 1.4 * low) * (1.0 + 2.2 * dampness() + 0.9 * dryness() + 4.0 * rainStrength + 1.2 * duskPart(sunHeight()));
    return 1.0 - exp(-length_ * thick);
}

vec3 mirrored(vec3 view, vec3 dir, vec3 n, float rough, float sky, float noise) {
    #ifdef HAS_SUN
    vec3 back = skyColor(normalize(vec3(dir.x, abs(dir.y) + 0.02, dir.z))) * skyLight(sky);
    // Below the horizon there is ground, not sky.
    back *= mix(0.6, 1.0, smoothstep(-0.25, 0.1, dir.y));
    #else
    vec3 back = AIR_COLOR;
    #endif
    #if REFLECTION_STEPS > 0
    if (rough < 0.35) {
        vec3 go = mat3(gbufferModelView) * dir;
        float size = 0.12 + -view.z * 0.02;
        vec3 at = view + go * size * (0.5 + noise);
        for (int i = 0; i < REFLECTION_STEPS; i++) {
            vec3 s = screenOf(at);
            if (s.x < 0.0 || s.x > 1.0 || s.y < 0.0 || s.y > 1.0 || at.z > -0.05) break;
            float there = behindClear(s.xy).z;
            float gap = there - at.z;
            if (gap > 0.0 && gap < size * 2.5 + 0.2) {
                // Closer to where it hits.
                for (int k = 0; k < 4; k++) {
                    size *= 0.5;
                    at += go * (behindClear(s.xy).z > at.z ? -size : size);
                    s = screenOf(at);
                }
                vec2 edge = smoothstep(vec2(0.0), vec2(0.08), s.xy) * smoothstep(vec2(0.0), vec2(0.08), 1.0 - s.xy);
                return mix(back, textureLod(colortex0, s.xy, rough * 8.0).rgb, edge.x * edge.y * (1.0 - smoothstep(0.2, 0.35, rough)));
            }
            size *= 1.28;
            at += go * size;
        }
    }
    #endif
    return back;
}

const bool colortex0MipmapEnabled = true;

void main() {
    vec4 front = inFront(uv), behind = behindClear(uv);
    bool there = front.w > 0.0;
    vec4 facing = texture(colortex1, uv), material = texture(colortex2, uv);
    int kind = int(material.a * 16.0);
    bool water = kind == KIND_WATER && there;
    vec3 biome = toLinear(material.rgb);
    // (Water is as smooth as can be, and mirrors little of what is straight ahead.)
    if (kind == KIND_WATER) material.rgb = vec3(1.0, 0.02, 0.0);
    vec3 view = front.xyz;
    vec3 dir = mat3(gbufferModelViewInverse) * normalize(view);
    vec3 player = (gbufferModelViewInverse * vec4(view, 1.0)).xyz;
    vec3 n = unpackNormal(facing.xy);
    float noise = dither(gl_FragCoord.xy);
    vec3 c = texture(colortex0, uv).rgb;

    // How the ground behind lies. (Out here, as beside the water's edge nothing inside would be known of the
    // pixel next to it, and that leaves black dots.)
    vec3 floor_ = mat3(gbufferModelViewInverse) * behind.xyz;
    vec3 lies = normalize(cross(dFdx(floor_), dFdy(floor_)) + 1e-6);

    if (water) {
        // Waves bend what is seen through them.
        vec2 bent = uv + (mat3(gbufferModelView) * vec3(n.x, 0.0, n.z)).xy * 0.05 / (1.0 + -view.z * 0.12);
        vec3 deep = behindClear(bent).xyz;
        if (deep.z > view.z || int(texture(colortex2, bent).a * 16.0) != KIND_WATER) { bent = uv; deep = behind.xyz; }
        c = texture(colortex0, bent).rgb;
        if (isEyeInWater == 0) {
            float blocks = length(deep - view);
            #ifdef HAS_SUN
            vec3 lit = skyColor(vec3(0, 1, 0)) * 0.55 + sunColor() * 0.09;
            vec3 ground = (gbufferModelViewInverse * vec4(deep, 1.0)).xyz + cameraPosition;
            vec3 toLight = mat3(gbufferModelViewInverse) * normalize(shadowLightPosition);
            // (Walls get less of it than the ground.)
            float flat_ = abs(lies.y);
            c *= mix(1.0, 0.75 + 0.85 * caustics(ground, toLight, frameTimeCounter), mix(0.3, 1.0, flat_) * smoothstep(0.1, 0.8, blocks) * smoothstep(0.6, 0.95, facing.z) * (1.0 - smoothstep(16.0, 48.0, length(view))));
            #else
            vec3 lit = AIR_COLOR;
            #endif
            vec3 left = throughWater(biome, blocks * waterMurk(biome));
            c = c * left + waterColor(biome) * waterLight(lit) * 3.0 * skyLight(max(facing.z, 0.05)) * (1.0 - left);
        }
    }
    if (there && kind != KIND_HAND) {
        float smooth_ = material.r, rough = sq(1.0 - smooth_);
        bool metal = material.g * 255.0 > 229.5;
        #ifdef HAS_SUN
        // Rain leaves puddles on open ground.
        if (rainStrength > 0.0 && n.y > 0.7 && !water && !metal && kind != KIND_LEAVES && kind != KIND_PLANT) {
            float wet = rainStrength * smoothstep(0.9, 0.97, facing.z) * (1.0 - smoothstep(0.9, 1.0, lookHeat) * smoothstep(0.1, 0.0, lookRain));
            float puddle = smoothstep(0.42, 0.62, valueNoise((player.xz + cameraPosition.xz) * 0.35));
            smooth_ = max(smooth_, wet * mix(0.45, 0.95, puddle));
            rough = sq(1.0 - smooth_);
            n = normalize(mix(n, vec3(0, 1, 0), wet * puddle));
            material.g = max(material.g, 0.12 * wet * puddle);
        }
        #endif
        if (smooth_ > 0.25 || metal) {
            vec3 f0 = metal ? texture(colortex3, uv).rgb : vec3(max(material.g, 0.02));
            float grazing = clamp(dot(n, -dir), 0.0, 0.9999);
            vec3 f = f0 + (max(vec3(1.0 - rough), f0) - f0) * pow(1.0 - grazing, 5.0);
            vec3 to = reflect(dir, n);
            if (isEyeInWater == 1 && water) f = vec3(1.0 - smoothstep(0.55, 0.75, grazing));
            vec3 m = mirrored(view, to, n, rough, facing.z, noise);
            // A blue sky would turn gold green.
            if (metal) m = mix(vec3(luma(m)), m, 0.15);
            #ifdef HAS_SUN
            if (water) {
                // The sun on the waves.
                vec3 toSun = mat3(gbufferModelViewInverse) * normalize(shadowLightPosition);
                float glint = pow(max(dot(to, toSun), 1e-4), 900.0) * 60.0;
                m += sunColor() * glint * sunShadow(player, vec3(0, 1, 0), 1.0, noise);
            }
            #endif
            c = metal ? c + m * f * (0.5 + 0.8 * smooth_) : mix(c, m, f * (water ? 1.0 : smooth_));
        }
    }

    float away = length(view);
    if (isEyeInWater == 1) {
        vec3 around = waterAround(fogColor);
        // (At the end of what is loaded, or where there is nothing, there is only water: no sky shines in.)
        vec3 left = there ? throughWater(around, min(away, 96.0) * murk()) * (1.0 - smoothstep(0.6, 1.0, length(player.xz) / far)) : vec3(0.0);
        #ifdef HAS_SUN
        vec3 lit = (skyColor(vec3(0, 1, 0)) * 0.5 + sunColor() * 0.10) * max(lookInside, 0.05);
        #else
        vec3 lit = AIR_COLOR;
        #endif
        c = c * left + waterColor(around) * waterLight(lit) * 4.5 / sqrt(max(biomeMurk(), 1.0)) * (1.0 - left);
    } else if (isEyeInWater == 2) {
        c = mix(c, vec3(1.6, 0.35, 0.04), 1.0 - exp(-away * 1.6));
    } else if (isEyeInWater == 3) {
        c = mix(c, vec3(0.7, 0.78, 0.9), 1.0 - exp(-away * 0.9));
    } else {
        #ifdef HAS_SUN
        vec3 air = skyColor(normalize(vec3(dir.x, max(dir.y, 0.02), dir.z)));
        float outside = max(lookInside, there ? facing.z : 0.0);
        if (there) {
            #ifdef DISTANT_HORIZONS
            // Mist that hides the edge of a small world would hide all of a large one.
            float m = mist(player, away > far ? far + (away - far) * 0.12 : away) * outside;
            // (The mod may look farther than the server has land for.)
            float edge = LOOK_FAR_REACH > 0.0 ? clamp(LOOK_FAR_REACH, far, max(far, float(dhRenderDistance))) : float(dhRenderDistance);
            #else
            float m = mist(player, away) * outside;
            float edge = far;
            #endif
            // The edge of what is loaded melts into the sky.
            m = max(m, smoothstep(0.80, 1.0, length(player.xz) / edge) * outside);
            c = mix(c, air, clamp(m, 0.0, 1.0));
        }
        #if SHAFT_STEPS > 0
        // Shafts: how much of the way the sun shines on the air.
        vec3 toSun = mat3(gbufferModelViewInverse) * normalize(shadowLightPosition);
        float reach = min(away, shadowDistance * 0.85), sum = 0.0;
        for (int i = 0; i < SHAFT_STEPS; i++) {
            float t = (float(i) + noise) / float(SHAFT_STEPS);
            vec3 p = dir * reach * t * t;
            vec3 s = shadowScreen(shadowClip(p));
            sum += step(s.z, texture(shadowtex1, s.xy).r + 0.0002) * t * 2.0;
        }
        float lobe = 0.12 + 0.9 * pow(max(dot(dir, toSun), 1e-4), 5.0);
        c += sunColor() * sum / float(SHAFT_STEPS) * lobe * (1.0 - exp(-reach * LOOK_SHAFTS * (1.0 + 2.0 * dampness() + 1.5 * duskPart(sunHeight())))) * 0.35;
        #endif
        #else
        c = mix(c, AIR_COLOR, 1.0 - exp(-away * AIR_THICK));
        #endif
    }
    c *= 1.0 - max(blindness, darknessFactor) * smoothstep(1.0, 6.0, away);
    color = vec4(max(c, 0.0), 1.0);
}
