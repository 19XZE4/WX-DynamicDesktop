// Fog, haze, smoke and dust. Drawn into a small texture of its own, being soft, and laid
// over the finished clouds. Owner: see PARTS.md.
//
// All four are one picture in different colours, as in Apple's: a gradient, with soft banks
// over the upper two thirds that slide to the left, the lower ones faster. The colours and
// speeds are measured from recordings (project memory, weather-effects). Behind haze and
// smoke the sun still shows.
// `air` starts again after 10, so a texture may only move by whole tenths of it.

// Colours at four heights, from the top of the screen to the bottom.
static const float4 WX_AIR_AT = float4(0.0, 0.37, 0.68, 1.0);
static const float3 WX_AIR_DAY[4][4] = {
    { float3(0.500, 0.540, 0.608), float3(0.498, 0.532, 0.590), float3(0.380, 0.414, 0.476), float3(0.345, 0.378, 0.435) },
    { float3(0.785, 0.735, 0.685), float3(0.782, 0.770, 0.752), float3(0.604, 0.630, 0.632), float3(0.478, 0.516, 0.522) },
    { float3(0.690, 0.692, 0.750), float3(0.686, 0.668, 0.694), float3(0.478, 0.444, 0.462), float3(0.376, 0.312, 0.300) },
    { float3(0.722, 0.648, 0.582), float3(0.666, 0.592, 0.532), float3(0.566, 0.482, 0.424), float3(0.545, 0.440, 0.376) },
};
static const float3 WX_AIR_NIGHT[4][4] = {
    { float3(0.176, 0.208, 0.271), float3(0.235, 0.267, 0.325), float3(0.160, 0.186, 0.243), float3(0.145, 0.176, 0.239) },
    { float3(0.133, 0.130, 0.126), float3(0.231, 0.224, 0.218), float3(0.190, 0.186, 0.180), float3(0.153, 0.145, 0.137) },
    { float3(0.150, 0.146, 0.150), float3(0.216, 0.204, 0.206), float3(0.170, 0.158, 0.158), float3(0.138, 0.116, 0.112) },
    { float3(0.169, 0.157, 0.149), float3(0.216, 0.192, 0.174), float3(0.163, 0.147, 0.131), float3(0.157, 0.137, 0.125) },
};

// A bank of fog: `wide` is one turn of the texture in units of the shorter side, `speed` how many of
// them pass while `air` grows by one. Pressed flat, as Apple's are.
float wx_bank(float2 at, float wide, float speed, float2 from) {
    float2 p = float2(at.x / wide + air * speed, at.y * 1.25 / wide) + from;
    p.y = 1.0 - abs(1.0 - 2.0 * frac(p.y * 0.5));   // back and forth: the texture ends there
    // The level whose texels are the size of the pixels drawn here.
    float level = max(0.0, log2(1536.0 / (wide * min(size.x, size.y))));
    return cloud_shapes.SampleLevel(linear_wrap_u, float3(p, 3), level).g;
}

// The even colour of the air at the four heights, the same for every pixel.
struct WxAir {
    float3 top, upper, lower, bottom;
};

WxAir wx_air() {
    float4 parts = float4(fog, haze, smoke, dust);
    parts /= max(dot(parts, 1.0), 0.004);
    // It stays bright until the sun is well down.
    float bright = pow(saturate(day), 0.6);
    float3 stops[4];
    for (int s = 0; s < 4; s++) {
        stops[s] = 0;
        for (int k = 0; k < 4; k++) stops[s] += parts[k] * lerp(WX_AIR_NIGHT[k][s], WX_AIR_DAY[k][s], bright);
    }
    WxAir air_colors;
    air_colors.top = stops[0];
    air_colors.upper = stops[1];
    air_colors.lower = stops[2];
    air_colors.bottom = stops[3];
    return air_colors;
}

float4 wx_fog(float4 sum, float2 uv, WxAir air_colors) {
    float4 parts = float4(fog, haze, smoke, dust);
    float total = dot(parts, 1.0);
    if (total <= 0.004) return sum;
    parts /= total;
    float down = uv.y / tall;
    float2 at = float2(sky_row(uv), uv.y);
    // Each condition starts elsewhere, so that they do not share the same shapes.
    at.x += dot(parts, float4(0.0, 1.1, 2.3, 3.4));

    float bright = pow(saturate(day), 0.6);
    float3 color = lerp(air_colors.top, air_colors.upper, smoothstep(-0.05, WX_AIR_AT.y, down));
    color = lerp(color, air_colors.lower, smoothstep(WX_AIR_AT.y - 0.02, WX_AIR_AT.z + 0.05, down));
    color = lerp(color, air_colors.bottom, smoothstep(WX_AIR_AT.z - 0.12, WX_AIR_AT.w + 0.1, down));

    // Banks: a far one high up, and a near one that hangs lower and passes faster. The small
    // tufts on both ride along with them.
    float2 bend = cloud_shapes.SampleLevel(linear_wrap_u, float3(at.x / 1.7 + air * 1.3, at.y / 1.7 + 0.1, 3), 2).ba - 0.5;
    bend *= float2(0.05, 0.04);
    float far = 0.62 * wx_bank(at, 1.5, 4.1, float2(0.0, 0.05) + bend)
        + 0.38 * wx_bank(at, 0.75, 8.2, float2(0.21, 0.02) + bend) - 0.5;
    float near = 0.62 * wx_bank(at, 1.3, 9.2, float2(0.43, 0.10) - bend)
        + 0.38 * wx_bank(at, 0.65, 18.4, float2(0.67, -0.20) - bend) - 0.5;
    // Brighter tufts stand out more than darker gaps.
    far *= far > 0.0 ? 1.35 : 0.85;
    near *= near > 0.0 ? 1.35 : 0.85;
    // No edge below: the near bank thins out over a third of the screen, unevenly.
    float hang = 0.62 + 0.22 * far;
    float high = 1.0 - smoothstep(0.25, 0.65, down);
    float low = smoothstep(0.02, 0.34, down) * (1.0 - smoothstep(hang - 0.28, hang + 0.16, down));
    float bank = far * high * 0.8 + near * low;
    color *= 1.0 + bank * dot(parts, float4(0.50, 0.28, 0.40, 0.34)) * lerp(1.25, 1.0, bright);

    // The sun, seen through haze and smoke.
    float shows = (parts.y + parts.z) * smoothstep(0.35, 0.85, day);
    if (shows > 0.0) {
        float2 to_sun = (uv - sun_screen()) * float2(aspect, 1);
        float d = dot(to_sun, to_sun) * (1.0 - 0.5 * bank);
        // The lens gives the glare a few blunt points.
        float points = 1.0 + 0.09 * cos(7.0 * atan2(to_sun.y, to_sun.x + 1e-5) + 0.6);
        color = lerp(color, float3(0.86, 0.75, 0.66), shows * 0.45 * exp(-d * 18.0));
        color = lerp(color, float3(0.95, 0.80, 0.65), shows * 0.70 * exp(-d * 80.0));
        color = lerp(color, float3(1.00, 0.93, 0.84), shows * saturate(1.6 * exp(-d * 340.0 * points)));
    }

    float a = smoothstep(0.0, 0.75, total);
    return wx_over(sum, float4(color * a, a));
}
