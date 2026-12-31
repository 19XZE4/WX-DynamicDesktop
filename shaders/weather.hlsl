// Clouds, fog, rain, snow and lightning. Owner: stage 3.
//
// The clouds are photographs of simulated ones (tools/cloudbake), lit here with the light
// of the moment. Everything follows from `time` and `drift`; nothing is remembered.
//
// Slices of cloud_shapes: 0 separate heaps, 1 a closed bank, 2 torn streaks. In these,
// r is light from the upper left, g from the upper right, b open sky light, a coverage.
// Slice 3 is four maps: r high ice cloud, g fog, b patchiness, a swirl.

float wx_hash(float n) {
    return frac(sin(n * 12.9898) * 43758.5453);
}

// ---- Lightning -------------------------------------------------------------------------

static const float WX_STRIKE_EVERY = 9.0;

// x: 1 at the strike, fading over 0.8 s. y: seconds since it. z: which strike.
float3 wx_strike() {
    float turn = floor(time / WX_STRIKE_EVERY);
    float age = time - turn * WX_STRIKE_EVERY - 0.5 - 6.5 * wx_hash(turn + 3.7);
    float happens = step(wx_hash(turn + 9.1), 0.35 + 0.65 * thunder) * step(0.01, thunder);
    float fade = saturate(1.0 - age / 0.8);
    return float3(happens * lightning * step(0.0, age) * fade * sqrt(fade), age, turn);
}

// Light inside the cloud between strikes. xy: where, z: how bright.
float3 wx_flicker() {
    float turn = floor(time / 2.5);
    float age = (time - turn * 2.5 - 1.2 * wx_hash(turn + 1.3)) / 0.75;
    float lit = step(0.0, age) * saturate(1.0 - age) * (0.55 + 0.45 * sin(age * 31.0));
    lit *= (0.45 + 0.55 * day) * step(wx_hash(turn + 5.9), 0.7) * step(0.01, thunder) * lightning;
    return float3(wx_hash(turn + 2.2), 0.05 + 0.35 * wx_hash(turn + 7.4), lit);
}

// ---- Clouds ----------------------------------------------------------------------------

// Lays `top` over `under`; both premultiplied.
float4 wx_over(float4 under, float4 top) {
    return top + under * (1.0 - top.a);
}

// `time` starts again every hour, so every period here divides 3600.
// One reading of a cloud texture that slowly boils: two copies are pushed along the swirl
// and swapped while faded out, so shapes keep changing and never drift apart.
float4 wx_boil(float2 at, float slice, float period, float reach) {
    float2 swirl = float2(
        cloud_shapes.SampleLevel(linear_wrap_u, float3(at.x * 0.7, at.y * 0.7, 3), 2).a,
        cloud_shapes.SampleLevel(linear_wrap_u, float3(at.x * 0.7 + 0.37, at.y * 0.7 + 0.2, 3), 2).a);
    float2 push = (swirl - 0.5) * reach + float2(0, reach * 0.12);
    float a = frac(time / period), b = frac(a + 0.5);
    float4 one = cloud_shapes.Sample(linear_wrap_u, float3(at + push * (a - 0.5), slice));
    float4 two = cloud_shapes.Sample(linear_wrap_u, float3(at + push * (b - 0.5), slice));
    // Mostly one copy or the other: an even mix of two looks out of focus.
    return lerp(one, two, smoothstep(0.25, 0.75, abs(a * 2.0 - 1.0)));
}

// Turns a texture reading into lit cloud. `flat` 0 keeps the full contrast.
float3 wx_lit(float4 shape, float2 uv, float flat) {
    float2 to_sun = (uv - sun_screen()) * float2(aspect, 1);
    float side = smoothstep(-0.7, 0.7, to_sun.x);
    float sun = lerp(shape.g, shape.r, side);
    sun = smoothstep(0.12, 0.86, sun);
    sun = lerp(sun, 0.26 + 0.42 * shape.b + 0.18 * sun, flat);
    // Under a closed sky the light has come through cloud, and takes on its slate tint.
    float3 bright = cloud_light(), shade = cloud_shadow();
    float closed_sky = smoothstep(0.55, 0.95, cloud_low);
    // After sunset and at night cloud still catches the glow of the sky low down.
    float3 low_sky = lerp(dot(sky_stops[3].rgb, 0.333), sky_stops[3].rgb, 0.80);
    bright = max(bright, low_sky + 0.035 + 0.05 * (1.0 - day) * max(closed_sky, rain));
    shade = lerp(shade, min(shade, sky_gradient(0.45) * 0.86 + 0.02), 1.0 - day);
    bright *= 1.0 - 0.34 * thunder - 0.16 * rain;
    float3 slate = sky_gradient(0.5);
    float grey = dot(bright, float3(0.30, 0.59, 0.11));
    bright = lerp(bright, grey * lerp(1.0, slate / max(dot(slate, 0.333), 0.02), 0.55), flat);
    // By day the shaded side is pale grey: white cloud lit by its neighbours.
    float open_day = day * (1.0 - flat);
    shade = lerp(shade, lerp(dot(shade, 0.333), shade, 0.45) + 0.16 * bright, 0.85 * open_day);
    float3 color = lerp(shade, bright, sun);
    color *= 0.72 + 0.34 * shape.b;
    // Thin cloud glows where the sun is behind it.
    float near_sun = exp(-dot(to_sun, to_sun) * 7.0) * sun_glow;
    color += cloud_light() * near_sun * (0.10 + 0.55 * saturate(1.0 - shape.a));
    return color;
}

