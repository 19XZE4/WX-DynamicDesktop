// Clouds. Fog is in fog.hlsl; rain, snow and lightning are in precipitation.hlsl.
// Owner: see PARTS.md.
//
// The clouds are photographs of simulated ones (tools/cloudbake), lit here with the light
// of the moment. Everything follows from `time` and `drift`; nothing is remembered.
//
// Slices of cloud_shapes: 0 separate heaps, 1 a bank from edge to edge, 2 flat bands. In these,
// r is light from the upper left, g from the upper right, b open sky light, a coverage.
// Slice 3 is four maps: r high ice cloud, g fog, b patchiness, a swirl.

// ---- Clouds ----------------------------------------------------------------------------

// `drift` starts over at 100, so everything it moves goes a whole number of hundredths of a
// texture for each unit of it. Then the jump cannot be seen.

// Every read names its mip level, so that reads can sit inside branches: a layer costs
// nothing where it does not show. `scale` is how high a texture is drawn, in units of the shorter side.
float wx_level(float scale) {
    // Four points to a pixel are half a pixel apart.
    return max(0.0, log2(1536.0 * tall / size.y) - log2(scale) - 0.5 * log2(points));
}

// `time` starts again every hour, so every period here divides 3600.
// One reading of a cloud texture that slowly boils: two copies are pushed along the swirl
// and swapped while faded out, so shapes keep changing and never drift apart.
float4 wx_boil(float2 at, float slice, float2 swirl, float period, float reach, float level) {
    float2 push = swirl * reach + float2(0, reach * 0.12);
    float a = frac(time / period), b = frac(a + 0.5);
    // Mostly one copy or the other: an even mix of two looks out of focus.
    float mix = smoothstep(0.25, 0.75, abs(a * 2.0 - 1.0));
    float4 one = 0, two = 0;
    [branch] if (mix < 0.998) one = cloud_shapes.SampleLevel(linear_wrap_u, float3(at + push * (a - 0.5), slice), level);
    [branch] if (mix > 0.002) two = cloud_shapes.SampleLevel(linear_wrap_u, float3(at + push * (b - 0.5), slice), level);
    return lerp(one, two, mix);
}

// All there is to know about the clouds of the moment that is the same for every pixel.
struct WxLight {
    float3 bright;      // the side of a cloud that is in the light
    float closed;       // 1 when no sky is left between the clouds
    float3 shade;       // the side turned away from it
    float glow;         // of a closed sky where the sun is behind it
    float huge;         // 1 when the separate heaps are the few bright domes of a dry closed sky
    float heavy;        // 1 in heavy rain, whose clouds hang lowest
    float gaps;         // between separate heaps: open sky, or darker cloud farther up
    float shafts;       // of light that fall from drizzling cloud
    float large;        // how much larger clouds are drawn on a high picture
    float bands, puffs, bank, far_bank;             // how much there is of each layer
    float towers;       // heaps in front of the bank of a thunderstorm
    float wisps;        // pale scraps in front of a dry closed sky and drifting below it
    float bands_low, puffs_low, bank_low, far_low;  // where each of them ends
};

