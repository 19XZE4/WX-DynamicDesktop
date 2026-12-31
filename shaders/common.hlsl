// Shared by every shader. Must match `Uniforms` in src/render.rs, 16 bytes a row.
// Owner: the skeleton. Ask before changing the layout.

cbuffer Scene : register(b0) {
    float2 size;        // of the target being drawn, in pixels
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
    float star_angle;   // radians the star field has turned

    float2 drift;       // how far the wind has carried the clouds; use this, not wind * time,
    float2 wind;        // so that clouds do not jump when the wind changes. x = to the right

    float lightning;    // 0 when the person turned flashes off; the storm stays dark
    float2 unused;
    float left;         // where this monitor starts in the row of sky, in the same units
};

Texture2D clouds_texture : register(t0);        // the finished half-resolution clouds
Texture2DArray cloud_shapes : register(t1);     // from src/weather.rs
SamplerState linear_clamp : register(s0);
SamplerState linear_wrap_u : register(s1);      // wraps sideways, clamps up and down

// Lengths are in units of the picture's shorter side, so that everything is as large on a
// vertical monitor as on the one next to it. In clouds(), wx_fog() and precipitation() uv.x
// runs from 0 to 1 and uv.y from 0 to `tall`: 1 on a wide screen, 1.78 on a vertical one.
// For the colour of the sky at a pixel use sky_gradient(uv.y / tall).
#define tall (size.y > size.x ? size.y / size.x : 1.0)

// All monitors show parts of one row of sky (src/span.rs). Read textures here, so that
// clouds carry on into the next monitor. Reaches below 0 and past 10.
float sky_row(float2 uv) {
    return uv.x * aspect + left;
}

// The wind is given in widths of a 16:9 picture, so that it is as fast on every monitor.
float wind_carried() {
    return drift.x * (16.0 / 9.0);
}

// How far rain leans, sideways for each length down.
float wind_slant() {
    return clamp(wind.x * (16.0 / 9.0) * 12.0, -0.35, 0.35);
}

// Different for every pixel, 0 to 1. For dithering.
float dither_noise(float2 pixel) {
    return frac(52.9829189 * frac(dot(pixel, float2(0.06711056, 0.00583715))));
}

float wx_hash(float n) {
    return frac(sin(n * 12.9898) * 43758.5453);
}

// Lays `top` over `under`; both premultiplied.
float4 wx_over(float4 under, float4 top) {
    return top + under * (1.0 - top.a);
}
