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

// The same curve for drawing the whole sky, with its slopes at the four colours worked out
// beforehand.
struct SkyRamp {
    float3 slope0, slope1, slope2, slope3;
};

float3 ramp_slope(int from, int to) {
    return (sky_stops[to].rgb - sky_stops[from].rgb) / (sky_stops[to].w - sky_stops[from].w);
}

SkyRamp sky_ramp() {
    SkyRamp ramp;
    ramp.slope0 = ramp_slope(0, 1);
    ramp.slope1 = ramp_slope(0, 2);
    ramp.slope2 = ramp_slope(1, 3);
    ramp.slope3 = ramp_slope(2, 3);
    return ramp;
}

float3 sky_gradient(float y, SkyRamp ramp) {
    bool first = y < sky_stops[1].w, second = y < sky_stops[2].w;
    float4 a = first ? sky_stops[0] : (second ? sky_stops[1] : sky_stops[2]);
    float4 b = first ? sky_stops[1] : (second ? sky_stops[2] : sky_stops[3]);
    float width = b.w - a.w;
    float3 from = width * (first ? ramp.slope0 : (second ? ramp.slope1 : ramp.slope2));
    float3 to = width * (first ? ramp.slope1 : (second ? ramp.slope2 : ramp.slope3));
    float3 rise = b.rgb - a.rgb;
    float t = saturate((y - a.w) / width);
    return a.rgb + t * (from + t * (3 * rise - 2 * from - to + t * (from + to - 2 * rise)));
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

// Two such noises on turned grids, as strong as one: a single grid shows as little squares.
float round_noise(float2 p) {
    float2 a = float2(0.819 * p.x - 0.574 * p.y, 0.574 * p.x + 0.819 * p.y);
    float2 b = 1.19 * float2(0.358 * p.x + 0.934 * p.y, 0.358 * p.y - 0.934 * p.x);
    return 0.5 + 0.707 * (sky_noise(a) + sky_noise(b + 57.3) - 1);
}

// One star at most per cell, kept clear of the cell's edges so that neighbours need no look.
float2 area_below(float2 x) {
    // The error function, to within a few thousandths.
    float2 x2 = x * x;
    return sign(x) * sqrt(1 - exp(-x2 * (1.2732 + 0.147 * x2) / (1 + 0.147 * x2)));
}

// The stars' cells are tilted, so that they do not line up with the screen.
static const float2 STAR_TILT = float2(0.8, 0.6);

// Stars are about as small as a pixel, or smaller, so their bright middle is averaged over the
// whole pixel and not over a few points of it, which could miss it.
float3 star_layer(float2 p, float cells, uint layer, float share, float bright, float px) {
    float2 q = p * cells;
    int2 cell = (int2)floor(q);
    // Every monitor has stars of its own.
    layer += 100 * (uint)(int)round(left * 64);
    float3 r = sky_random(cell, layer);
    if (r.z > share) return 0;
    float3 k = sky_random(cell, layer + 1);
    // Behind cloud only half of them are left.
    float there = saturate((share * lerp(1.06, 0.5, sky_hidden) - r.z) / (0.06 * share));

    float size = bright * (0.45 + 0.55 * k.x);
    float radius = 0.00045 + 0.000165 * size;
    float2 d = (frac(q) - (0.25 + 0.5 * r.xy)) / cells;
    float r2 = dot(d, d) / (radius * radius);
    float middle = 0;
    float reach = 3 * radius + px;
    [branch] if (dot(d, d) < reach * reach) {
        float2 e = turned(d, float2(STAR_TILT.x, -STAR_TILT.y));
        float2 covered = 0.8862 * radius / px * (area_below((e + 0.5 * px) / radius) - area_below((e - 0.5 * px) / radius));
        // One smaller than a pixel gets some of its lost light back, or it would hardly show at 1080p.
        middle = covered.x * covered.y * min(1 + 0.14 * px * px / (radius * radius), 2.5);
    }
    float glow = middle + 0.04 * size * exp(-r2 * 0.12);
    // A star shines steadily, and twinkles for three seconds once every 30 to 90. Whole
    // numbers of times an hour, because the clock wraps there.
    float often = floor(lerp(40, 120, k.y));
    float since = saturate(frac(time * often / 3600.0 + r.x) * 1200.0 / often);
    float swing = sin(3.14159265 * since);
    float twinkle = (0.9 - 0.2 * k.z) * (1 + 0.6 * swing * swing * sin(since * 5 * 6.2831853));
    // Most are white, one in five has a touch of yellow and one in eight of orange.
    float hue = frac(k.x * 61.7);
    float3 tint = hue < 0.675 ? float3(0.95, 0.97, 1.0) : hue < 0.875 ? float3(1.0, 0.96, 0.86) : float3(1.0, 0.91, 0.80);
    return tint * size * twinkle * glow * there;
}

float3 star_field(float2 uv, float px) {
    // The stars stand still, by choice: Apple's drift slowly.
    float2 p = turned(float2((uv.x - 0.5) * aspect, uv.y * tall - (tall + 0.14)), STAR_TILT);
    float3 light = star_layer(p, 34, 20, 0.22, 0.90, px)
                 + star_layer(p, 20, 30, 0.25, 1.35, px)
                 + star_layer(p, 10, 40, 0.30, 1.50, px);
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

// Fitted to the full moon in a recording of iOS 26: its size next to the sun's ring, its
// colour, its seas and its glow. In iOS 17 it was twice as large.
float3 draw_moon(float3 color, float3 behind, float2 at, float px) {
    const float radius = 0.042;
    float2 d = (at - float2(moon_pos.x * aspect, moon_pos.y * tall)) / radius;
    float r = length(d);
    // The glow lies round the lit part.
    float2 towards = moon_lit.xy / max(length(moon_lit.xy), 1e-4);
    float near_light = lerp(1.0, smoothstep(-0.3, 0.7, dot(d, towards)), saturate(1.2 - 1.2 * moon_lit.z));
    float3 halo = 0.105 * sqrt(moonlight) * near_light * exp(-max(r - 1, 0) * 4.0);
    color = screen(color, halo);
    float edge = saturate((1 - r) * radius / px + 0.5);
    if (edge <= 0) return color;
    // Its dark side hides the stars but not the air in front of it, so it is plain sky.
    float3 dark = screen(behind, halo);

    float3 n = float3(d, sqrt(saturate(1 - r * r)));
    float broad = sky_noise(d * 5 + 40), middling = round_noise(d * 11 + 90), fine = round_noise(d * 22 + 10);
    float rough = 0.5 * middling + 0.5 * fine - 0.5;
    // Craters break up the line between light and dark.
    float lit = smoothstep(0.0, 0.34, dot(n, moon_lit) + 0.09 * (0.75 * middling + 0.25 * fine - 0.5) * saturate(2.5 * n.z));
    // The dark plains, roughly where they are, with ragged shores.
    float2 e = d + 0.24 * float2(broad - 0.5, middling - 0.5);
    float seas = 1.00 * exp(-dot(e - float2(-0.38, -0.36), e - float2(-0.38, -0.36)) * 9)
               + 0.95 * exp(-dot(e - float2(0.22, -0.34), e - float2(0.22, -0.34)) * 18)
               + 1.00 * exp(-dot(e - float2(0.44, -0.10), e - float2(0.44, -0.10)) * 16)
               + 0.80 * exp(-dot(e - float2(0.68, 0.10), e - float2(0.68, 0.10)) * 26)
               + 0.85 * exp(-dot(e - float2(-0.60, 0.05), e - float2(-0.60, 0.05)) * 9)
               + 0.65 * exp(-dot(e - float2(-0.22, 0.34), e - float2(-0.22, 0.34)) * 16);
    float ground = 1.02 - 0.20 * smoothstep(0.10, 1.05, seas + 0.35 * rough) + 0.22 * rough + 0.10 * (broad - 0.5);
    // One bright young crater in the south.
    ground += 0.14 * exp(-dot(d - float2(-0.10, 0.70), d - float2(-0.10, 0.70)) * 40);
    // Nearly white, and dimmer towards its edge.
    float3 face = float3(0.705, 0.693, 0.785) * ground * lit * (0.72 + 0.28 * n.z);
    float3 moon = lerp(dark, screen(dark * day, face), lit);
    return lerp(color, moon, edge * moon_disc);
}

// One lens ghost: a soft disc, a little brighter at its rim.
float ghost(float2 d, float2 axis, float along, float radius) {
    float2 e = (d - axis * along) / radius;
    float g2 = dot(e, e);
    return saturate((1.21 - g2) * 1.4) * (0.6 + 0.4 * g2);
}

// The numbers here are fitted to recordings of Apple's Weather on an iPad.
float3 draw_sun(float3 color, float2 at) {
    float2 sun = float2(sun_pos.x * aspect, sun_pos.y * tall);
    float2 d = at - sun;
    float r = length(d);

    // A low sun stays out of the picture and only lights the air along the horizon.
    float low_light = sun_glow * sun_low;
    [branch] if (low_light > 0.004)
        color = screen(color, sun_color * (0.50 * low_light * exp(-length(d * float2(0.55, 1)) * 2.7)));
    if (sun_disc <= 0) return color;

    float2 u = d / max(r, 1e-5);
    float2 u2 = turned(u, u), u3 = turned(u2, u), u6 = turned(u3, u3);
    [branch] if (r < 0.82) {
        // A blown-out core that melts into a warm haze. Six short, blurred rays push it
        // outwards, and a few of them run on further.
        // Never below 0, not even by a rounding error: pow() of that is no number at all.
        float ray = saturate(0.5 + 0.5 * dot(u6, glare_rays.xy));
        float some = 0.5 + 0.5 * dot(u2, glare_rays.zw);
        float push = (0.010 * ray * ray + 0.012 * pow(ray, 4) * some * glare_strength.x)
                   * smoothstep(0.02, 0.07, r);
        float out_from = r - push - glare_core;
        float3 haze = float3(0.74, 0.68, 0.53) * exp(-out_from * float3(11.8, 14.8, 19.8));
        // The pale air around it, fitted to a full-screen recording of Apple's sunny sky.
        haze += float3(0.170, 0.165, 0.115) * (1 - smoothstep(0.10, 0.78, r));
        float along_ray = pow(ray, 7) * (0.25 + 0.75 * some) * glare_strength.y;
        haze += float3(0.10, 0.08, 0.05) * along_ray * exp(-max(out_from, 0) * 6);
        color = screen(color, haze * (sun_disc * (1 - smoothstep(0.60, 0.82, r))));
    }

    // Straight, narrow shafts fan out from the sun. They stay where they are, and a mask
    // that wanders over them makes them come and go.
    [branch] if (sun_beams > 0.004) {
        float2 u4 = turned(u2, u2), u7 = turned(u6, u), u11 = turned(u7, u4);
        float shafts = pow(saturate(0.5 + 0.5 * dot(u7, float2(0.28, 0.96))), 12) * (0.5 + 0.5 * dot(u3, beam_phase.xy))
                     + pow(saturate(0.5 + 0.5 * dot(u11, float2(-0.70, 0.71))), 14) * (0.5 + 0.5 * dot(u2, beam_phase.zw));
        float reach = smoothstep(0.06, 0.28, r) * exp(-r * 1.3);
        color = screen(color, float3(0.80, 0.90, 1.0) * (sun_disc * sun_beams * 0.065 * shafts * reach));
    }

    // What the lens adds, all of it slowly shifting.
    float lens = sun_disc * sun_lens;
    if (lens <= 0) return color;
    float2 axis = middle - sun + ghost_sway;
    float3 flare = 0;
    // A wide rainbow, whose middle lies below the sun. The air inside it is a little brighter.
    float2 q = d - float2(0, 0.24 * axis.y);
    float o = length(q);
    [branch] if (o < ring_radius + 0.12) {
        float side = 0.75 + 0.25 * sin(ring_phase + dot(q, float2(5, 7)));
        float3 band = (o - ring_radius - float3(-0.016, 0.006, 0.026)) / float3(0.022, 0.025, 0.021);
        float3 violet = (o - ring_radius + 0.042) / 0.018;
        flare = exp(-band * band) * float3(0.070, 0.080, 0.070) * side
              + exp(-violet * violet) * float3(0.012, 0, 0.006) * side
              + float3(0.050, 0.070, 0.045) * (1 - smoothstep(ring_radius - 0.05, ring_radius + 0.02, o));
    }
    // Ghosts in a line from the sun through the middle of the picture, the first one a
    // violet smudge right below it.
    float along = dot(d, axis) / max(dot(axis, axis), 1e-4);
    float2 off = d - axis * along;
    [branch] if (dot(off, off) < 0.008 && along > 0) {
        const float3 cold = float3(0.62, 0.80, 1.0);
        float2 e = (d - normalize(axis) * 0.135) / float2(0.027, 0.0095);
        flare += float3(0.36, 0.30, 0.65) * exp(-dot(e, e)) * ghost_light.w;
        flare += cold * ghost(d, axis, 0.35, 0.033) * ghost_light.x * 0.180;
        flare += cold * ghost(d, axis, 0.545, 0.022) * ghost_light.y * 0.150;
        float2 g = (d - axis * 0.70) / 0.022;
        float g2 = dot(g, g);
        flare += cold * (saturate((1.15 - g2) * 3) * (0.65 + 0.35 * g2 * g2)) * ghost_light.z * 0.100;
    }
    return screen(color, flare * lens);
}

// `pixel` is where this is on the monitor.
float3 sky(float2 uv, float2 pixel, SkyRamp ramp) {
    float px = tall / size.y;
    float2 at = uv * float2(aspect, tall);
    float3 behind = sky_gradient(uv.y, ramp);
    float3 color = behind;
    [branch] if (stars > 0.004) color = screen(color, star_field(uv, px) * stars);
    [branch] if (moon_disc > 0.004) {
        float2 off = at - float2(moon_pos.x * aspect, moon_pos.y * tall);
        [branch] if (dot(off, off) < 0.0022) {
            float3 before = color;
            color = 0;
            [loop] for (int i = 0; i < 4; i++) color += 0.25 * draw_moon(before, behind, at + POINTS[i] * px, px);
        } else {
            color = draw_moon(color, behind, at, px);
        }
    }
    [branch] if (meteor_light > 0) {
        float3 light = 0;
        [loop] for (int i = 0; i < 4; i++) light += 0.25 * shooting_star(at + POINTS[i] * px);
        color = screen(color, light);
    }
    // Everything about the sun is screen(), which can be done beforehand and laid on here.
    [branch] if (sun_glow > 0.004) color = screen(color, sun_texture.SampleLevel(linear_clamp, pixel / part, 0).rgb);
    return color;
}
