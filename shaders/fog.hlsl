// Fog, haze, smoke and dust. Drawn into a small texture of its own, being soft, and laid
// over the finished clouds. Owner: see PARTS.md.
//
// All four are one picture in different colours, as in Apple's: a gradient, with soft banks
// over the upper two thirds that slide to the left, and a thinner sheet that crosses the lower
// ones about three times as fast. Everything here is fitted to Apple's: docs/APPLE-FOG.md.
// `air` and `wisps` start again after 10, so a texture may only move by whole tenths of them.

// Rows: fog, haze, smoke, dust. Each has 11 control points of a curve from the top of the
// screen to the bottom. By day: colour, and how much the banks stand out from it. By night:
// colour, and how much of the banks is the fast sheet, the same by day.
static const float4 WX_AIR_DAY[4][11] = {
    {
        float4(0.414, 0.446, 0.510, 0.0026), float4(0.513, 0.565, 0.622, 0.0107), float4(0.489, 0.535, 0.599, 0.0063),
        float4(0.463, 0.502, 0.555, 0.0286), float4(0.551, 0.593, 0.644, 0.0202), float4(0.402, 0.441, 0.494, 0.0294),
        float4(0.387, 0.428, 0.481, 0.0176), float4(0.358, 0.398, 0.452, -0.0060), float4(0.351, 0.390, 0.444, 0.0042),
        float4(0.348, 0.388, 0.433, -0.0053), float4(0.344, 0.380, 0.449, 0.0176),
    },
    {
        float4(0.808, 0.746, 0.682, -0.0890), float4(0.774, 0.734, 0.682, 0.0358), float4(0.783, 0.740, 0.683, -0.0141),
        float4(0.781, 0.748, 0.705, 0.0525), float4(0.812, 0.813, 0.788, 0.0126), float4(0.721, 0.734, 0.728, 0.0049),
        float4(0.640, 0.663, 0.658, 0.0164), float4(0.575, 0.602, 0.598, -0.0052), float4(0.521, 0.558, 0.561, 0.0035),
        float4(0.464, 0.499, 0.496, -0.0043), float4(0.426, 0.459, 0.468, 0.0143),
    },
    {
        float4(0.711, 0.738, 0.734, 0.0105), float4(0.683, 0.690, 0.739, 0.0100), float4(0.685, 0.684, 0.702, 0.0162),
        float4(0.687, 0.681, 0.694, 0.0526), float4(0.734, 0.727, 0.741, 0.0133), float4(0.576, 0.568, 0.585, 0.0339),
        float4(0.502, 0.484, 0.500, 0.0231), float4(0.446, 0.409, 0.418, -0.0097), float4(0.408, 0.357, 0.345, 0.0067),
        float4(0.365, 0.298, 0.281, -0.0084), float4(0.347, 0.266, 0.229, 0.0277),
    },
    {
        float4(0.600, 0.544, 0.465, -0.0137), float4(0.729, 0.664, 0.589, 0.0131), float4(0.712, 0.648, 0.580, 0.0173),
        float4(0.652, 0.585, 0.519, 0.0173), float4(0.690, 0.626, 0.563, 0.0152), float4(0.593, 0.524, 0.460, 0.0121),
        float4(0.569, 0.496, 0.433, 0.0095), float4(0.563, 0.481, 0.412, -0.0028), float4(0.544, 0.460, 0.388, 0.0021),
        float4(0.543, 0.445, 0.380, -0.0027), float4(0.531, 0.444, 0.349, 0.0091),
    },
};
// Smoke at night is a guess, for want of a recording.
static const float4 WX_AIR_NIGHT[4][11] = {
    {
        float4(0.200, 0.216, 0.276, 0.1635), float4(0.175, 0.201, 0.265, -0.0422), float4(0.197, 0.227, 0.287, 0.0157),
        float4(0.217, 0.242, 0.306, 0.1648), float4(0.266, 0.297, 0.356, 0.0817), float4(0.204, 0.227, 0.281, 0.4043),
        float4(0.156, 0.175, 0.233, -0.0123), float4(0.160, 0.183, 0.237, 0.0053), float4(0.149, 0.166, 0.224, -0.0039),
        float4(0.157, 0.179, 0.229, 0.0049), float4(0.143, 0.152, 0.224, -0.0162),
    },
    {
        float4(0.141, 0.135, 0.125, -0.0778), float4(0.111, 0.104, 0.096, 0.0269), float4(0.165, 0.156, 0.149, -0.0303),
        float4(0.222, 0.215, 0.207, 0.1274), float4(0.250, 0.241, 0.233, 0.0568), float4(0.238, 0.240, 0.232, 0.5874),
        float4(0.202, 0.202, 0.192, -0.1233), float4(0.173, 0.173, 0.165, 0.0543), float4(0.138, 0.139, 0.129, -0.0377),
        float4(0.123, 0.121, 0.116, 0.0471), float4(0.104, 0.111, 0.091, -0.1563),
    },
    {
        float4(0.131, 0.137, 0.136, 0.0310), float4(0.105, 0.102, 0.106, -0.0058), float4(0.151, 0.149, 0.155, -0.0044),
        float4(0.201, 0.200, 0.204, 0.0918), float4(0.245, 0.235, 0.235, 0.0856), float4(0.203, 0.200, 0.197, 0.1284),
        float4(0.177, 0.169, 0.165, -0.0224), float4(0.155, 0.144, 0.138, 0.0092), float4(0.122, 0.110, 0.099, -0.0063),
        float4(0.110, 0.094, 0.088, 0.0078), float4(0.100, 0.091, 0.068, -0.0259),
    },
    {
        float4(0.202, 0.159, 0.133, -0.2449), float4(0.141, 0.126, 0.130, 0.0855), float4(0.210, 0.192, 0.179, -0.0977),
        float4(0.221, 0.195, 0.183, 0.4380), float4(0.235, 0.207, 0.190, 0.4774), float4(0.192, 0.166, 0.143, 0.7671),
        float4(0.173, 0.150, 0.129, 0.1235), float4(0.159, 0.143, 0.132, -0.0574), float4(0.138, 0.122, 0.110, 0.0397),
        float4(0.141, 0.127, 0.115, -0.0496), float4(0.152, 0.129, 0.118, 0.1642),
    },
};

