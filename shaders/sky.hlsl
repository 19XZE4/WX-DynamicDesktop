// Clear sky, sun, moon and stars. Owner: stage 2.
// uv runs from 0,0 at the top left to 1,1 at the bottom right. Lengths below, and
// `at`, are in units of the shorter side, so everything keeps its shape on any monitor.

float3 sky_gradient(float y) {
    // A smooth curve through the four colours: straight segments would show as bands.
    int i = y < sky_stops[1].w ? 0 : (y < sky_stops[2].w ? 1 : 2);
    float4 a = sky_stops[i], b = sky_stops[i + 1];
    float width = b.w - a.w;
    float3 slope = (b.rgb - a.rgb) / width;
    float4 before = sky_stops[max(i - 1, 0)], after = sky_stops[min(i + 2, 3)];
    float3 from = i > 0 ? (b.rgb - before.rgb) / (b.w - before.w) : slope;
    float3 to = i < 2 ? (after.rgb - a.rgb) / (after.w - a.w) : slope;
    float t = saturate((y - a.w) / width);
    return a.rgb + width * t * (from + t * (3 * slope - 2 * from - to + t * (from + to - 2 * slope)));
}

// Light added the way a lens does it: never past white.
float3 screen(float3 base, float3 light) {
    return 1 - (1 - base) * (1 - saturate(light));
}

