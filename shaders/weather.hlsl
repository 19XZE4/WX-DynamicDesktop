// Clouds. Fog is in fog.hlsl; rain, snow and lightning are in precipitation.hlsl.
// Owner: see PARTS.md.
//
// The clouds are photographs of simulated ones (tools/cloudbake), lit here with the light
// of the moment. Everything follows from `time` and `drift`; nothing is remembered.
//
// Slices of cloud_shapes: 0 separate heaps, 1 a closed bank, 2 torn streaks. In these,
// r is light from the upper left, g from the upper right, b open sky light, a coverage.
// Slice 3 is four maps: r high ice cloud, g fog, b patchiness, a swirl.

// ---- Clouds ----------------------------------------------------------------------------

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

    sum = wx_curtains(sum, uv);
    sum = wx_fog(sum, uv);
    sum = wx_strike_glow(sum);
    // Half a step of noise: this goes into an 8-bit texture and is then enlarged.
    return sum + (dither_noise(uv * size) - 0.5) / 255.0 * step(0.004, sum.a);
}
