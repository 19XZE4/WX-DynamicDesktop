// Stage 1 test picture: a blue sky gradient with a soft light drifting across it.
// The movement is only there to show that the wallpaper is live.

cbuffer Frame : register(b0) {
    float2 size;
    float time;
    float pad;
};

float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}

float noise(float2 p) {
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float4 ps(float4 pos : SV_Position) : SV_Target {
    float2 uv = pos.xy / size;
    float3 top = float3(0.10, 0.33, 0.66);
    float3 bottom = float3(0.53, 0.77, 0.93);
    float3 color = lerp(top, bottom, smoothstep(0.0, 1.0, uv.y));

    float2 light = float2(0.5 + 0.35 * sin(time * 0.4), 0.30 + 0.06 * cos(time * 0.55));
    float2 d = (uv - light) * float2(size.x / size.y, 1);
    color += float3(1.0, 0.93, 0.78) * 0.45 * exp(-dot(d, d) * 9.0);

    // Under one 8-bit step of dither, so a slow gradient shows no bands.
    color += (noise(pos.xy) - 0.5) / 255.0;
    return float4(saturate(color), 1);
}
