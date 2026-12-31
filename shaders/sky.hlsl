// Clear sky, sun, moon and stars. Owner: stage 2.
// uv runs from 0,0 at the top left to 1,1 at the bottom right.
// Placeholder: a day and a night gradient, blended by the sun's height.

float3 sky(float2 uv) {
    float day = smoothstep(-8.0, 8.0, sun_alt);
    float3 top = lerp(float3(0.01, 0.02, 0.07), float3(0.10, 0.33, 0.66), day);
    float3 bottom = lerp(float3(0.06, 0.09, 0.20), float3(0.53, 0.77, 0.93), day);
    return lerp(top, bottom, smoothstep(0.0, 1.0, uv.y));
}