WxLight wx_light() {
    WxLight light;
    float closed = smoothstep(0.55, 0.95, cloud_low);
    light.closed = closed;
    light.bright = cloud_light();
    light.shade = cloud_shadow();
    light.glow = 0.10 * day * closed * thunder;
    // On a vertical screen, as on a phone, the clouds take up as much of the width.
    light.large = clamp(tall, 1.0, 2.2);

    float falls = saturate(4.0 * max(max(rain, snow), thunder));
    float drizzle = closed * smoothstep(0.02, 0.08, rain) * (1.0 - smoothstep(0.12, 0.35, max(max(rain, snow), thunder)));
    // In front, separate heaps, or one bank of cloud from edge to edge: a bank when it is mostly
    // cloudy, in snow, heavy rain and storms.
    float joined = lerp(smoothstep(0.40, 0.58, cloud_low), max(smoothstep(0.55, 0.90, rain), max(saturate(3.0 * snow), thunder)), closed);
    float some = smoothstep(0.08, 0.34, cloud_low);
    light.puffs = some * (1.0 - joined) * (1.0 - drizzle);
    light.bank = joined * (1.0 - drizzle);
    light.towers = closed * smoothstep(0.1, 0.6, thunder);
    light.puffs_low = lerp(0.385 - 0.025 * day, 0.405, closed);
    light.heavy = closed * smoothstep(0.55, 0.90, rain) * (1.0 - thunder);
    light.bank_low = 0.33 + 0.065 * closed + 0.07 * light.heavy - 0.02 * saturate(3.0 * snow) + 0.06 * thunder + (0.080 - 0.042 * day) * (1.0 - closed);
    // Behind them a second bank.
    light.far_bank = lerp(smoothstep(0.42, 0.62, cloud_low), 1.0, closed) * (1.0 - 0.65 * drizzle);
    light.far_low = lerp(0.24, lerp(0.36, 0.26, falls), closed) + 0.08 * light.heavy;
    // Flat torn bands: all there is of a lightly clouded sky, and what drizzle falls from.
    light.bands = max(cloud_mid, smoothstep(0.0, 0.35, cloud_low)) * (1.0 - 0.75 * light.puffs) * (1.0 - closed) * (1.0 - joined);
    light.bands = max(light.bands, drizzle);
    light.bands_low = lerp(0.34, 0.205, drizzle);
    light.huge = closed * (1.0 - falls);
    light.gaps = 1.0 - closed * (0.15 + 0.85 * falls);
    light.wisps = smoothstep(0.5, 1.0, light.huge) * (1.0 - drizzle);
    light.shafts = 0.07 * drizzle * day;
    return light;
}

// What else there is to know about a pixel of cloud, for laying two pictures of moving clouds over
// each other and for light inside them, which is too quick for that.
struct WxMoves {
    float speed;        // in units of the shorter side for each unit of drift.x, over WX_FASTEST
    float inner;        // how much light inside the cloud shows
};
static const float WX_FASTEST = 4.0;

// Lays a layer with coverage `a` over what is known so far.
void wx_moves(inout WxMoves moves, float a, float speed, float scale, WxLight light, float inner) {
    // Where there is hardly any cloud the nearest layer decides, so that its edges move with it.
    float own = a / (a + 0.02);
    moves.speed = lerp(moves.speed, 2.0 * scale * light.large * speed / WX_FASTEST, own);
    moves.inner = lerp(moves.inner, inner, a);
}

// Where the light falls at this pixel, the same for every layer.
struct WxPlace {
    float side;         // 0 to the left of the sun, 1 to the right
    float3 glow;        // of a closed sky, and of thin cloud, where the sun is behind them
    float3 near_sun;
};

WxPlace wx_place(float2 uv, WxLight light) {
    WxPlace place;
    float2 to_sun = (uv - sun_screen()) * float2(aspect, 1);
    place.side = smoothstep(-0.7, 0.7, to_sun.x);
    float2 to_break = (uv - float2(sun_screen().x, 0.16)) * float2(aspect, 1);
    place.glow = light.bright * light.glow * exp(-dot(to_break, to_break) * 7.0);
    place.near_sun = light.bright * exp(-dot(to_sun, to_sun) * 9.0) * sun_glow * day;
    return place;
}

// Turns a texture reading into lit cloud.
float3 wx_lit(float4 shape, WxLight light, WxPlace place, float dark = 0.10, float full = 0.90) {
    float sun = 0.55 * lerp(shape.g, shape.r, place.side) + 0.15 * lerp(shape.r, shape.g, place.side) + 0.30 * shape.b;
    sun = smoothstep(dark, full, sun);
    float3 color = lerp(light.shade, light.bright, sun);
    // A stormy sky is brightest where the sun is behind it.
    color += place.glow * sun;
    // Thin cloud glows where the sun is behind it.
    color += place.near_sun * (0.04 + 0.30 * saturate(1.0 - shape.a));
    return color;
}

