// Shared by every shader. Must match `Uniforms` in src/render.rs, 16 bytes a row.
// Owner: the skeleton. Ask before changing the layout.

cbuffer Scene : register(b0) {
    float2 size;        // of the target being drawn, in pixels
    float time;         // seconds of animation; stops while paused, wraps every hour
    float aspect;       // width / height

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
    float ground;       // where rain and snow land, as a share of the height: the taskbar's top
    float2 unused;

    float haze;         // with smoke and dust, laid over the clouds by fog.hlsl
    float smoke;
    float dust;
    float air;          // how far its banks have moved: 0 to 10, then from 0 again
};

Texture2D clouds_texture : register(t0);        // the finished half-resolution clouds
Texture2DArray cloud_shapes : register(t1);     // from src/weather.rs
SamplerState linear_clamp : register(s0);
SamplerState linear_wrap_u : register(s1);      // wraps sideways, clamps up and down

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
