// Clear sky, sun, moon and stars. Owner: stage 2.
// uv runs from 0,0 at the top left to 1,1 at the bottom right. Lengths below are in
// screen heights, so everything keeps its shape on any monitor.

float3 sky_gradient(float y) {
    // A smooth curve through the four colours: straight segments would show as bands.
    float3 c = sky_stops[0].rgb;
    float3 slope_from = 0;
    for (int i = 0; i < 3; i++) {
        float3 a = sky_stops[i].rgb, b = sky_stops[i + 1].rgb;
        float width = sky_stops[i + 1].w - sky_stops[i].w;
        float3 slope_to = i < 2
            ? (sky_stops[min(i + 2, 3)].rgb - a) / (sky_stops[min(i + 2, 3)].w - sky_stops[i].w)
            : (b - a) / width;
        if (i == 0) slope_from = (b - a) / width;
        float t = saturate((y - sky_stops[i].w) / width);
        float3 curve = a + t * (width * slope_from
            + t * (3 * (b - a) - width * (2 * slope_from + slope_to)
            + t * (2 * (a - b) + width * (slope_from + slope_to))));
        if (y >= sky_stops[i].w) c = curve;
        slope_from = slope_to;
    }
    return c;
}

// Light added the way a lens does it: never past white.
float3 screen(float3 base, float3 light) {
    return 1 - (1 - base) * (1 - saturate(light));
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
    // The field drifts round a point just below the picture, once an hour, as measured in
    // Apple's night sky. The real turning of the sky is added, and shows when time is sped up.
    float2 p = (uv - float2(0.5, 1.14)) * float2(aspect, 1);
    float angle = time * 6.2831853 / 3600.0 - star_angle;
    float s = sin(angle), c = cos(angle);
    p = float2(c * p.x - s * p.y, s * p.x + c * p.y);
    float3 light = star_layer(p, 34, 20, 0.15, 0.50, px)
                 + star_layer(p, 20, 30, 0.17, 0.80, px)
                 + star_layer(p, 10, 40, 0.20, 1.10, px);
    return light * (1 - 0.65 * smoothstep(0.45, 1.0, uv.y));
}

float3 shooting_star(float2 at) {
    float2 d = at - float2(meteor.x * aspect, meteor.y);
    float2 tail = meteor.zw;
    float t = saturate(dot(d, tail) / max(dot(tail, tail), 1e-6));
    float off = length(d - tail * t);
    float width = lerp(0.0016, 0.0005, t);
    float line_light = exp(-off * off / (width * width)) * (1 - t) * (1 - t);
    return float3(0.86, 0.93, 1.0) * meteor_light * (line_light + 0.35 * exp(-length(d) * 160));
}

