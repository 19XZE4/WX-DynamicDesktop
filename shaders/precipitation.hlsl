// Rain, snow and lightning. Owner: see PARTS.md.

// ---- Lightning -------------------------------------------------------------------------

static const float WX_STRIKE_EVERY = 9.0;

// x: 1 at the strike, fading over 0.8 s. y: seconds since it. z: which strike.
float3 wx_strike() {
    float turn = floor(time / WX_STRIKE_EVERY);
    float age = time - turn * WX_STRIKE_EVERY - 0.5 - 6.5 * wx_hash(turn + 3.7);
    float happens = step(wx_hash(turn + 9.1), 0.35 + 0.65 * thunder) * step(0.01, thunder);
    float fade = saturate(1.0 - age / 0.8);
    return float3(happens * lightning * step(0.0, age) * fade * sqrt(fade), age, turn);
}

// Light inside the cloud between strikes. xy: where, z: how bright.
float3 wx_flicker() {
    float turn = floor(time / 2.5);
    float age = (time - turn * 2.5 - 1.2 * wx_hash(turn + 1.3)) / 0.75;
    float lit = step(0.0, age) * saturate(1.0 - age) * (0.55 + 0.45 * sin(age * 31.0));
    lit *= (0.45 + 0.55 * day) * step(wx_hash(turn + 5.9), 0.7) * step(0.01, thunder) * lightning;
    return float3(wx_hash(turn + 2.2), 0.05 + 0.35 * wx_hash(turn + 7.4), lit);
}

// Drawn with the clouds, under the fog.
float4 wx_curtains(float4 sum, float2 uv) {
    float x = sky_row(uv), wide = wind_carried();
    // Rain or snow seen from far away: soft curtains hanging under the cloud.
    float falling = max(rain, 0.7 * snow);
    if (falling > 0.02) {
        float slant = wind_slant();
        float along = x - slant * uv.y - wide * 1.2;
        float veil = cloud_shapes.SampleLevel(linear_wrap_u, float3(along * 0.42, 0.3 + uv.y * 0.05, 3), 2).a
            * cloud_shapes.SampleLevel(linear_wrap_u, float3(along * 0.23 + time * 14.0 / 3600.0, 0.7, 3), 2).a;
        float a = falling * smoothstep(0.05, 0.50, veil) * 0.16 * smoothstep(0.15, 0.5, uv.y) * (1.0 - smoothstep(0.75, 1.0, uv.y / tall));
        float3 color = lerp(sky_gradient(uv.y / tall), cloud_light(), 0.30);
        sum = wx_over(sum, float4(color * a, a));
    }
    return sum;
}

// Drawn last of all, over clouds and fog.
float4 wx_strike_glow(float4 sum) {
    float3 strike = wx_strike();
    // A strike lights the whole sky to a pale grey, cloud most of all.
    if (strike.x > 0.0) {
        float a = strike.x * 0.80;
        float3 pale = float3(0.70, 0.72, 0.77) * (0.84 + 0.30 * dot(sum.rgb, 0.333) / 0.35);
        sum = wx_over(sum, float4(min(pale, 0.9) * a, a));
    }
    return sum;
}

// Everything soft is already in clouds(), and everything sharp is a particle.
float3 precipitation(float3 color, float2 uv) {
    return color;
}

// ---- Particles: rain, snow, lightning bolts --------------------------------------------

// The counts must match src/precipitation.rs.
static const uint WX_BOLT = 112;
static const uint WX_TRUNK = 48;
static const uint WX_TWIG = 16;

struct Particle {
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;          // -1 to 1 across the quad
    nointerpolation float4 tint : TEXCOORD1;    // colour, strength
    nointerpolation float3 kind : TEXCOORD2;    // 0 rain, 1 snow, 2 bolt; shape values
};