float4 clouds(float2 uv) {
    float x = uv.x * aspect, wide = drift.x * aspect;
    float4 sum = 0;

    // Weather darkens the cloud itself, as well as the sky that stage 2 has darkened.
    float wet = max(max(rain, 0.55 * snow), thunder);
    float closed = smoothstep(0.55, 0.95, cloud_low);
    float dull = max(closed * 0.45, saturate(wet * 1.6) * 0.62);
    float3 flicker = wx_flicker();
    float3 strike = wx_strike();
    float2 to_flicker = (uv - flicker.xy) * float2(aspect, 1);
    float inner = flicker.z * exp(-dot(to_flicker, to_flicker) * 14.0);
    float3 flash = float3(0.62, 0.68, 0.80);

    // High ice cloud: only ever thin, moves slowest.
    if (cloud_high > 0.004) {
        float2 at = float2((x - wide * 0.35) / 3.4, uv.y * 0.72 + 0.30 - 0.26 * uv.x);
        float ice = cloud_shapes.Sample(linear_wrap_u, float3(at, 3)).r;
        float2 at2 = float2((x - wide * 0.45) / 2.6 + 0.4, uv.y * 0.75 + 0.24 - 0.22 * uv.x);
        ice += 0.35 * cloud_shapes.Sample(linear_wrap_u, float3(at2, 3)).r;
        float a = saturate(ice * (0.5 + 1.1 * cloud_high)) * smoothstep(0.0, 0.25, cloud_high);
        a *= 0.80 * (1.0 - closed) * (1.0 - smoothstep(0.45, 0.85, uv.y));
        float2 to_sun = (uv - sun_screen()) * float2(aspect, 1);
        float3 color = max(lerp(cloud_shadow(), cloud_light(), 0.85), sky_stops[3].rgb * 0.95);
        color += cloud_light() * 0.25 * exp(-dot(to_sun, to_sun) * 6.0) * sun_glow;
        sum = float4(color * a, a);
    }

    // Middle streaks. They also close the gaps behind a low bank.
    float mid = max(cloud_mid, closed * 0.8);
    if (mid > 0.004) {
        float2 at = float2((x - wide * 0.6) / 2.5 + 0.13, uv.y / 1.25 + 0.16);
        float4 s = wx_boil(at, 2, 48.0, 0.030);
        float patch = cloud_shapes.SampleLevel(linear_wrap_u, float3(at.x * 0.8 + 0.2, at.y, 3), 3).b;
        float a = s.a * smoothstep(1.02 - 1.1 * mid, 1.42 - 1.1 * mid, patch + 0.45 * s.a);
        a *= 1.0 - smoothstep(0.42, 0.72, uv.y);
        float3 color = wx_lit(s, uv, dull) + flash * inner * s.b;
        sum = wx_over(sum, float4(color * a, a) * 0.96);
    }

    // Separate heaps: a far, smaller row and a near one.
    float heaps = cloud_low * (1.0 - closed);
    if (heaps > 0.004) {
        for (int i = 0; i < 2; i++) {
            float scale = i == 0 ? 0.92 : 1.30;
            float2 at = float2((x - wide * (i == 0 ? 0.8 : 1.15)) / (2.0 * scale) + (i == 0 ? 0.57 : 0.0),
                uv.y / scale + (i == 0 ? 0.10 : 0.15));
            float4 s = wx_boil(at, 0, 30.0 + 10.0 * i, 0.014);
            float patch = cloud_shapes.SampleLevel(linear_wrap_u, float3(at.x + 0.3 * i, at.y * 0.6, 3), 3).b;
            float cut = 0.90 - 0.98 * saturate(cloud_low / 0.62);
            float a = s.a * smoothstep(cut - 0.12, cut + 0.12, patch + 0.12 * (s.a - 1.0));
            a *= saturate((1.0 - closed) * 1.5) * (1.0 - smoothstep(0.62, 0.90, uv.y));
            float3 color = wx_lit(s, uv, dull);
            color = lerp(color, sky_gradient(uv.y), i == 0 ? 0.22 : 0.04);
            sum = wx_over(sum, float4(color * a, a));
        }
    }

    // The closed bank, over an even layer that hides what is left of the sky.
    if (closed > 0.004) {
        float veil = closed * 0.85 * (1.0 - smoothstep(0.10, 0.62, uv.y));
        float3 base = lerp(cloud_shadow(), cloud_light(), 0.22) + flash * inner * 0.6;
        sum = wx_over(sum, float4(base * veil, veil));
        for (int j = 0; j < 2; j++) {
            float scale = j == 0 ? 1.15 : 1.55;
            float2 at = float2((x - wide * (j == 0 ? 0.8 : 1.2)) / (2.0 * scale) + (j == 0 ? 0.43 : 0.0),
                uv.y / scale + (j == 0 ? 0.40 : 0.50));
            float4 s = wx_boil(at, 1, 36.0 + 12.0 * j, 0.018);
            float a = s.a * closed * (j == 0 ? 0.9 : 0.94);
            a *= 1.0 - smoothstep(0.30 + 0.06 * j, 0.66, uv.y + 0.10 * (1.0 - s.b));
            float3 color = wx_lit(s, uv, dull);
            color = lerp(color, base, j == 0 ? 0.30 : 0.0);
            color += flash * inner * (0.25 + s.b);
            sum = wx_over(sum, float4(color * a, a));
        }
    }

    // Rain or snow seen from far away: soft curtains hanging under the cloud.
    float falling = max(rain, 0.7 * snow);
    if (falling > 0.02) {
        float slant = clamp(wind.x * aspect * 12.0, -0.35, 0.35);
        float along = x - slant * uv.y - wide * 1.2;
        float veil = cloud_shapes.SampleLevel(linear_wrap_u, float3(along * 0.42, 0.3 + uv.y * 0.05, 3), 2).a
            * cloud_shapes.SampleLevel(linear_wrap_u, float3(along * 0.23 + time * 14.0 / 3600.0, 0.7, 3), 2).a;
        float a = falling * smoothstep(0.05, 0.50, veil) * 0.16 * smoothstep(0.15, 0.5, uv.y) * (1.0 - smoothstep(0.75, 1.0, uv.y));
        float3 color = lerp(sky_gradient(uv.y), cloud_light(), 0.30);
        sum = wx_over(sum, float4(color * a, a));
    }

    // From inside fog, the cloud above is only a change in brightness.
    sum *= 1.0 - 0.85 * smoothstep(0.1, 0.8, fog);

    // Fog: slow banks in front of everything, thickest low down.
    if (fog > 0.004) {
        float2 at = float2((x - wide) / 3.0, uv.y * 0.62 + 0.1);
        float one = cloud_shapes.Sample(linear_wrap_u, float3(at + float2(time * 5.0 / 3600.0, 0), 3)).g;
        float two = cloud_shapes.Sample(linear_wrap_u, float3(at * float2(0.8, 0.9) - float2(time * 4.0 / 3600.0, -0.07), 3)).g;
        float bank = one * 0.55 + two * 0.45;
        float a = saturate(fog * (0.82 + 0.25 * uv.y + 0.9 * (bank - 0.4)));
        float3 even = lerp(sky_gradient(0.55), cloud_light(), 0.26 * (0.4 + 0.6 * day));
        even = lerp(even, dot(even, 0.333), 0.35);
        float2 to_sun = (uv - sun_screen()) * float2(aspect, 1);
        float3 color = even * (0.86 + 0.34 * bank);
        color += cloud_light() * day * 0.16 * exp(-dot(to_sun, to_sun) * 5.0) * (1.0 - 0.6 * fog);
        sum = wx_over(sum, float4(color * a, a));
    }

    // A strike lights the whole sky to a pale grey, cloud most of all.
    if (strike.x > 0.0) {
        float a = strike.x * 0.80;
        float3 pale = float3(0.70, 0.72, 0.77) * (0.84 + 0.30 * dot(sum.rgb, 0.333) / 0.35);
        sum = wx_over(sum, float4(min(pale, 0.9) * a, a));
    }
    // Half a step of noise: this goes into an 8-bit texture and is then enlarged.
    return sum + (dither_noise(uv * size) - 0.5) / 255.0 * step(0.004, sum.a);
}