// Where a texture is read for a layer whose lowest clouds end at `low`. They hang near the
// bottom of every texture, at `ends`, with firm undersides of their own.
float2 wx_at(float x, float y, WxLight light, float scale, float low, float ends, float speed, float shift) {
    return float2(x / (2.0 * scale * light.large) - drift.x * speed + shift, y / (scale * light.large) + ends - low / scale);
}

// Lets some clouds of a layer hang lower than others. It travels with the layer.
float wx_uneven(float2 at, float scale, float reach) {
    return reach * (sin(6.2831853 * (at.x + 0.1)) + 0.25 * sin(6.2831853 * (3.0 * at.x + 0.4))) / scale;
}

// For the five heaps of the texture, see HEAPS in tools/cloudbake. All the steps lie in the open sky
// between two of them, so that each heap shows as a whole or not at all.
// x: how far it is to the middle of the heap at `u`, in widths of the texture. One reading of the
// patchiness there decides over the whole heap. y: 1 in the two largest heaps, 0 in the others.
// z: 0 in the middle of a step, 1 away from them.
float3 wx_heap(float u) {
    u = frac(u);
    float4 past = smoothstep(float4(0.211, 0.373, 0.580, 0.806), float4(0.236, 0.393, 0.597, 0.829), u);
    float again = smoothstep(0.967, 0.996, u);
    float4 step4 = 4.0 * past * (1.0 - past);
    float middle = max(max(max(step4.x, step4.y), max(step4.z, step4.w)), 4.0 * again * (1.0 - again));
    return float3(0.10 + dot(past, float4(0.205, 0.18, 0.225, 0.19)) + 0.20 * again - u, 1.0 - past.x + past.z - past.w + again, 1.0 - smoothstep(0.0, 0.7, middle));
}

// The texture ends just below its clouds. What is left there must not be drawn out downwards.
float wx_end(float2 at) { return 1.0 - smoothstep(0.95, 0.985, at.y); }

// Flat torn bands, laid over `sum`. Light between `dark` and `full` runs from shaded to lit.
float4 wx_bands(inout WxMoves moves, float4 sum, float2 p, WxLight light, WxPlace place, float2 swirl, float3 behind, float show, float low, float scale, float dark, float full, float shift) {
    float2 at = wx_at(p.x, p.y, light, scale, low, 0.88, 1.00, shift);
    float patch = cloud_shapes.SampleLevel(linear_wrap_u, float3(p.x * 0.23 - drift.x * 0.52 + shift + 0.07, at.y, 3), 3).b;
    float4 s = wx_boil(at, 2, swirl, 48.0, 0.016, wx_level(scale * light.large));
    float a = s.a * smoothstep(0.0, 0.9, show + 1.2 * (patch - 0.5) * (1.0 - show * light.closed)) * smoothstep(0.004, 0.06, show);
    a *= 0.92 * wx_end(at);
    float3 color = lerp(wx_lit(s, light, place, dark, full), behind, 0.12 * (1.0 - light.closed));
    wx_moves(moves, a, 1.00, scale, light, 0.0);
    return wx_over(sum, float4(color * a, a));
}

// Low and middle clouds, laid over `sum`. None of them reaches further down than this, times
// `large`.
static const float WX_LOWEST = 0.52;