float2 wx_zigzag(float t, float seed) {
    float2 bend = 0;
    float size = 0.11, step_count = 3.0;
    for (int i = 0; i < 4; i++) {
        float at = t * step_count + seed;
        float a = wx_hash(floor(at) + seed * 1.7), b = wx_hash(floor(at) + 1.0 + seed * 1.7);
        bend.x += (lerp(a, b, frac(at)) - 0.5) * size;
        size *= 0.52;
        step_count *= 2.3;
    }
    return bend;
}

// A point on the trunk (twig -1) or on one of its branches.
float2 wx_bolt(float t, float twig, float seed) {
    float start = lerp(0.18, 0.82, wx_hash(seed + 0.3)) * aspect;
    float lean = (wx_hash(seed + 0.9) - 0.5) * 0.45;
    float trunk_t = t;
    float from = 0;
    if (twig >= 0) {
        from = 0.18 + 0.19 * twig + 0.12 * wx_hash(seed + twig * 3.1);
        trunk_t = from;
    }
    float2 p = float2(start + lean * trunk_t, -0.03 + trunk_t * (tall + 0.06)) + wx_zigzag(trunk_t, seed * 5.3) - wx_zigzag(0, seed * 5.3);
    if (twig >= 0) {
        float side = wx_hash(seed + twig * 7.7) < 0.5 ? -1.0 : 1.0;
        float reach = lerp(0.20, 0.42, wx_hash(seed + twig * 1.9));
        p += float2(side * reach * (0.62 * t + 0.1 * t * (1 - t)), reach * t);
        p += (wx_zigzag(t, seed * 2.9 + twig * 11.0) - wx_zigzag(0, seed * 2.9 + twig * 11.0)) * 0.8;
    }
    return p;
}

Particle wx_nothing() {
    Particle p;
    p.pos = float4(2, 2, 0, 1);
    p.uv = 0;
    p.tint = 0;
    p.kind = 0;
    return p;
}