// Everything soft is already in clouds(), and everything sharp is a particle.
float3 precipitation(float3 color, float2 uv) {
    return color;
}

// ---- Particles: rain, snow, lightning bolts --------------------------------------------

// The counts must match src/weather.rs.
static const uint WX_BOLT = 112;
static const uint WX_TRUNK = 48;
static const uint WX_TWIG = 16;

struct Particle {
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;          // -1 to 1 across the quad
    nointerpolation float4 tint : TEXCOORD1;    // colour, strength
    nointerpolation float3 kind : TEXCOORD2;    // 0 rain, 1 snow, 2 bolt; shape values
};

float2 wx_zigzag(float t, float seed) {
    float2 bend = 0;
    float size = 0.11, step_count = 3.0;
    for (int i = 0; i < 4; i++) {
        float at = t * step_count + seed;
        float a = wx_hash(floor(at) + seed * 1.7), b = wx_hash(floor(at) + 1.0 + seed * 1.7);
        bend.x += (lerp(a, b, frac(at)) - 0.5) * size;
        size *= 0.52;
        step_count *= 2.3;
    }
    return bend;
}

// A point on the trunk (twig -1) or on one of its branches, in screen heights.
float2 wx_bolt(float t, float twig, float seed) {
    float start = lerp(0.18, 0.82, wx_hash(seed + 0.3)) * aspect;
    float lean = (wx_hash(seed + 0.9) - 0.5) * 0.45;
    float trunk_t = t;
    float from = 0;
    if (twig >= 0) {
        from = 0.18 + 0.19 * twig + 0.12 * wx_hash(seed + twig * 3.1);
        trunk_t = from;
    }
    float2 p = float2(start + lean * trunk_t, -0.03 + trunk_t * 1.06) + wx_zigzag(trunk_t, seed * 5.3) - wx_zigzag(0, seed * 5.3);
    if (twig >= 0) {
        float side = wx_hash(seed + twig * 7.7) < 0.5 ? -1.0 : 1.0;
        float reach = lerp(0.20, 0.42, wx_hash(seed + twig * 1.9));
        p += float2(side * reach * (0.62 * t + 0.1 * t * (1 - t)), reach * t);
        p += (wx_zigzag(t, seed * 2.9 + twig * 11.0) - wx_zigzag(0, seed * 2.9 + twig * 11.0)) * 0.8;
    }
    return p;
}