// Complex multiplication: adds the angles of two directions, without any arctangent.
float2 turned(float2 a, float2 b) {
    return float2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

uint3 sky_hash(uint3 v) {
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v = v ^ (v >> 16);
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    return v;
}

float3 sky_random(int2 cell, uint layer) {
    return (sky_hash(uint3(uint2(cell + 4096), layer)) >> 8) / 16777216.0;
}

float sky_noise(float2 p) {
    int2 i = (int2)floor(p);
    float2 f = p - i;
    f = f * f * (3 - 2 * f);
    return lerp(lerp(sky_random(i, 9).x, sky_random(i + int2(1, 0), 9).x, f.x),
                lerp(sky_random(i + int2(0, 1), 9).x, sky_random(i + int2(1, 1), 9).x, f.x), f.y);
}

// One star at most per cell, kept clear of the cell's edges so that neighbours need no look.
float3 star_layer(float2 p, float cells, uint layer, float share, float bright, float px) {
    float2 q = p * cells;
    int2 cell = (int2)floor(q);
    // Every monitor has stars of its own.
    layer += 100 * (uint)(int)round(left * 64);
    float3 r = sky_random(cell, layer);
    if (r.z > share) return 0;
    float3 k = sky_random(cell, layer + 1);

    float size = bright * (0.45 + 0.55 * k.x);
    float radius = max(px * 0.75, 0.0011 + 0.0006 * size);
    float2 d = (frac(q) - (0.25 + 0.5 * r.xy)) / cells;
    float r2 = dot(d, d) / (radius * radius);
    float glow = exp(-r2) + 0.07 * size * exp(-r2 * 0.12);
    // Each star swells and fades over 6 to 12 seconds. Whole numbers of turns an hour,
    // because the clock wraps there.
    float turns = floor(lerp(300, 600, k.y)) * 6.2831853 / 3600.0;
    float twinkle = 1 - (0.2 + 0.4 * k.z) * (0.5 + 0.5 * sin(time * turns + 6.2831853 * r.x));
    float3 tint = lerp(float3(0.80, 0.86, 1.0), float3(1.0, 0.94, 0.88), k.y * k.y);
    return tint * size * twinkle * glow;
}

float3 star_field(float2 uv, float px) {
    // The field turns about a point just below the picture.
    float2 p = turned(float2((uv.x - 0.5) * aspect, uv.y * tall - (tall + 0.14)), star_turn);
    float3 light = star_layer(p, 34, 20, 0.15, 0.50, px)
                 + star_layer(p, 20, 30, 0.17, 0.80, px)
                 + star_layer(p, 10, 40, 0.20, 1.10, px);
    return light * (1 - 0.65 * smoothstep(0.45, 1.0, uv.y));
}

float3 shooting_star(float2 at) {
    float2 d = at - float2(meteor.x * aspect, meteor.y * tall);
    float2 tail = meteor.zw;
    float t = saturate(dot(d, tail) / max(dot(tail, tail), 1e-6));
    float off = length(d - tail * t);
    float width = lerp(0.0016, 0.0005, t);
    float line_light = exp(-off * off / (width * width)) * (1 - t) * (1 - t);
    return float3(0.86, 0.93, 1.0) * meteor_light * (line_light + 0.35 * exp(-length(d) * 160));
}

float3 draw_moon(float3 color, float3 behind, float2 at, float px) {
    const float radius = 0.042;
    float2 d = (at - float2(moon_pos.x * aspect, moon_pos.y * tall)) / radius;
    float r = length(d);
    float3 halo = float3(0.62, 0.72, 0.95) * moonlight
        * (0.34 * exp(-max(r - 1, 0) * 0.9) + 0.13 * exp(-r * 0.16));
    color = screen(color, halo);
    // Its dark side hides the stars but not the air in front of it, so it is plain sky.
    float3 dark = screen(behind, halo) + 0.012 * moonlight;
    float edge = saturate((1 - r) * radius / px + 0.5);
    if (edge <= 0) return color;

    float3 n = float3(d, sqrt(saturate(1 - r * r)));
    float lit = smoothstep(-0.03, 0.22, dot(n, moon_lit));
    // The dark plains, roughly where they are.
    float2 e = d;
    float seas = 0.55 * exp(-dot(e - float2(-0.38, -0.36), e - float2(-0.38, -0.36)) * 7)
               + 0.50 * exp(-dot(e - float2(0.22, -0.34), e - float2(0.22, -0.34)) * 14)
               + 0.50 * exp(-dot(e - float2(0.44, -0.10), e - float2(0.44, -0.10)) * 13)
               + 0.42 * exp(-dot(e - float2(0.68, 0.10), e - float2(0.68, 0.10)) * 22)
               + 0.48 * exp(-dot(e - float2(-0.60, 0.05), e - float2(-0.60, 0.05)) * 7)
               + 0.34 * exp(-dot(e - float2(-0.22, 0.34), e - float2(-0.22, 0.34)) * 13);
    float grain = sky_noise(d * 7 + 40) * 0.6 + sky_noise(d * 17 + 90) * 0.4;
    float ground = 0.97 - 0.36 * saturate(seas * (0.7 + 0.6 * grain)) - 0.09 * grain;
    float3 face = float3(0.93, 0.93, 1.0) * ground * lit;
    float3 moon = lerp(dark, screen(dark * day, face), lit);
    return lerp(color, moon, edge * moon_disc);
}

// Narrow beams in the directions where the given multiple of the angle lines up.
float ray(float2 multiple, float2 phase, float sharp) {
    return pow(abs(dot(multiple, phase)), sharp);
}

// One lens ghost: a soft disc, a little brighter at its rim.
float ghost(float2 d, float2 axis, float along, float radius) {
    float2 e = (d - axis * along) / radius;
    float g2 = dot(e, e);
    return saturate((1.21 - g2) * 1.4) * (0.6 + 0.4 * g2);
}

float3 draw_sun(float3 color, float2 at) {
    float2 sun = float2(sun_pos.x * aspect, sun_pos.y * tall);
    float2 d = at - sun;
    float r = length(d);

    // Air lit up around it: wide and flat along the horizon when low.
    float2 flat_d = d * float2(lerp(1.0, 0.55, sun_low), 1);
    float air = exp(-length(flat_d) * lerp(3.4, 2.7, sun_low));
    color = screen(color, sun_color * (sun_glow * air * lerp(0.34, 0.50, sun_low)));
    float2 u = d / max(r, 1e-5);
    // Two sets of soft lobes wander round the sun in opposite directions; where they meet
    // there is a shaft of light, which therefore keeps forming, turning and dissolving.
    if (sun_beams > 0.004) {
        float2 u2 = turned(u, u), u3 = turned(u2, u), u4 = turned(u2, u2), u7 = turned(u4, u3);
        float shafts = (0.5 + 0.5 * dot(u4, beam_phase.xy)) * (0.5 + 0.5 * dot(u7, beam_phase.zw));
        float reach = smoothstep(0.03, 0.25, r) * exp(-r * 1.5);
        color = screen(color, sun_color * (sun_beams * 0.48 * shafts * sqrt(shafts) * reach));
    }
    if (sun_disc <= 0) return color;

    // The sun itself and its rays. Fades to nothing at the edge of the part worth drawing.
    if (r < 0.32) {
        float2 u2 = turned(u, u), u3 = turned(u2, u), u4 = turned(u2, u2), u7 = turned(u4, u3);
        float rays = ray(u3, glare_rays.xy, 30) * glare_strength.x
                   + ray(u4, glare_rays.zw, 40) * glare_strength.y
                   + ray(u7, glare_rays2, 14) * 0.30;
        float disc = 1.35 * exp(-r * r / (glare_core * glare_core * 1.1));
        float corona = exp(-max(r - glare_core * 0.6, 0) * 19);
        float reach = exp(-max(r - glare_core, 0) * 19);
        float3 white = lerp(float3(1, 1, 1), float3(1.0, 0.93, 0.80), sun_low);
        color = screen(color, sun_disc * (1 - smoothstep(0.2, 0.32, r)) * (white * disc
            + lerp(white, sun_color, 0.55) * corona * 0.66
            + sun_color * rays * reach * lerp(0.42, 0.14, sun_low)));
    }

    // What the lens adds, all of it slowly shifting, and gone when the sun is low.
    float lens = sun_disc * sun_lens;
    if (lens <= 0) return color;
    float3 flare = 0;
    // First a pale disc of light around the sun that ends in a soft rainbow.
    if (r < ring_radius + 0.10) {
        float side = 0.65 + 0.35 * sin(ring_phase + dot(u, float2(1.7, 2.3)));
        float3 ring = (r - ring_radius - float3(0.022, 0.004, -0.016)) / float3(0.026, 0.024, 0.030);
        flare = exp(-ring * ring) * float3(0.085, 0.080, 0.095) * side
              + float3(0.055, 0.052, 0.070) * (1 - smoothstep(ring_radius - 0.10, ring_radius + 0.03, r));
    }
    // Then a line of ghosts through the middle of the picture, and a faint shaft along it.
    float2 axis = middle - sun + ghost_sway;
    float along = dot(d, axis) / max(dot(axis, axis), 1e-4);
    float2 off = d - axis * along;
    float off2 = dot(off, off);
    if (off2 < 0.012 && along > 0) {
        const float3 cold = float3(0.62, 0.80, 1.0), warm = float3(0.95, 0.88, 0.80);
        flare += float3(0.91, 1.0, 1.18) * glare_shaft * exp(-off2 * 420)
               * smoothstep(0.1, 0.6, along) * (1 - smoothstep(0.8, 2.2, along));
        flare += lerp(cold, warm, 0.2) * ghost(d, axis, 0.70, 0.031) * ghost_light.x * 0.085;
        flare += cold * ghost(d, axis, 0.93, 0.017) * ghost_light.y * 0.110;
        flare += lerp(cold, warm, 0.5) * ghost(d, axis, 1.12, 0.024) * ghost_light.z * 0.070;
        flare += lerp(cold, warm, 0.3) * ghost(d, axis, 1.75, 0.060) * ghost_light.w * 0.035;
    }
    return screen(color, flare * lens);
}

// Light drifting along the horizon, thickest at the bottom.
float3 horizon_mist(float3 color, float2 uv) {
    float2 p = float2(sky_row(uv) * 1.1, uv.y * tall * 3.2) + mist_at;
    float cloud = 0.65 * sky_noise(p) + 0.35 * sky_noise(p * 2.3 + 17 + mist_at);
    float low = smoothstep(0.35, 1.0, uv.y);
    return screen(color, sun_color * (sky_mist * 0.42 * low * smoothstep(0.25, 0.85, cloud)));
}

float3 sky(float2 uv) {
    float px = tall / size.y;
    float2 at = uv * float2(aspect, tall);
    float3 behind = sky_gradient(uv.y);
    float3 color = behind;
    if (stars > 0.004) color = screen(color, star_field(uv, px) * stars);
    if (moon_disc > 0.004) color = draw_moon(color, behind, at, px);
    if (meteor_light > 0) color = screen(color, shooting_star(at));
    if (sky_mist > 0.004 && uv.y > 0.35) color = horizon_mist(color, uv);
    if (sun_glow > 0.004) color = draw_sun(color, at);
    return color;
}
