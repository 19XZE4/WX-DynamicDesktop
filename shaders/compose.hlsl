// Entry points. Owner: the skeleton.
// Nothing here is dithered, as asked. All of it is worked out and kept in 16 bits a colour, and
// rounded once, to what the screen takes.

// One triangle over the whole target. Whatever is the same for every pixel is worked
// out here, at its three corners.
struct Full {
    float4 pos : SV_Position;
    nointerpolation SkyRamp ramp : RAMP;
    nointerpolation WxLight light : LIGHT;
    nointerpolation float3 flicker : FLICKER;
    nointerpolation float2 strike : STRIKE;
};

Full vs_full(uint id : SV_VertexID) {
    float2 uv = float2((id << 1) & 2, id & 2);
    Full full;
    full.pos = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
    full.ramp = sky_ramp();
    full.light = wx_light();
    full.flicker = wx_flicker();
    full.strike = wx_strike_glow();
    return full;
}

struct CloudPicture {
    float4 color : SV_Target0;
    float2 moves : SV_Target1;
};

CloudPicture ps_clouds(Full full) {
    CloudPicture picture;
    picture.color = 0;
    picture.moves = 0;
    [loop] for (int i = 0; i < (int)points; i++) {
        float2 at = full.pos.xy + corner + (points > 1.0 ? POINTS[i] : 0.0);
        WxMoves moves;
        picture.color += clouds(at / size * float2(1, tall), full.light, moves) / points;
        picture.moves += float2(moves.speed, moves.inner * 0.8) / points;
    }
    return picture;
}

float4 ps_soft(Full full) : SV_Target {
    return soft((full.pos.xy + corner) / size * float2(1, tall), full.light);
}

// Laying this over the sky with screen() is the same as drawing the sun on it.
float4 ps_sun(Full full) : SV_Target {
    return float4(draw_sun(0, (full.pos.xy + corner) / size * float2(aspect, tall)), 1);
}

// The clouds of this moment from an earlier and a later picture: each cloud is moved from where it
// was, and back from where it will be, to where it is. a: how much of the sky they hide.
float4 clouds_between(float2 pixel, out float inner) {
    float2 at = (pixel * cloud_scale + float2(cloud_margin, 0)) / cloud_picture;
    float2 moves = lerp(moves_texture.SampleLevel(linear_clamp, at, 0).rg, moves_later.SampleLevel(linear_clamp, at, 0).rg, later);
    inner = moves.y / 0.8;
    float2 moved = drift_since * (moves.x * WX_FASTEST * size.y / tall * cloud_scale / cloud_picture.x);
    float4 before = clouds_texture.SampleLevel(linear_clamp, at - float2(moved.x, 0), 0);
    float4 after = before;
    [branch] if (later > 0.0) after = clouds_later.SampleLevel(linear_clamp, at - float2(moved.y, 0), 0);
    return lerp(before, after, later);
}

// Enlarges a small picture with a smooth curve instead of straight lines between its pixels, which
// would show as a grid.
float4 enlarged(Texture2D small_one, float2 at) {
    float2 pixels;
    small_one.GetDimensions(pixels.x, pixels.y);
    float2 p = at * pixels - 0.5;
    float2 f = frac(p), g = 1.0 - f;
    p -= f;
    float2 w0 = g * g * g / 6.0, w3 = f * f * f / 6.0;
    float2 w1 = (4.0 + 3.0 * f * f * f - 6.0 * f * f) / 6.0, w2 = 1.0 - w0 - w1 - w3;
    float2 s0 = w0 + w1, s1 = w2 + w3;
    float2 a = (p - 0.5 + w1 / s0) / pixels, b = (p + 1.5 + w3 / s1) / pixels;
    return s0.y * (s0.x * small_one.SampleLevel(linear_clamp, a, 0) + s1.x * small_one.SampleLevel(linear_clamp, float2(b.x, a.y), 0))
         + s1.y * (s0.x * small_one.SampleLevel(linear_clamp, float2(a.x, b.y), 0) + s1.x * small_one.SampleLevel(linear_clamp, b, 0));
}

float4 ps_compose(Full full) : SV_Target {
    float2 pixel = full.pos.xy;
    float2 uv = (pixel + corner) / size;
    float4 c = 0;
    [branch] if (pixel.y < cloud_rows) {
        float inner;
        c = clouds_between(pixel, inner);
        // Too quick for the pictures of the clouds.
        c.rgb += wx_inner_light(uv * float2(1, tall), full.flicker) * inner;
    }
    float4 f = 0;
    [branch] if (soft_shown > 0.0) f = enlarged(soft_texture, pixel / part);
    float3 color = c.rgb * (1.0 - f.a) + f.rgb;
    // Nothing of the sky shows through thick fog.
    float open = (1.0 - c.a) * (1.0 - f.a);
    [branch] if (open > 0.0) color += sky(uv, pixel, full.ramp) * open;
    color = lerp(color, float3(1.0, 1.0, 1.0155) * full.strike.x, full.strike.y);
    color = precipitation(color, uv * float2(1, tall));
    return float4(as_on_screen(saturate(color)), 1);
}

// The picture a monitor stood still on, laid over the new one while it fades out.
// Pixel by pixel, unless the quality changed in between.
float4 ps_kept(Full full) : SV_Target {
    return float4(clouds_texture.SampleLevel(linear_clamp, full.pos.xy / part, 0).rgb, 1);
}

// The finished picture, as the screen wants it: as it is, or for a screen that takes more than 8 bits
// as plain amounts of light.
float4 ps_finish(Full full) : SV_Target {
    float3 c = clouds_texture.Load(int3(full.pos.xy, 0)).rgb;
    if (white > 0.0) c = (c <= 0.04045 ? c / 12.92 : pow((max(c, 0.04045) + 0.055) / 1.055, 2.4)) * white;
    return float4(c, 1);
}