// `drift` moves 0.0033 a second in a light wind. Then the nearer layers cross 0.011 screen
// heights a second and the farther ones 0.005, as measured in Apple's.
float4 wx_layers(inout WxMoves moves, float4 sum, float2 uv, WxLight light) {
    float x = sky_row(uv);
    WxPlace place = wx_place(uv, light);
    // The sky behind far cloud, as seen through the air in between.
    float3 behind = sky_gradient(uv.y / tall);

    float2 swirl = float2(
        cloud_shapes.SampleLevel(linear_wrap_u, float3(x * 0.33, uv.y * 0.6, 3), 2).a,
        cloud_shapes.SampleLevel(linear_wrap_u, float3(x * 0.33 + 0.37, uv.y * 0.6 + 0.2, 3), 2).a) - 0.5;

    [branch] if (light.bands > 0.004) {
        float torn = light.closed;
        sum = wx_bands(moves, sum, float2(x, uv.y), light, place, swirl, behind, light.bands, light.bands_low, lerp(1.12, 0.86, torn), lerp(0.10, 0.22, torn), lerp(0.90, 0.80, torn), 0.13);
    }

    // Closed cloud melts into the grey below it.
    float melts = 1.0 - light.closed * lerp(0.40 - 0.25 * light.heavy, 0.80, light.gaps) * smoothstep(0.12, 0.36, uv.y / light.large);

    // What the far bank fades to: its shaded side, and the sky where it melts.
    float3 far = lerp(behind, light.shade * 0.96, saturate(1.6 * melts - 0.6));

    // Closed cloud that rain or snow falls from shows most light and shade right overhead.
    float firm = light.closed * (1.0 - light.gaps) * (1.0 - smoothstep(0.04, 0.17, uv.y / light.large));

    // The far bank first, then the heaps, then the near one.
    for (int j = 0; j < 2; j++) {
        float show = j == 0 ? light.far_bank : light.bank;
        [branch] if (show > 0.004) {
            float scale = j == 0 ? 0.72 : 0.92;
            float2 at = wx_at(x, uv.y, light, scale, j == 0 ? light.far_low : light.bank_low, 0.93, j == 0 ? 1.05 : 1.78, j == 0 ? 0.43 : 0.18);
            at.y += wx_uneven(at, scale, (j == 0 ? 0.03 : 0.065) * (1.0 - light.closed));
            // Far behind the bright domes it is only a soft mass.
            float4 s = wx_boil(at, 1, swirl, 90.0, 0.010, wx_level(scale * light.large) + (j == 0 ? 2.0 * light.huge : 0.0));
            float a = s.a * show * wx_end(at) * melts;
            float3 color = lerp(wx_lit(s, light, place, 0.10 + (0.17 + 0.20 * thunder * day) * firm, 0.90 - 0.17 * firm), far, j == 0 ? 0.55 : 0.30 * light.towers);
            wx_moves(moves, a, j == 0 ? 1.05 : 1.78, scale, light, 0.25 + s.b);
            sum = wx_over(sum, float4(color * a, a));
        }

        // Separate heaps, a far row and a near one. Whole clouds come and go, softly: a cut
        // through one would leave a cliff.
        [branch] if (j == 0 && light.puffs > 0.004) {
            for (int k = 0; k < 3; k++) {
                float scale = k == 0 ? 1.60 : k == 1 ? 1.35 : 1.00;
                float2 at = wx_at(x, uv.y, light, scale, k == 0 ? 0.39 + 0.07 * day : k == 1 ? light.puffs_low : lerp(0.390 - 0.018 * day, 0.33, light.closed), 0.86, k == 0 ? 0.48 : k == 1 ? 1.21 : 1.63, 0.37 + 0.25 * k);
                float3 heap = wx_heap(at.x);
                float patch = cloud_shapes.SampleLevel(linear_wrap_u, float3((x + heap.x * 2.0 * scale * light.large) * 0.19 - drift.x * (k == 0 ? 0.29 : 0.62) + 0.11 + 0.4 * k, 0.2 + 0.3 * k, 3), 3).b;
                float show = smoothstep(0.0, 0.15, light.puffs) * (k == 0 ? 1.0 - light.far_bank : k == 1 ? 1.0 - light.huge : max(light.huge, 1.0 - light.closed)) * smoothstep(0.0, 0.5, 1.2 * light.puffs - light.gaps * (k == 0 ? 1.35 - 1.15 * day : k == 1 ? 0.62 - 0.52 * day * (1.0 - light.closed) : lerp(0.86 - 0.36 * day, 0.25, light.closed)) + 2.6 * light.gaps * (patch - 0.5));
                [branch] if (show > 0.004) {
                    // Under an open sky each hangs at a height of its own.
                    at.y += (k == 2 ? 0.70 : 0.40) * clamp(0.50 - patch, -0.12, 0.25) * (1.0 - light.closed);
                    at.y += wx_uneven(at, scale, k == 0 ? 0.0 : 0.035 * (1.0 - 0.5 * light.closed));
                    float4 s = wx_boil(at, 0, swirl, 90.0, 0.010, wx_level(scale * light.large));
                    float a = s.a * show * wx_end(at) * lerp(heap.z, 1.0, light.closed);
                    // The domes of a dry closed sky stand out bright, all the way down.
                    // Under an open sky they are a nearer row of smaller heaps, which overlaps the other.
                    a *= k == 2 ? lerp(1.0, heap.y * (1.0 - 0.45 * smoothstep(0.14, 0.32, uv.y / light.large)), light.closed) : melts;
                    float back = k == 1 ? 0.12 * (1.0 - light.closed) : 0.0;
                    float3 color = lerp(k == 2 ? wx_lit(s, light, place, lerp(0.02, -0.45, light.closed), lerp(0.84 + 0.10 * day, 1.15, light.closed)) : wx_lit(s, light, place, 0.10 + back, 0.90 + back), behind, k == 0 ? 0.16 : 0.02);
                    wx_moves(moves, a, k == 0 ? 0.48 : k == 1 ? 1.21 : 1.63, scale, light, 0.25 + s.b);
                    sum = wx_over(sum, float4(color * a, a));
                }
            }
        }
    }
    // Towers in front of a thunderstorm, two rows of heaps with bright rims and deep shade.
    [branch] if (light.towers > 0.004) {
        for (int k = 0; k < 2; k++) {
            float scale = k == 0 ? 1.45 : 0.90;
            float2 at = wx_at(x, uv.y, light, scale, k == 0 ? 0.52 : 0.42, 0.86, k == 0 ? 1.12 : 1.81, 0.29 + 0.41 * k);
            float3 heap = wx_heap(at.x);
            float patch = cloud_shapes.SampleLevel(linear_wrap_u, float3((x + heap.x * 2.0 * scale * light.large) * 0.19 - drift.x * 0.62 + 0.33 + 0.4 * k, 0.35 + 0.3 * k, 3), 3).b;
            float show = light.towers * smoothstep(0.34, 0.50, patch);
            [branch] if (show > 0.004) {
                // At very different heights, so that they never stand in a row.
                at.y += 1.30 * clamp(0.53 - patch, -0.08, 0.14);
                float4 s = wx_boil(at, 0, swirl, 90.0, 0.010, wx_level(scale * light.large));
                // Only their heads stand out: from there down they melt into the cloud behind.
                float a = 0.95 * s.a * show * heap.z * (1.0 - smoothstep(0.50, 0.72, at.y)) * (1.0 - smoothstep(0.14, 0.38, uv.y / light.large));
                float3 color = wx_lit(s, light, place, 0.26, 0.90) * (1.0 - 0.34 * smoothstep(0.44, 0.62, at.y));
                wx_moves(moves, a, k == 0 ? 1.12 : 1.81, scale, light, 0.25 + s.b);
                sum = wx_over(sum, float4(color * a, a));
            }
        }
    }
    [branch] if (light.wisps > 0.004) sum = wx_bands(moves, sum, float2(x, uv.y), light, place, swirl, behind, 0.17 * light.wisps, 0.44, 0.80, 0.0, 0.75, 0.57);
    // The clouds are darkest right overhead, except in drizzle and snow.
    float open_top = lerp(0.60 - 0.36 * light.bank, 0.06 + 0.10 * light.bank, saturate(4.0 * day));
    float closed_top = max(max(0.20 * light.heavy, max(0.28 * light.wisps, 0.04 * smoothstep(0.2, 0.5, rain)) * day), 0.26 * thunder * (1.0 - day));
    float shaded = lerp(open_top, closed_top, light.closed) * (1.0 - smoothstep(0.0, lerp(0.17, 0.11, max(day, light.closed)), uv.y / light.large));
    sum.rgb *= 1.0 - float3(1.0, 0.97, 0.85) * shaded;
    moves.inner *= 1.0 - 0.95 * shaded;
    return sum;
}

