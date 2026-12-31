// Clouds. Fog is in fog.hlsl; rain, snow and lightning are in precipitation.hlsl.
// Owner: see PARTS.md.
//
// The clouds are photographs of simulated ones (tools/cloudbake), lit here with the light
// of the moment. Everything follows from `time` and `drift`; nothing is remembered.
//
// Slices of cloud_shapes: 0 broad torn patches, 1 heaped storm cloud, 2 flat bands. In these,
// r is light from the upper left, g from the upper right, b open sky light, a coverage.
// Slice 4 is puffy white heaps, in the same way. Slice 3 is four maps: r high ice cloud, g fog, b patchiness, a swirl.

// ---- Clouds ----------------------------------------------------------------------------

// `drift` starts over at 100, so everything it moves goes a whole number of hundredths of a
// texture for each unit of it. Then the jump cannot be seen.

// Every read names its mip level, so that reads can sit inside branches: a layer costs
// nothing where it does not show. `scale` is how high a texture is drawn, in units of the shorter side.
float wx_level(float scale) {
    return max(0.0, log2(768.0 * tall / (scale * size.y)));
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

// Turns a texture reading into lit cloud. `flat` 0 keeps the full contrast.
float3 wx_lit(float4 shape, float2 uv, float flat) {
    float2 to_sun = (uv - sun_screen()) * float2(aspect, 1);
    float side = smoothstep(-0.7, 0.7, to_sun.x);
    float sun = lerp(shape.g, shape.r, side);
    // Never the full range: there is always air, and light from the rest of the sky.
    sun = 0.16 + 0.84 * smoothstep(0.08, 0.86, sun);
    sun = lerp(sun, 0.26 + 0.42 * shape.b + 0.18 * sun, flat);
    // Under a closed sky the light has come through cloud, and takes on its slate tint.
    float3 bright = cloud_light(), shade = cloud_shadow();
    float closed_sky = smoothstep(0.55, 0.95, cloud_low);
    // After sunset and at night cloud still catches the glow of the sky low down.
    float3 low_sky = lerp(dot(sky_stops[3].rgb, 0.333), sky_stops[3].rgb, 0.80);
    bright = max(bright, low_sky + 0.045 + 0.09 * (1.0 - day) * max(closed_sky, rain));
    // In the dark even the shaded side is a little lighter than the sky behind it.
    shade = lerp(shade, sky_gradient(0.30) * lerp(lerp(1.20, 0.90, smoothstep(0.25, 0.55, dot(bright, 0.333))), 0.90, closed_sky) + 0.03, 1.0 - day);
    bright *= 1.0 - (0.16 * closed_sky + 0.16 * thunder + 0.12 * rain) * day;
    // After sunset and before sunrise the light comes from below the horizon: salmon where it
    // lands, violet where it does not. This is brighter than anything else in the sky.
    float low_light = saturate((0.80 - day) * 2.5) * saturate(sun_glow * 5.0 + 2.0 * saturate(day * 5.0) * (1.0 - closed_sky)) * (1.0 - 0.75 * closed_sky);
    bright = lerp(bright, max(bright, float3(0.86, 0.57, 0.55)), 0.88 * low_light);
    shade = lerp(shade, lerp(float3(0.27, 0.21, 0.37), float3(0.42, 0.34, 0.50), saturate(day * 2.0)), 0.75 * low_light);
    // Open night cloud is violet-grey and even; under a storm it is charcoal with lit edges.
    float dark = (1.0 - saturate(day * 8.0)) * (1.0 - low_light);
    bright = lerp(bright, lerp(bright, shade, 0.20) + float3(0.050, 0.026, 0.056), dark * (1.0 - closed_sky));
    shade += float3(0.030, 0.016, 0.040) * dark * (1.0 - closed_sky);
    bright = lerp(bright, dot(bright, 0.333) * float3(1.03, 1.22, 1.46), dark * closed_sky);
    shade = lerp(shade, dot(shade, 0.333) * float3(0.70, 0.79, 0.95), dark * closed_sky);
    float tint = (1.0 - dark) * 0.6 * saturate(flat + 0.5 * closed_sky);
    float3 slate = sky_gradient(0.5);
    float grey = dot(bright, float3(0.30, 0.59, 0.11));
    bright = lerp(bright, grey * lerp(1.0, slate / max(dot(slate, 0.333), 0.02), 0.80), tint);
    shade = lerp(shade, dot(shade, 0.333) * slate / max(dot(slate, 0.333), 0.02), 0.8 * tint);
    // By day the shaded side is pale grey: white cloud lit by its neighbours.
    float open_day = day * (1.0 - flat);
    shade = lerp(shade, dot(shade, 0.333) * float3(0.72, 0.74, 0.94) + 0.36 * bright, 0.85 * open_day);
    bright = lerp(bright, float3(0.93, 0.93, 0.97), 0.7 * smoothstep(0.5, 1.0, open_day));
    float3 color = lerp(shade, bright, sun);
    color *= 0.72 + 0.34 * shape.b;
    // A closed sky is brightest where the sun is behind it, wherever it is thin.
    float2 to_break = (uv - float2(sun_screen().x, 0.16)) * float2(aspect, 1);
    color += bright * day * closed_sky * (1.0 - snow) * (0.18 + 0.30 * thunder) * sun * exp(-dot(to_break, to_break) * 7.0);
    // Thin cloud glows where the sun is behind it.
    float near_sun = exp(-dot(to_sun, to_sun) * 7.0) * sun_glow;
    color += cloud_light() * near_sun * (0.05 + 0.50 * saturate(1.0 - shape.a));
    return color;
}

float4 clouds(float2 uv) {
    float x = sky_row(uv);
    float4 sum = 0;

    // Weather darkens the cloud itself, as well as the sky that stage 2 has darkened.
    float wet = max(max(rain, 0.55 * snow), thunder);
    float closed = smoothstep(0.55, 0.95, cloud_low);
    float dull = max(closed * 0.35, max(saturate(wet * 1.6) * 0.45, saturate(snow * 2.0) * 0.80));
    float3 flicker = wx_flicker();
    // In the row of sky, so that no monitor's edge cuts it off. Others get one of their own, far
    // enough along that the main one never sees it.
    float main_wide = 2.0 * (middle.x + left);
    float2 to_flicker = float2(x - flicker.x * main_wide, uv.y - flicker.y);
    to_flicker.x -= round(to_flicker.x / (main_wide + 1.2)) * (main_wide + 1.2);
    float inner = flicker.z * exp(-dot(to_flicker, to_flicker) * 14.0);
    float3 flash = float3(0.62, 0.68, 0.80);

    // High ice cloud: only ever thin, moves slowest.
    [branch] if (cloud_high > 0.004 && uv.y < 0.85) {
        // It rises to the right and comes down again, so that it fits onto every monitor.
        float rise = 0.5 + 0.5 * sin((x - 0.89) * 1.2);
        float2 at = float2(x / 3.4 - drift.x * 0.18, uv.y * 0.72 + 0.30 - 0.26 * rise);
        float ice = cloud_shapes.SampleLevel(linear_wrap_u, float3(at, 3), wx_level(1.6)).r;
        float2 at2 = float2(x / 2.6 - drift.x * 0.31 + 0.4, uv.y * 0.75 + 0.24 - 0.22 * rise);
        ice += 0.35 * cloud_shapes.SampleLevel(linear_wrap_u, float3(at2, 3), wx_level(1.4)).r;
        float a = saturate(ice * (0.5 + 1.1 * cloud_high)) * smoothstep(0.0, 0.25, cloud_high);
        a *= 0.80 * (1.0 - closed) * (1.0 - smoothstep(0.45, 0.85, uv.y));
        float2 to_sun = (uv - sun_screen()) * float2(aspect, 1);
        float3 color = max(lerp(cloud_shadow(), cloud_light(), 0.85), sky_stops[3].rgb * 0.95);
        color += cloud_light() * 0.25 * exp(-dot(to_sun, to_sun) * 6.0) * sun_glow;
        sum = float4(color * a, a);
    }

    float2 swirl = float2(
        cloud_shapes.SampleLevel(linear_wrap_u, float3(x * 0.33, uv.y * 0.6, 3), 2).a,
        cloud_shapes.SampleLevel(linear_wrap_u, float3(x * 0.33 + 0.37, uv.y * 0.6 + 0.2, 3), 2).a) - 0.5;

    // Flat torn bands: all there is of a lightly clouded sky, and the back of a fuller one.
    float puffy = smoothstep(0.50, 0.90, day) * (1.0 - closed);
    float full = smoothstep(0.12, 0.60, cloud_low);
    float bands = max(cloud_mid, smoothstep(0.0, 0.35, cloud_low) * (1.0 - 0.45 * puffy * full)) * (1.0 - closed);
    [branch] if (bands > 0.004 && uv.y < 0.66) {
        float scale = 1.12;
        float2 at = float2(x / (2.0 * scale) - drift.x * 0.64 + 0.13, uv.y / scale + 0.16);
        float patch = cloud_shapes.SampleLevel(linear_wrap_u, float3(x * 0.23 - drift.x * 0.42 + 0.2, at.y, 3), 3).b;
        float4 s = wx_boil(at, 2, swirl, 48.0, 0.016, wx_level(scale));
        float a = s.a * smoothstep(0.0, 0.9, bands + 1.2 * (patch - 0.5));
        a *= (1.0 - smoothstep(0.46, 0.66, uv.y)) * 0.92;
        float3 color = lerp(wx_lit(s, uv, dull), sky_gradient(uv.y / tall), 0.16);
        sum = wx_over(sum, float4(color * a, a));
    }

    // By day the fuller cloud is puffy white heaps, in a far row and a near one. Towards dusk
    // they give way to the broad patches.
    [branch] if (puffy * full > 0.004 && uv.y < 0.66) {
        for (int k = 0; k < 2; k++) {
            float scale = k == 0 ? 0.90 : 1.25;
            float2 at = float2(x / (2.0 * scale) - drift.x * (k == 0 ? 0.89 : 0.82) + (k == 0 ? 0.37 : 0.62),
                uv.y / scale + (k == 0 ? 0.17 : 0.20));
            float patch = cloud_shapes.SampleLevel(linear_wrap_u, float3(x * 0.19 - drift.x * 0.35 + 0.11 + 0.4 * k, at.y * 0.4, 3), 3).b;
            float show = puffy * smoothstep(0.0, 0.6, (k == 0 ? 1.7 * full - 1.0 : 1.1 * full - 0.12) + 1.7 * (patch - 0.5));
            [branch] if (show > 0.004) {
                float4 s = wx_boil(at, 4, swirl, 40.0 + 10.0 * k, 0.010, wx_level(scale));
                float a = s.a * show * (1.0 - smoothstep(0.48, 0.66, uv.y)) * 0.97;
                float3 color = lerp(wx_lit(s, uv, dull), sky_gradient(uv.y / tall), k == 0 ? 0.18 : 0.03);
                sum = wx_over(sum, float4(color * a, a));
            }
        }
    }

    // Broad torn patches, a far layer and a near one.
    float patches = smoothstep(0.10, 0.70, cloud_low) * (1.0 - closed) * (1.0 - puffy);
    [branch] if (patches > 0.004 && uv.y < 0.72) {
        for (int i = 0; i < 2; i++) {
            float scale = i == 0 ? 1.10 : 1.55;
            float2 at = float2(x / (2.0 * scale) - drift.x * (i == 0 ? 0.73 : 0.66) + (i == 0 ? 0.57 : 0.05),
                uv.y / scale + (i == 0 ? 0.14 : 0.22));
            float patch = cloud_shapes.SampleLevel(linear_wrap_u, float3(x * 0.19 - drift.x * 0.35 + 0.31 + 0.3 * i, at.y * 0.6, 3), 3).b;
            // The map of where clouds are repeats at a length of its own, so no two repeats
            // of the texture look the same.
            // Whole clouds come and go, softly: a cut through one would leave a cliff.
            float show = smoothstep(-0.1, 0.7, (i == 0 ? 1.5 * patches - 0.6 : 1.3 * patches) + 1.1 * (patch - 0.5));
            [branch] if (show > 0.004) {
                float4 s = wx_boil(at, 0, swirl, 30.0 + 10.0 * i, 0.012, wx_level(scale));
                float a = s.a * show * (1.0 - smoothstep(0.50, 0.72, uv.y)) * 0.96;
                float3 color = lerp(wx_lit(s, uv, dull), sky_gradient(uv.y / tall), i == 0 ? 0.22 : 0.06);
                sum = wx_over(sum, float4(color * a, a));
            }
        }
    }

    // A closed sky, over an even layer that hides what is left of the blue. In rain and
    // storms it is heaped and heavy, otherwise soft and flat.
    [branch] if (closed > 0.004 && uv.y < 0.70) {
        float veil = closed * 0.90 * (1.0 - smoothstep(0.12, 0.66, uv.y));
        float3 slate = sky_gradient(0.5);
        slate /= max(dot(slate, 0.333), 0.02);
        float3 base = lerp(cloud_shadow(), cloud_light(), lerp(0.34, 0.22, max(rain, thunder)));
        base = lerp(base, dot(base, 0.333) * slate, 0.7) + flash * inner * 0.6;
        sum = wx_over(sum, float4(base * veil, veil));
        float heavy = smoothstep(0.15, 0.60, max(rain, thunder));
        for (int j = 0; j < 3; j++) {
            float show = j == 0 ? 0.80 : (j == 1 ? 1.0 - heavy : heavy);
            [branch] if (show > 0.004) {
                float scale = j == 0 ? 1.05 : (j == 1 ? 1.15 : 1.45);
                float2 at = float2(x / (2.0 * scale) - drift.x * (j == 0 ? 0.68 : (j == 1 ? 0.93 : 0.74)) + (j == 0 ? 0.43 : 0.18),
                    uv.y / scale + (j == 0 ? 0.18 : (j == 1 ? 0.12 : 0.16)));
                float4 s = wx_boil(at, j == 0 ? 0 : (j == 1 ? 2 : 1), swirl, 36.0 + 12.0 * min(j, 1), 0.014, wx_level(scale));
                float a = s.a * closed * show;
                // Ragged below: cloud thins into the rain under it.
                a *= 1.0 - smoothstep(0.26, 0.66, uv.y + 0.12 * (1.0 - s.b));
                float3 color = wx_lit(s, uv, dull);
                color = lerp(color, base, j == 0 ? 0.35 : 0.08);
                color += flash * inner * (0.25 + s.b);
                sum = wx_over(sum, float4(color * a, a));
            }
        }
    }

    sum = wx_curtains(sum, uv);
    sum = wx_fog(sum, uv);
    sum = wx_strike_glow(sum);
    // Half a step of noise: this goes into an 8-bit texture and is then enlarged.
    return sum + (dither_noise(uv * size) - 0.5) / 255.0 * step(0.004, sum.a);
}