Particle wx_nothing() {
    Particle p;
    p.pos = float4(2, 2, 0, 1);
    p.uv = 0;
    p.tint = 0;
    p.kind = 0;
    return p;
}

Particle vs_particles(uint vertex : SV_VertexID, uint instance : SV_InstanceID) {
    // Two triangles from six corners.
    float2 corner = float2(
        (vertex == 1 || vertex == 2 || vertex == 4) ? 1 : -1,
        (vertex == 2 || vertex == 4 || vertex == 5) ? 1 : -1);
    Particle p = wx_nothing();
    p.uv = corner;
    float pixel = 1.0 / size.y;     // everything below is in screen heights
    float2 at;
    float slant = clamp(wind.x * aspect * 12.0, -0.35, 0.35);

    uint bolt = thunder > 0.0 ? WX_BOLT : 0;
    uint drops = (uint)ceil(460.0 * pow(max(rain, 0.0), 0.7) * aspect / 1.78);

    if (instance < bolt) {
        float3 strike = wx_strike();
        if (strike.x <= 0.0) return wx_nothing();
        float seed = strike.z * 0.731 + 1.0;
        float twig = instance < WX_TRUNK ? -1.0 : floor((instance - WX_TRUNK) / (float)WX_TWIG);
        float n = twig < 0 ? WX_TRUNK : WX_TWIG;
        float k = twig < 0 ? instance : (instance - WX_TRUNK) % WX_TWIG;
        float along = corner.y > 0 ? 1.0 : 0.0;
        // Mitred joints: each end faces halfway between its two neighbours.
        float t = (k + along) / n, d = 1.0 / n;
        float2 here = wx_bolt(t, twig, seed);
        float2 way = normalize(wx_bolt(min(t + d, 1.0), twig, seed) - wx_bolt(max(t - d, 0.0), twig, seed));
        // Branches die first, then the trunk thins out.
        float life = twig < 0 ? strike.x : saturate(strike.x * 1.7 - 0.7);
        float grown = saturate(strike.y / 0.05);
        float core = (twig < 0 ? 0.0052 : 0.0026 * (1.0 - 0.75 * t)) * (0.3 + 0.7 * life) * (0.45 + 0.55 * grown);
        float half_width = core + 0.020;
        at = here + float2(-way.y, way.x) * corner.x * half_width;
        p.tint = float4(0.93, 0.95, 1.0, saturate(life * 3.0));
        p.kind = float3(2, core / half_width, max(1.2 * pixel, 0.0008) / half_width);
    } else if (instance < bolt + drops) {
        float id = instance - bolt;
        float far = pow(wx_hash(id + 0.5), 0.6);        // 0 near, 1 far: most are far
        float len = lerp(0.075, 0.022, far);
        float speed = lerp(1.75, 0.80, far) * (0.9 + 0.2 * wx_hash(id + 0.7));
        float trip = 1.15 + len;
        float run = time * speed / trip + wx_hash(id + 0.2);
        float fall = frac(run) * trip - len;
        float2 dir = normalize(float2(slant, 1.0));
        float column = wx_hash(id * 1.31 + floor(run) * 0.173) * (aspect + 0.5) - 0.25;
        float width = max(lerp(0.0014, 0.0007, far), 0.55 * pixel);
        at = float2(column + slant * (fall - 0.5), fall) + dir * (corner.y * 0.5 + 0.5) * len
            + float2(dir.y, -dir.x) * corner.x * width;
        float light = lerp(0.40, 0.17, far) * (0.90 + 0.10 * day);
        p.tint = float4(lerp(sky_gradient(0.6), float3(0.90, 0.94, 1.0), 0.55 + 0.25 * day), light);
        p.kind = float3(0, 0, 0);
    } else {
        float id = instance - bolt - drops + 5000.0;
        float far = pow(wx_hash(id + 0.5), 0.45);
        float radius = lerp(0.0062, 0.0013, far) * (0.8 + 0.4 * wx_hash(id + 0.9));
        float speed = lerp(0.150, 0.045, far) * (0.8 + 0.4 * wx_hash(id + 0.7));
        float trip = 1.0 + 4.0 * radius;
        float run = time * speed / trip + wx_hash(id + 0.2);
        float fall = frac(run) * trip - 2.0 * radius;
        float sway = sin(time * (0.5 + 0.7 * wx_hash(id + 0.4)) + id) * lerp(0.020, 0.006, far);
        // Snow is light: wind carries it much further than rain.
        float carry = frac(wx_hash(id * 1.31 + floor(run) * 0.173) + slant * 2.2 * fall / (aspect + 0.1));
        radius = max(radius, 0.8 * pixel);
        at = float2(carry * (aspect + 0.1) - 0.05 + sway, fall) + corner * radius * 1.25;
        p.tint = float4(lerp(sky_gradient(0.4), float3(0.95, 0.97, 1.0), 0.55 + 0.40 * day), lerp(0.85, 0.50, far));
        p.kind = float3(1, wx_hash(id + 0.6) * 6.28, lerp(0.75, 0.35, far));
    }
    p.pos = float4(at.x / aspect * 2 - 1, 1 - at.y * 2, 0, 1);
    return p;
}

float4 ps_particles(Particle p) : SV_Target {
    float a = 0;
    if (p.kind.x < 0.5) {
        // A streak: brightest near its lower end.
        float t = p.uv.y * 0.5 + 0.5;
        a = (1.0 - p.uv.x * p.uv.x) * smoothstep(0.0, 0.75, t) * (1.0 - smoothstep(0.88, 1.0, t));
    } else if (p.kind.x < 1.5) {
        // A soft, slightly lopsided flake.
        float turn = atan2(p.uv.y, p.uv.x);
        float r = length(p.uv) * (1.10 + 0.07 * sin(turn * 3.0 + p.kind.y) + 0.07 * sin(turn * 5.0 - p.kind.y));
        a = 1.0 - smoothstep(1.0 - p.kind.z, 1.0, r);
    } else {
        float d = abs(p.uv.x);
        float core = 1.0 - smoothstep(p.kind.y - p.kind.z, p.kind.y + p.kind.z, d);
        float glow = pow(saturate(1.0 - d), 3.0) * 0.32 * p.tint.a;
        return float4(p.tint.rgb * (core * p.tint.a + glow), core * p.tint.a);
    }
    a *= p.tint.a;
    return float4(p.tint.rgb * a, a);
}