// Broad soft shafts of light that fan out below the clouds from high above them.
float wx_shafts(float2 uv) {
    float fall = uv.y / tall;
    float across = (uv.x - sun_screen().x) * aspect / (uv.y + 0.45 * tall);
    float rays = sin(across * 9.0 + time * 0.01745329) + 0.7 * sin(across * 21.0 - time * 0.02617994 + 1.3) + 0.4 * sin(across * 37.0 + time * 0.03490659 + 4.0);
    return smoothstep(-0.2, 1.7, rays) * smoothstep(0.12, 0.26, fall) * (1.0 - smoothstep(0.30, 0.72, fall));
}

// Everything that hangs above this share of `light.large`. What is farther down is soft(). Must match
// CLOUDS_REACH in src/render.rs.
float4 clouds(float2 uv, WxLight light, out WxMoves moves) {
    moves.speed = 1.5 * light.large / WX_FASTEST;
    moves.inner = 0.0;
    float x = sky_row(uv);
    float4 sum = 0;
    // Fog this thick hides everything behind it: see the last lines of wx_fog().
    bool seen = fog + haze + smoke + dust < 0.75;

    // High ice cloud: only ever thin, moves slowest.
    [branch] if (seen && cloud_high * (1.0 - light.closed) * (1.0 - light.bank) > 0.004 && uv.y < 0.56 * light.large) {
        // It rises to the right and comes down again, so that it fits onto every monitor.
        float rise = 0.5 + 0.5 * sin((x - 0.89) * 1.2);
        float2 at = float2(x / 3.4 - drift.x * 0.45, uv.y * 0.72 + 0.30 - 0.26 * rise);
        float ice = cloud_shapes.SampleLevel(linear_wrap_u, float3(at, 3), wx_level(1.6)).r;
        float2 at2 = float2(x / 2.6 - drift.x * 0.58 + 0.4, uv.y * 0.75 + 0.24 - 0.22 * rise);
        ice += 0.35 * cloud_shapes.SampleLevel(linear_wrap_u, float3(at2, 3), wx_level(1.4)).r;
        float a = saturate(ice * (0.5 + 1.1 * cloud_high)) * smoothstep(0.0, 0.25, cloud_high);
        a *= 0.80 * (1.0 - light.closed) * (1.0 - light.bank) * (1.0 - smoothstep(0.30 - 0.20 * light.puffs, 0.55 - 0.27 * light.puffs, uv.y / light.large)) * (0.4 + 0.6 * day);
        float2 to_sun = (uv - sun_screen()) * float2(aspect, 1);
        float3 color = max(lerp(cloud_shadow(), cloud_light(), 0.85), sky_stops[3].rgb * 0.95);
        color += cloud_light() * 0.25 * exp(-dot(to_sun, to_sun) * 6.0) * sun_glow;
        sum = float4(color * a, a);
    }

    [branch] if (seen && max(cloud_low, cloud_mid) > 0.0 && uv.y < WX_LOWEST * light.large) sum = wx_layers(moves, sum, uv, light);

    return sum;
}

// What is so soft that a small picture of it will do: shafts of light and curtains of rain below the
// clouds, and the fog in front of both.
float4 soft(float2 uv, WxLight light) {
    float4 sum = 0;
    if (light.shafts > 0.002) sum.rgb += light.bright * light.shafts * wx_shafts(uv);
    return wx_fog(wx_curtains(sum, uv), uv);
}

// Light inside the clouds between strikes. Somewhere in the whole picture, like the bolt, so that no
// monitor's edge cuts it off.
float3 wx_inner_light(float2 uv, float3 flicker) {
    float2 off = float2((uv.x - flicker.x) * aspect, uv.y - flicker.y);
    return float3(0.62, 0.68, 0.80) * (flicker.z * exp(-dot(off, off) * 14.0));
}
