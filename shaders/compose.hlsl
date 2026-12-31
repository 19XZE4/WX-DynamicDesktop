// Entry points. Owner: the skeleton.

float4 vs_full(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}

float4 ps_clouds(float4 pos : SV_Position) : SV_Target {
    return clouds(pos.xy / size * float2(1, tall));
}

float4 ps_fog(float4 pos : SV_Position) : SV_Target {
    return wx_strike_glow(wx_fog(0, pos.xy / size * float2(1, tall)));
}

float4 ps_compose(float4 pos : SV_Position) : SV_Target {
    float2 uv = pos.xy / size;
    float3 color = sky(uv);
    float4 c = clouds_texture.SampleLevel(linear_clamp, uv, 0);
    color = color * (1.0 - c.a) + c.rgb;
    float4 f = fog_texture.SampleLevel(linear_clamp, uv, 0);
    color = color * (1.0 - f.a) + f.rgb;
    color = precipitation(color, uv * float2(1, tall));
    // Under one 8-bit step of noise, so slow gradients show no bands.
    color += (dither_noise(pos.xy) - 0.5) / 255.0;
    return float4(saturate(color), 1);
}