Particle vs_particles(uint vertex : SV_VertexID, uint instance : SV_InstanceID) {
    // Two triangles from six corners.
    float2 corner = float2(
        (vertex == 1 || vertex == 2 || vertex == 4) ? 1 : -1,
        (vertex == 2 || vertex == 4 || vertex == 5) ? 1 : -1);
    Particle p = wx_nothing();
    p.uv = corner;
    float pixel = tall / size.y;    // everything below is in units of the shorter side
    float2 at;
    float slant = wind_slant();

    // Every monitor has drops and flakes of its own.
    float here_only = round(left * 64.0) * 13.0;

    uint bolt = thunder > 0.0 ? WX_BOLT : 0;
    uint drops = (uint)ceil(460.0 * pow(max(rain, 0.0), 0.7) * aspect * tall / 1.78);

    if (instance < bolt) {
        float3 strike = wx_strike();
        if (strike.x <= 0.0) return wx_nothing();
        float seed = strike.z * 0.731 + 1.0 + left * 3.7;
        float twig = instance < WX_TRUNK ? -1.0 : floor((instance - WX_TRUNK) / (float)WX_TWIG);
        float n = twig < 0 ? WX_TRUNK : WX_TWIG;
        float k = twig < 0 ? instance : (instance - WX_TRUNK) % WX_TWIG;
        float along = corner.y > 0 ? 1.0 : 0.0;
        // Mitred joints: each end faces halfway between its two neighbours.
        float t = (k + along) / n, d = 1.0 / n;
        float2 here = wx_bolt(t, twig, seed);
        float2 way = normalize(wx_bolt(min(t + d, 1.0), twig, seed) - wx_bolt(max(t - d, 0.0), twig, seed));
        // Branches die first, then the trunk thins out.
        float life = twig < 0 ? strike.x : saturate(strike.x * 1.7 - 0.7);
        float grown = saturate(strike.y / 0.05);
        float core = (twig < 0 ? 0.0052 : 0.0026 * (1.0 - 0.75 * t)) * (0.3 + 0.7 * life) * (0.45 + 0.55 * grown);
        float half_width = core + 0.020;
        at = here + float2(-way.y, way.x) * corner.x * half_width;
        p.tint = float4(0.93, 0.95, 1.0, saturate(life * 3.0));
        p.kind = float3(2, core / half_width, max(1.2 * pixel, 0.0008) / half_width);
    } else if (instance < bolt + drops) {
        float id = instance - bolt + here_only;
        float far = pow(wx_hash(id + 0.5), 0.6);        // 0 near, 1 far: most are far
        float len = lerp(0.075, 0.022, far);
        float speed = lerp(1.75, 0.80, far) * (0.9 + 0.2 * wx_hash(id + 0.7));
        float trip = tall + 0.15 + len;
        float run = time * speed / trip + wx_hash(id + 0.2);
        float fall = frac(run) * trip - len;
        float2 dir = normalize(float2(slant, 1.0));
        float column = wx_hash(id * 1.31 + floor(run) * 0.173) * (aspect + 0.5) - 0.25;
        float width = max(lerp(0.0014, 0.0007, far), 0.55 * pixel);
        at = float2(column + slant * (fall - 0.5), fall) + dir * (corner.y * 0.5 + 0.5) * len
            + float2(dir.y, -dir.x) * corner.x * width;
        float light = lerp(0.40, 0.17, far) * (0.90 + 0.10 * day);
        p.tint = float4(lerp(sky_gradient(0.6), float3(0.90, 0.94, 1.0), 0.55 + 0.25 * day), light);
        p.kind = float3(0, 0, 0);
    } else {
        float id = instance - bolt - drops + 5000.0 + here_only;
        float far = pow(wx_hash(id + 0.5), 0.45);
        float radius = lerp(0.0062, 0.0013, far) * (0.8 + 0.4 * wx_hash(id + 0.9));
        float speed = lerp(0.150, 0.045, far) * (0.8 + 0.4 * wx_hash(id + 0.7));
        float trip = tall + 4.0 * radius;
        float run = time * speed / trip + wx_hash(id + 0.2);
        float fall = frac(run) * trip - 2.0 * radius;
        float sway = sin(time * (0.5 + 0.7 * wx_hash(id + 0.4)) + id) * lerp(0.020, 0.006, far);
        // Snow is light: wind carries it much further than rain.
        float carry = frac(wx_hash(id * 1.31 + floor(run) * 0.173) + slant * 2.2 * fall / (aspect + 0.1));
        radius = max(radius, 0.8 * pixel);
        at = float2(carry * (aspect + 0.1) - 0.05 + sway, fall) + corner * radius * 1.25;
        p.tint = float4(lerp(sky_gradient(0.4), float3(0.95, 0.97, 1.0), 0.55 + 0.40 * day), lerp(0.85, 0.50, far));
        p.kind = float3(1, wx_hash(id + 0.6) * 6.28, lerp(0.75, 0.35, far));
    }
    p.pos = float4(at.x / aspect * 2 - 1, 1 - at.y / tall * 2, 0, 1);
    return p;
}

float4 ps_particles(Particle p) : SV_Target {
    float a = 0;
    if (p.kind.x < 0.5) {
        // A streak: brightest near its lower end.
        float t = p.uv.y * 0.5 + 0.5;
        a = (1.0 - p.uv.x * p.uv.x) * smoothstep(0.0, 0.75, t) * (1.0 - smoothstep(0.88, 1.0, t));
    } else if (p.kind.x < 1.5) {
        // A soft, slightly lopsided flake.
        float turn = atan2(p.uv.y, p.uv.x);
        float r = length(p.uv) * (1.10 + 0.07 * sin(turn * 3.0 + p.kind.y) + 0.07 * sin(turn * 5.0 - p.kind.y));
        a = 1.0 - smoothstep(1.0 - p.kind.z, 1.0, r);
    } else {
        float d = abs(p.uv.x);
        float core = 1.0 - smoothstep(p.kind.y - p.kind.z, p.kind.y + p.kind.z, d);
        float glow = pow(saturate(1.0 - d), 3.0) * 0.32 * p.tint.a;
        return float4(p.tint.rgb * (core * p.tint.a + glow), core * p.tint.a);
    }
    a *= p.tint.a;
    return float4(p.tint.rgb * a, a);
}