float3 draw_moon(float3 color, float3 behind, float2 at, float px) {
    const float radius = 0.042;
    float2 d = (at - float2(moon_pos.x * aspect, moon_pos.y)) / radius;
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

// Complex multiplication: adds the angles of two directions, without any arctangent.
float2 turned(float2 a, float2 b) {
    return float2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

// Narrow beams in the directions where the given multiple of the angle lines up.
float ray(float2 multiple, float phase, float sharp) {
    return pow(abs(dot(multiple, float2(cos(phase), -sin(phase)))), sharp);
}

float3 draw_sun(float3 color, float2 at) {
    float2 sun = float2(sun_pos.x * aspect, sun_pos.y);
    float2 d = at - sun;
    float r = length(d);
    float high = 1 - sun_low;

    // Air lit up around it: wide and flat along the horizon when low.
    float2 flat_d = d * float2(lerp(1.0, 0.55, sun_low), 1);
    float air = exp(-length(flat_d) * lerp(3.4, 2.7, sun_low));
    color = screen(color, sun_color * sun_glow * air * lerp(0.34, 0.50, sun_low));
    if (sun_disc <= 0) return color;

    // The glare breathes and its rays creep round. Whole turns an hour, as for the stars.
    const float turn = 6.2831853 / 3600.0;
    float breath = 1 + 0.03 * sin(time * turn * 420) + 0.02 * sin(time * turn * 673);
    float2 u = d / max(r, 1e-5);
    float2 u2 = turned(u, u), u3 = turned(u2, u), u4 = turned(u2, u2), u7 = turned(u4, u3);
    float creep = 0.10 * sin(time * turn * 97);
    float rays = ray(u3, 0.4 + creep * 3, 30) * (0.7 + 0.3 * sin(time * turn * 311))
               + ray(u4, 1.3 - 0.12 * sin(time * turn * 151), 40) * (0.6 + 0.3 * sin(time * turn * 257))
               + ray(u7, 2.1 + 0.20 * sin(time * turn * 113), 14) * 0.30;
    float core = 0.036 * breath;
    float disc = 1.35 * exp(-r * r / (core * core * 1.1));
    float corona = exp(-max(r - core * 0.6, 0) * 19 / breath);
    float reach = exp(-max(r - core, 0) * 19);
    float3 white = lerp(float3(1, 1, 1), float3(1.0, 0.93, 0.80), sun_low);
    color = screen(color, sun_disc * (white * disc
        + lerp(white, sun_color, 0.55) * corona * 0.66
        + sun_color * rays * reach * lerp(0.42, 0.14, sun_low)));

    // What the lens adds, all of it slowly shifting. First a pale disc of light around the
    // sun that ends in a soft rainbow.
    float lens = sun_disc * high;
    float radius = 0.385 + 0.008 * sin(time * turn * 283);
    float side = 0.65 + 0.35 * sin(time * turn * 199 + dot(u, float2(1.7, 2.3)));
    float3 ring = (r - radius - float3(0.022, 0.004, -0.016)) / float3(0.026, 0.024, 0.030);
    float3 flare = exp(-ring * ring) * float3(0.085, 0.080, 0.095) * side
                 + float3(0.055, 0.052, 0.070) * (1 - smoothstep(radius - 0.10, radius + 0.03, r));

    // Then a line of ghosts through the middle of the picture, and a faint shaft along it.
    float2 axis = float2(0.5 * aspect, 0.56) - sun;
    axis += 0.035 * float2(sin(time * turn * 211), cos(time * turn * 163));
    float along = dot(d, axis) / max(dot(axis, axis), 1e-4);
    float off = length(d - axis * along);
    float shaft = max(0, sin(time * turn * 180)) * exp(-off * off * 420)
        * smoothstep(0.1, 0.6, along) * (1 - smoothstep(0.8, 2.2, along));
    flare += float3(0.05, 0.055, 0.065) * shaft;
    const float4 ghosts[4] = {
        // place along the line, radius, strength, warmth
        float4(0.70, 0.031, 0.085, 0.2), float4(0.93, 0.017, 0.110, 0.0),
        float4(1.12, 0.024, 0.070, 0.5), float4(1.75, 0.060, 0.035, 0.3) };
    for (int i = 0; i < 4; i++) {
        float g = length(d - axis * ghosts[i].x) / ghosts[i].y;
        float glow = (1 - smoothstep(0.70, 1.10, g)) * (0.6 + 0.4 * g * g);
        float pulse = 0.7 + 0.3 * sin(time * turn * (230 + 37 * i) + i * 2.1);
        flare += lerp(float3(0.62, 0.80, 1.0), float3(0.95, 0.88, 0.80), ghosts[i].w)
            * glow * pulse * ghosts[i].z;
    }
    return screen(color, flare * lens);
}

float3 sky(float2 uv) {
    float px = 1 / (size.y);
    float2 at = float2(uv.x * aspect, uv.y);
    float3 behind = sky_gradient(uv.y);
    float3 color = behind;
    if (stars > 0.004) color = screen(color, star_field(uv, px) * stars);
    if (moon_disc > 0.004) color = draw_moon(color, behind, at, px);
    if (meteor_light > 0) color = screen(color, shooting_star(at));
    if (sun_glow > 0.004) color = draw_sun(color, at);
    return color;
}
