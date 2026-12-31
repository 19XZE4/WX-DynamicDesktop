// Clouds, fog, rain, snow and lightning. Owner: stage 3.

// Drawn into its own half-resolution texture, because it is the expensive part.
// Returns premultiplied colour, with coverage in alpha. Placeholder: soft moving bands.
float4 clouds(float2 uv) {
    float cover = saturate(max(cloud_low, max(cloud_mid * 0.8, cloud_high * 0.5)));
    float shape = 0.5 + 0.5 * sin((uv.x - drift.x) * 9.0 + sin(uv.y * 14.0) * 1.5);
    float a = saturate(shape + cover * 2.0 - 1.0) * cover;
    float light = lerp(0.12, 0.92, smoothstep(-8.0, 8.0, sun_alt)) * (1.0 - 0.45 * max(rain, thunder));
    return float4(light.xxx * a, a);
}

// Full resolution, after the clouds are laid over the sky. Placeholder: fog only.
float3 precipitation(float3 color, float2 uv) {
    return lerp(color, dot(color, 0.333).xxx + 0.08, fog * smoothstep(0.0, 1.0, uv.y));
}

// Drawn over the finished picture: rain, snow, lightning bolts. Six vertices for each of
// the instances that src/weather.rs asks for. Premultiplied, so alpha 0 adds light.
struct Particle {
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;
};

Particle vs_particles(uint vertex : SV_VertexID, uint instance : SV_InstanceID) {
    Particle p;
    p.pos = float4(0, 0, 0, 1);
    p.uv = float2(0, 0);
    return p;
}

float4 ps_particles(Particle p) : SV_Target {
    return float4(0, 0, 0, 0);
}