// How much the banks stand out by night, next to by day.
static const float4 WX_AIR_NIGHT_BANKS = float4(0.60, 0.36, 0.47, 0.80);

// The curves at one height: `down` is 0 at the top, 1 at the bottom. Alpha is how much the banks
// stand out.
float4 wx_air_at(float4 parts, float down, float bright, out float quick) {
    float at = saturate(down) * 8.0;
    int from = min((int)at, 7);
    float f = at - from;
    float g = 1.0 - f;
    float4 weights = float4(g * g * g, (3.0 * f - 6.0) * f * f + 4.0, (3.0 * g - 6.0) * g * g + 4.0, f * f * f) / 6.0;
    float4 day_side = 0;
    float4 night_side = 0;
    for (int i = 0; i < 4; i++) {
        for (int k = 0; k < 4; k++) {
            float share = weights[i] * parts[k];
            day_side += share * WX_AIR_DAY[k][from + i];
            night_side += share * WX_AIR_NIGHT[k][from + i];
        }
    }
    quick = saturate(night_side.a);
    return float4(lerp(night_side.rgb, day_side.rgb, bright), max(0.0, day_side.a) * lerp(dot(parts, WX_AIR_NIGHT_BANKS), 1.0, bright));
}

// Banks of fog, 0 on average: `wide` is one turn of the texture in units of the shorter side,
// `turns` how many of them have passed.
float wx_bank(float2 at, float wide, float turns, float2 from) {
    float2 p = float2(at.x / wide + turns, at.y / wide) + from;
    p.y = 1.0 - abs(1.0 - 2.0 * frac(p.y * 0.5));   // back and forth: the texture ends there
    // The level whose texels are the size of the pixels drawn here.
    float level = max(0.0, log2(1536.0 / (wide * size.y / tall)));
    return cloud_shapes.SampleLevel(linear_wrap_u, float3(p, 3), level).g - 0.495;
}

float4 wx_fog(float4 sum, float2 uv) {
    float4 parts = float4(fog, haze, smoke, dust);
    float total = dot(parts, 1.0);
    if (total <= 0.004) return sum;
    parts /= total;
    float down = uv.y / tall;
    float2 at = float2(sky_row(uv), uv.y);
    // Each condition starts elsewhere, so that they do not share the same shapes.
    at.x += dot(parts, float4(0.0, 1.1, 2.3, 3.4));

    // It stays bright until the sun is well down.
    float bright = pow(saturate(day), 0.6);
    float quick;
    float4 curve = wx_air_at(parts, down, bright, quick);

    // At fog's pace these pass at 0.018, 0.022 and 0.061 of the shorter side a second.
    float bank = 0;
    [branch] if (curve.a > 0.0005) {
        float high = 0.70 * wx_bank(at, 0.80, air * 8.5, float2(0.11, 0.14)) + 0.50 * wx_bank(at, 0.40, air * 17.0, float2(0.11, 1.5));
        float low = 0.85 * wx_bank(at, 1.10, air * 7.7, float2(0.43, 0.18)) + 0.45 * wx_bank(at, 0.55, air * 15.4, float2(0.43, -0.273));
        float thin = 0.75 * wx_bank(at, 0.90, wisps * 26.0, float2(0.67, 0.14)) + 0.80 * wx_bank(at, 0.45, wisps * 52.0, float2(0.67, -0.333));
        float slow = lerp(high, low, smoothstep(0.12, 0.32, down));
        bank = (slow * sqrt(1.0 - quick) + thin * sqrt(quick)) / 0.12;
        // Pale tufts stand out more than the gaps between them.
        bank *= bank > 0.0 ? 1.15 : 0.9;
    }
    // Pale cloud over the gradient: the same amount more of every colour.
    float3 color = curve.rgb + bank * curve.a;

    // The sun, seen through haze and smoke: pale in the middle, and redder the farther out.
    float shows = (parts.y + parts.z) * smoothstep(0.35, 0.85, day);
    [branch] if (shows > 0.0) {
        float2 to_sun = (uv - sun_screen()) * float2(aspect, 1);
        float d = dot(to_sun, to_sun);
        float smoky = parts.z / (parts.y + parts.z);
        float3 glare = lerp(float3(0.220, 0.200, 0.165), float3(0.286, 0.220, 0.098), smoky);
        color += shows * glare * exp(-d * lerp(float3(111, 193, 308), float3(83, 149, 400), smoky));
    }

    float a = smoothstep(0.0, 0.75, total);
    return wx_over(sum, float4(saturate(color) * a, a));
}
