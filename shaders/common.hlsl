// Shared by every shader. Must match `Uniforms` in src/render.rs, 16 bytes a row.
// Owner: the skeleton. Ask before changing the layout.

cbuffer Scene : register(b0) {
    float2 size;        // of the whole picture in pixels; one monitor may show only a part of it
    float time;         // seconds of animation; stops while paused, wraps every hour
    float aspect;       // width of the picture, in units of its shorter side

    float3 sun_dir;     // unit vector: x = right of view, y = up, z = into the view
    float sun_alt;      // degrees above the horizon
    float3 moon_dir;
    float moon_phase;   // 0 new, 0.5 full, 1 new again

    float cloud_low;    // all amounts are 0 to 1
    float cloud_mid;
    float cloud_high;
    float fog;

    float rain;
    float snow;
    float thunder;
    float by_clock;     // 0 to 1: how much of the lightning that strikes every now and then shows

    float2 drift;       // how far the clouds have moved; use this, not wind * time,
    float2 wind;        // because it starts over at 100. x = to the right, so it is negative

    float lightning;    // 0 to 1: how brightly. 0 when flashes are off or the sky stands still
    float struck;       // seconds since an extra strike set out, negative for none
    float tall;         // height of the picture, in the same units as `aspect`
    float left;         // added to x where textures are read, so that two skies differ

    float haze;         // with smoke and dust, laid over the clouds by fog.hlsl
    float smoke;
    float dust;
    float air;          // how far its banks have moved: 0 to 10, then from 0 again

    float2 corner;      // of this monitor in the picture, in pixels from its top left
    float2 part;        // size of this monitor, in pixels

    float sleet;        // how much of the rain is sleet, 0 to 1
    float hail;         // an amount; takes the place of rain
    float wisps;        // like `air`, for the thin fast sheet that crosses the banks
    float points;       // at how many points each pixel is worked out: 1, or 4 to supersample it
};

// How the clouds of this moment are put together from two pictures of them, see `Clouds` in
// src/render.rs. Rows and lengths are in pixels.
cbuffer Between : register(b2) {
    float2 cloud_picture;   // size of each picture, with a margin on either side
    float cloud_scale;      // its pixels for each one drawn now
    float cloud_margin;
    float cloud_rows;       // how far down the clouds reach here
    float later;            // 0 to 1: how much of the later picture
    float2 drift_since;     // how far drift.x is now from each picture's
    float white;            // brightness of white for a screen that takes more than 8 bits, or 0
    float soft_shown;       // 1 when there is anything in soft_texture
    float2 spare_between;
};

Texture2D clouds_texture : register(t0);        // the finished clouds, the earlier picture
Texture2DArray cloud_shapes : register(t1);     // from src/weather.rs
Texture2D soft_texture : register(t2);          // the finished fog, haze, smoke, dust and rain curtains
Texture2D clouds_later : register(t3);
Texture2D moves_texture : register(t4);         // what ps_clouds says about each of the two
Texture2D moves_later : register(t5);
Texture2D sun_texture : register(t6);           // the finished light of the sun
SamplerState linear_clamp : register(s0);
SamplerState linear_wrap_u : register(s1);      // wraps sideways, clamps up and down

// Lengths are in units of a monitor's shorter side, so that everything is as large on a
// vertical monitor as on the one next to it, and in a picture across several (src/span.rs). In clouds(), wx_fog() and precipitation() uv.x
// runs from 0 to 1 and uv.y from 0 to `tall`: 1 on a wide screen, 1.78 on a vertical one, 2 on
// two wide ones above each other.
// For the colour of the sky at a pixel use sky_gradient(uv.y / tall).

// Read textures here. Reaches past 10. Then subtract the wind
// as drift.x times a whole number of hundredths, never times `aspect`: drift.x starts over at
// 100, which must not show, and wind has to be as fast on every monitor.
float sky_row(float2 uv) {
    return uv.x * aspect + left;
}

// Four points spread over a pixel, none in line with another, in pixels from its middle.
static const float2 POINTS[4] = { float2(-0.125, -0.375), float2(0.375, -0.125), float2(-0.375, 0.125), float2(0.125, 0.375) };

float wx_hash(float n) {
    return frac(sin(n * 12.9898) * 43758.5453);
}

// Every colour in the app was measured in frames of screen recordings. Those hold brightness as
// television does (BT.709), which is darker than the same colour on a screen (sRGB). This turns
// one into the other, as the last step. Checked in docs/APPLE-REFERENCE.md.
float3 as_on_screen(float3 c) {
    float3 dark = c < 0.0141 ? c * 2.871 : 1.055 * pow(max(c, 0.001) / 4.5, 0.41667) - 0.055;
    return c < 0.081 ? dark : 1.055 * pow((max(c, 0.081) + 0.099) / 1.099, 0.92593) - 0.055;
}

// Lays `top` over `under`; both premultiplied.
float4 wx_over(float4 under, float4 top) {
    return top + under * (1.0 - top.a);
}
