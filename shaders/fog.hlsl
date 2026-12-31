// Fog, laid over the finished clouds. Owner: see PARTS.md.
// `time` starts again every hour, so every period here divides 3600.

float4 wx_fog(float4 sum, float2 uv) {
    float x = sky_row(uv);
    // From inside fog, the cloud above is only a change in brightness.
    sum *= 1.0 - 0.85 * smoothstep(0.1, 0.8, fog);

    // Fog: slow banks in front of everything, thickest low down.
    if (fog > 0.004) {
        float2 at = float2(x / 3.0, uv.y * 0.62 + 0.1);
        float one = cloud_shapes.Sample(linear_wrap_u, float3(at + float2(time * 5.0 / 3600.0 - drift.x * 0.59, 0), 3)).g;
        float two = cloud_shapes.Sample(linear_wrap_u, float3(at * float2(0.8, 0.9) - float2(time * 4.0 / 3600.0 + drift.x * 0.47, -0.07), 3)).g;
        float bank = one * 0.55 + two * 0.45;
        float a = saturate(fog * (0.82 + 0.25 * uv.y / tall + 0.9 * (bank - 0.4)));
        float3 even = lerp(sky_gradient(0.55), cloud_light(), 0.26 * (0.4 + 0.6 * day));
        even = lerp(even, dot(even, 0.333), 0.35);
        float2 to_sun = (uv - sun_screen()) * float2(aspect, 1);
        float3 color = even * (0.86 + 0.34 * bank);
        color += cloud_light() * day * 0.16 * exp(-dot(to_sun, to_sun) * 5.0) * (1.0 - 0.6 * fog);
        sum = wx_over(sum, float4(color * a, a));
    }
    return sum;
}
