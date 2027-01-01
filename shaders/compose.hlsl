// Entry points. Owner: the skeleton.

// One triangle over the whole target. Whatever is the same for every pixel is worked
// out here, at its three corners.
struct Full {
    float4 pos : SV_Position;
    nointerpolation SkyRamp ramp : RAMP;
    nointerpolation WxLight light : LIGHT;
};

Full vs_full(uint id : SV_VertexID) {
    float2 uv = float2((id << 1) & 2, id & 2);
    Full full;
    full.pos = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
    full.ramp = sky_ramp();
    full.light = wx_light();
    return full;
}

float4 ps_clouds(Full full) : SV_Target {
    return clouds((full.pos.xy + corner) / size * float2(1, tall), full.light);
}

float4 ps_fog(Full full) : SV_Target {
    return wx_strike_glow(wx_fog(0, (full.pos.xy + corner) / size * float2(1, tall)));
}

float4 ps_compose(Full full) : SV_Target {
    float2 uv = (full.pos.xy + corner) / size;
    float4 c = clouds_texture.SampleLevel(linear_clamp, full.pos.xy / part, 0);
    float4 f = fog_texture.SampleLevel(linear_clamp, full.pos.xy / part, 0);
    float3 color = c.rgb * (1.0 - f.a) + f.rgb;
    // Nothing of the sky shows through thick fog.
    float open = (1.0 - c.a) * (1.0 - f.a);
    [branch] if (open > 0.0) color += sky(uv, full.ramp) * open;
    color = precipitation(color, uv * float2(1, tall));
    color = as_on_screen(saturate(color));
    // Under one 8-bit step of noise, so slow gradients show no bands.
    color += (dither_noise(full.pos.xy) - 0.5) / 255.0;
    return float4(saturate(color), 1);
}

// The picture a monitor stood still on, laid over the new one while it fades out.
float4 ps_kept(Full full) : SV_Target {
    return float4(clouds_texture.SampleLevel(linear_clamp, full.pos.xy / part, 0).rgb, 1);
}
