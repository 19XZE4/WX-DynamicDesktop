// Rain, snow and lightning. Owner: see PARTS.md.

// How far falling things move sideways for each unit they fall.
float wx_slant() {
    return clamp(wind.x * (16.0 / 9.0) * 6.0, -0.30, 0.30);
}

// ---- Lightning -------------------------------------------------------------------------

static const float WX_STRIKE_EVERY = 10.0;

// How a strike goes, timed from recordings: the bolt feels its way down in a dark sky,
// the whole sky lights up at once, holds, and dims evenly.
static const float WX_LEADER = 0.13;
static const float WX_HOLD = 0.15;
static const float WX_DIM = 0.57;

// How stormy it is, for lightning: none is left when the last of a storm fades out of a clearing sky.
float wx_charge() {
    return smoothstep(0.01, 0.20, thunder) * lightning;
}

// x: how lit the sky is, 0 to 1. y: seconds since the bolt set out. z: which strike.
float3 wx_strike() {
    float turn = floor(time / WX_STRIKE_EVERY);
    float age = time - turn * WX_STRIKE_EVERY - 0.5 - 4.5 * wx_hash(turn + 3.7);
    float happens = step(wx_hash(turn + 9.1), (0.35 + 0.65 * thunder) * wx_charge()) * step(0.01, thunder) * lightning;
    float lit = step(WX_LEADER, age) * saturate(1.0 - (age - WX_LEADER - WX_HOLD) / WX_DIM);
    return float3(happens * lit, happens > 0.0 ? age : -1.0, turn);
}

// Which bolt it is, and how far across the picture it sets out, 0 to 1.
float wx_bolt_seed(float turn) {
    return turn * 0.731 + 1.0 + left * 3.7;
}

float wx_bolt_start(float seed) {
    return lerp(0.15, 0.85, wx_hash(seed + 0.3));
}

// Light inside the cloud between strikes. xy: where in the picture, 0 to 1 across, z: how bright.
float3 wx_flicker() {
    float turn = floor(time / 2.5);
    float age = (time - turn * 2.5 - 1.2 * wx_hash(turn + 1.3)) / 0.75;
    float lit = step(0.0, age) * saturate(1.0 - age) * (0.55 + 0.45 * sin(age * 31.0));
    lit *= (0.45 + 0.55 * day) * step(wx_hash(turn + 5.9), 0.7) * wx_charge();
    // As the sky dims after a strike, the cloud that the bolt came from still glows.
    float3 strike = wx_strike();
    float since = strike.y - WX_LEADER;
    float after = strike.y >= 0.0 ? smoothstep(WX_HOLD, 0.35, since) * (1.0 - smoothstep(0.50, 0.90, since)) : 0.0;
    if (after > 0.0) return float3(wx_bolt_start(wx_bolt_seed(strike.z)), 0.12, 0.30 * after);
    return float3(wx_hash(turn + 2.2), 0.05 + 0.35 * wx_hash(turn + 7.4), lit);
}

// Drawn with the clouds, under the fog.
float4 wx_curtains(float4 sum, float2 uv) {
    float x = sky_row(uv);
    // Rain or snow seen from far away: soft curtains hanging under the cloud.
    float falling = max(rain, 0.7 * snow);
    if (falling > 0.02) {
        float slant = wx_slant();
        float along = x - slant * uv.y;
        // drift.x starts over at 100, so it must move a texture by whole hundredths.
        float veil = cloud_shapes.SampleLevel(linear_wrap_u, float3(along * 0.42 - drift.x * 0.90, 0.3 + uv.y * 0.05, 3), 2).a
            * cloud_shapes.SampleLevel(linear_wrap_u, float3(along * 0.23 - drift.x * 0.49 + time * 14.0 / 3600.0, 0.7, 3), 2).a;
        float a = falling * smoothstep(0.05, 0.50, veil) * 0.16 * smoothstep(0.15, 0.5, uv.y) * (1.0 - smoothstep(0.75, 1.0, uv.y / tall));
        float3 color = lerp(sky_gradient(uv.y / tall), cloud_light(), 0.30);
        sum = wx_over(sum, float4(color * a, a));
    }
    return sum;
}

// Drawn last of all, over clouds and fog.
float4 wx_strike_glow(float4 sum) {
    float3 strike = wx_strike();
    // A strike lays an even white over the whole sky, half see-through at its brightest.
    // Some strikes are weaker. While the bolt is still on its way down there is only a glow.
    if (strike.y >= 0.0) {
        float a = strike.x * lerp(0.42, 0.53, wx_hash(strike.z * 1.7 + 4.4));
        a = max(a, 0.03 * saturate(strike.y / WX_LEADER) * step(strike.y, WX_LEADER));
        sum = wx_over(sum, float4(float3(0.965, 0.965, 0.98) * a, a));
    }
    return sum;
}

// Everything soft is already in clouds(), and everything sharp is a particle.
float3 precipitation(float3 color, float2 uv) {
    return color;
}

// ---- Particles: rain, splashes, snow, lightning bolts ----------------------------------
//
// Sizes and speeds were measured in recordings of Apple's app; 1 is the shorter side
// of the screen, which is its height on a wide one.
// `ground` is where things land: the top edge of the taskbar.
// `time` starts again every hour, so everything here makes a whole number of trips in one.

// The counts must match src/precipitation.rs.
static const uint WX_BOLT = 216;
static const uint WX_TRUNK = 96;
static const uint WX_TWIG = 40;
static const uint WX_SPLASHING = 20;    // one drop in this many splashes,
static const uint WX_DOTS = 3;          // into this many dots
static const uint WX_SETTLING = 10;     // one flake in this many stays lying for a while

// A window can be a thin strip, which asks for no more than six monitors.
static const float WX_MOST_AREA = 12.0;

// A random number from 0 to 1 for particle `id` on its trip `turn`; `what` tells apart what it
// is for. In whole numbers, because sin() of large ones, as in wx_hash(), is only as good as
// the graphics card, and a splash has to find the very spot where its drop came down. Every
// monitor gets numbers of its own.
float wx_random(uint id, float turn, uint what) {
    uint here = (uint)(int)round(left * 64.0);
    uint n = (id * 0x9E3779B1u) ^ ((uint)turn * 0x85EBCA77u) ^ (what * 0xC2B2AE3Du) ^ (here * 0x27D4EB2Fu);
    n = (n ^ (n >> 15)) * 0x2C1B3C6Du;
    n = (n ^ (n >> 12)) * 0x297A2D39u;
    n ^= n >> 15;
    return (n >> 8) / 16777216.0;
}

struct Particle {
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;          // -1 to 1 across the quad
    nointerpolation float4 tint : TEXCOORD1;    // colour, strength
    nointerpolation float4 kind : TEXCOORD2;    // 0 rain and sleet, 1 snow and splashes, 2 bolt, 3 hail; shape
};

// The long bends of a bolt, with ever finer jitter on them.
float wx_zigzag(float t, float seed) {
    float bend = 0;
    float size = 0.130, steps = 2.6;
    for (int i = 0; i < 5; i++) {
        float at = t * steps + seed;
        float a = wx_hash(floor(at) + seed * 1.7), b = wx_hash(floor(at) + 1.0 + seed * 1.7);
        bend += (lerp(a, b, frac(at)) - 0.5) * size;
        size *= 0.48;
        steps *= 2.4;
    }
    return bend;
}

float2 wx_trunk(float t, float seed) {
    float start = wx_bolt_start(seed) * aspect;
    float lean = (wx_hash(seed + 0.9) < 0.5 ? -1.0 : 1.0) * lerp(0.12, 0.42, wx_hash(seed + 1.4));
    return float2(start + lean * t + wx_zigzag(t, seed * 5.3) - wx_zigzag(0, seed * 5.3), -0.03 + t * (tall + 0.06));
}

// Where branch `twig` leaves the trunk: one high up, then a fork of two lower down.
float wx_fork(float twig, float seed) {
    return twig < 0.5 ? lerp(0.03, 0.14, wx_hash(seed + 3.1)) : lerp(0.48, 0.62, wx_hash(seed + 6.2)) + 0.03 * twig;
}

// A point on the trunk (twig -1) or on one of its branches.
float2 wx_bolt(float t, float twig, float seed) {
    float side = wx_hash(seed + 0.9) < 0.5 ? 1.0 : -1.0;     // away from where the trunk leans
    float drop = twig < 0.5 ? lerp(0.46, 0.64, wx_hash(seed + 1.9)) : lerp(0.24, 0.40, wx_hash(seed + twig * 2.3));
    float reach = twig < 0.5 ? 0.66 : 1.30 - 0.42 * twig;
    // Out to the side first, then more and more straight down.
    float2 way = float2(side * reach * (1.5 * t - 0.5 * t * t) * 0.67, t) * drop;
    float jitter = wx_zigzag(t, seed * 2.9 + twig * 11.0) - wx_zigzag(0, seed * 2.9 + twig * 11.0);
    float2 branch = wx_trunk(wx_fork(twig, seed), seed) + way + float2(jitter * 0.8, 0);
    return twig < 0 ? wx_trunk(t, seed) : branch;
}

Particle wx_nothing() {
    Particle p;
    p.pos = float4(2, 2, 0, 1);
    p.uv = 0;
    p.tint = 0;
    p.kind = 0;
    return p;
}

// Something that falls again and again. Speed is in units a second, `trip` how
// far it falls each time. x: share of this trip done, y: which trip, z: which was the last
// one, w: seconds a trip takes.
float4 wx_trips(float speed, float trip, float start) {
    float n = max(round(3600.0 * speed / trip), 1.0);
    float run = time * n / 3600.0 + start;
    float turn = fmod(floor(run), n);
    return float4(frac(run), turn, fmod(turn + n - 1.0, n), 3600.0 / n);
}

// Where across the picture something starts to fall: as far outside it as the wind needs to
// carry it into every corner.
float wx_column(float random) {
    float2 beyond = max(0.2, float2(1, -1) * wx_slant() * tall);
    return random * (aspect + beyond.x + beyond.y) - beyond.x;
}

struct Drop {
    float len, half_width, light, column;
    float4 trips;
};

// Drop `id` as it falls now, or where it came down last if `landed`.
Drop wx_drop(uint id, bool landed) {
    Drop d;
    float vary = wx_random(id, 0, 5);
    // A drizzle has the same drops, only shorter.
    d.len = lerp(0.029, 0.042, vary) * lerp(0.55, 1.0, smoothstep(0.10, 0.45, rain));
    d.half_width = lerp(0.0019, 0.0027, vary);
    d.light = lerp(0.30, 0.62, wx_random(id, 0, 8));
    // The drops that heavier rain adds are slower ones. A speed that followed the rain itself
    // would make every drop jump whenever it changes.
    float speed = lerp(2.55, 2.15, smoothstep(0.30, 0.50, id / (400.0 * min(aspect * tall, WX_MOST_AREA) / 1.78)));
    d.trips = wx_trips(speed * lerp(0.95, 1.05, wx_random(id, 0, 7)), tall + 0.08, wx_random(id, 0, 2));
    d.column = wx_column(wx_random(id, landed ? d.trips.z : d.trips.y, 1));
    return d;
}

// How much lighter than the sky behind it something wet is.
float3 wx_wet_tint() {
    return lerp(sky_gradient(0.6), float3(0.90, 0.94, 1.0), 0.60 + 0.22 * day);
}

// How clearly drops show by day. The dark of a heavy shower takes the light off them.
float wx_day_rain() {
    return lerp(0.80, 0.29, smoothstep(0.55, 0.92, rain));
}

struct Flake {
    float radius, blur, light, speed;
};

Flake wx_flake(uint id, bool settles) {
    Flake f;
    float depth = wx_random(id, 0, 25), vary = wx_random(id, 0, 29);
    f.light = lerp(0.09, 0.74, pow(wx_random(id, 0, 28), 1.3));
    if (settles || depth < 0.87) {
        f.radius = lerp(0.0017, 0.0036, pow(vary, 1.4));
        f.blur = 0.0;
        // Small flakes keep to a slow fall; the larger, the wider the spread of speeds.
        f.speed = lerp(0.10, lerp(0.23, 0.50, pow(vary, 1.4)), pow(wx_random(id, 0, 27), 1.15));
    } else if (depth < 0.97) {                  // closer, so mostly quicker
        f.radius = lerp(0.0025, 0.0040, vary);
        f.blur = 0.0;
        f.speed = lerp(0.14, 0.49, wx_random(id, 0, 27));
    } else {                                    // right in front, out of focus
        f.radius = lerp(0.0050, 0.0080, vary);
        f.blur = 1.0;
        f.light *= 0.6;
        f.speed = lerp(0.32, 0.48, wx_random(id, 0, 27));
    }
    return f;
}

float2 wx_turned(float2 v, float angle) {
    float s, c;
    sincos(angle, s, c);
    return float2(v.x * c - v.y * s, v.x * s + v.y * c);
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
    float slant = wx_slant();
    float land = ground * tall;
    float area = min(aspect * tall, WX_MOST_AREA) / 1.78;
    // Sleet and hail take the place of rain.
    float dry = 1.0 - saturate(hail);
    float raining = saturate(rain) * (1.0 - saturate(sleet)) * dry, icy = saturate(rain) * saturate(sleet) * dry;

    uint bolt = thunder > 0.0 ? WX_BOLT : 0;
    uint drops = (uint)ceil(400.0 * pow(raining, 1.6) * area);
    // Many more fall further away: small, faint, and slower for being far.
    uint far = (uint)ceil(2700.0 * pow(raining, 0.7) * area);
    uint dots = drops / WX_SPLASHING * WX_DOTS;
    float sleeting = 5500.0 * pow(icy, 0.7) * area;
    uint pellets = (uint)ceil(sleeting);
    float hailing = 2000.0 * pow(saturate(hail), 0.7) * area;
    uint balls = (uint)ceil(hailing);
    float snowing = 2800.0 * pow(saturate(snow), 0.7) * area;
    uint flakes = (uint)ceil(snowing);

    if (instance < bolt) {
        float3 strike = wx_strike();
        float age = strike.y, struck = age - WX_LEADER;
        if (age < 0.0 || struck > WX_HOLD + WX_DIM) return wx_nothing();
        float seed = wx_bolt_seed(strike.z);
        float twig = instance < WX_TRUNK ? -1.0 : floor((instance - WX_TRUNK) / (float)WX_TWIG);
        float n = twig < 0 ? WX_TRUNK : WX_TWIG;
        float k = twig < 0 ? instance : (instance - WX_TRUNK) % WX_TWIG;
        // It grows downwards, and a branch sets out when the trunk has reached it.
        float begun = twig < 0 ? 0.0 : wx_fork(twig, seed);
        float grown = saturate((age / WX_LEADER - begun) / (1.0 - begun));
        float along = corner.y > 0 ? 1.0 : 0.0;
        // Mitred joints: each end faces halfway between its two neighbours.
        float t = (k + along) / n, d = 1.0 / n;
        if (k / n >= grown) return wx_nothing();
        float2 here = wx_bolt(t, twig, seed);
        float2 way = normalize(wx_bolt(min(t + d, 1.0), twig, seed) - wx_bolt(max(t - d, 0.0), twig, seed));
        // Thin on its way down, thick when it strikes. Then it thins again, branches first.
        float fade = saturate((struck - WX_HOLD) / WX_DIM);
        float thick, light;
        if (twig < 0) {
            thick = struck < 0.0 ? 0.0024 : lerp(0.0072, 0.0014, sqrt(fade));
            light = 1.0 - smoothstep(0.75, 1.0, fade);
        } else {
            float thin = saturate(max(struck, 0.0) / (WX_HOLD + 0.6 * WX_DIM));
            thick = lerp(0.0019, 0.0005, thin) * (1.0 - 0.6 * t);
            light = 1.0 - smoothstep(0.70, 1.0, thin + 0.25 * t * thin);
        }
        thick = max(thick, 0.5 * pixel);
        float glow = twig < 0 && struck >= 0.0 ? 0.022 : 0.010;
        float half_width = thick + glow;
        at = here + float2(-way.y, way.x) * corner.x * half_width;
        p.tint = float4(1.0, 0.985, 0.97, light);
        p.kind = float4(2, thick / half_width, max(pixel, twig < 0 && struck >= 0.0 ? 0.30 * thick : 0.0009) / half_width, 0);
    } else if (instance < bolt + drops) {
        Drop d = wx_drop(instance - bolt, false);
        // The end of the streak, which reaches the ground when the trip is over.
        float foot = land - (1.0 - d.trips.x) * (tall + 0.08);
        float above = (0.5 - corner.y * 0.5) * d.len;
        // Too thin for this picture: wider, and fainter to make up for it.
        float thin = min(d.half_width / (0.7 * pixel), 1.0);
        d.half_width /= thin;
        at = float2(d.column + slant * (foot - above), foot - above) + float2(corner.x * d.half_width, 0);
        p.tint = float4(wx_wet_tint(), thin * d.light * lerp(0.52, 0.60 * wx_day_rain(), day));
        p.kind = float4(0, 0, 0, 0);
    } else if (instance < bolt + drops + far) {
        uint id = instance - bolt - drops + 100000;
        float vary = wx_random(id, 0, 5);
        float len = lerp(0.007, 0.017, vary);
        float4 trips = wx_trips(lerp(0.80, 1.40, wx_random(id, 0, 7)), tall + 0.04, wx_random(id, 0, 2));
        float foot = land - (1.0 - trips.x) * (tall + 0.04);
        float above = (0.5 - corner.y * 0.5) * len;
        float column = wx_column(wx_random(id, trips.y, 1));
        float half_width = lerp(0.0016, 0.0027, wx_random(id, 0, 6)), wide = max(half_width, 0.8 * pixel);
        at = float2(column + slant * (foot - above) + corner.x * wide, foot - above);
        // In a drizzle they are all there is, and clearer.
        float random = wx_random(id, 0, 8);
        float light = lerp(0.08, 0.20, random * random) * lerp(2.1, 1.0, smoothstep(0.10, 0.45, raining));
        p.tint = float4(wx_wet_tint(), light * half_width / wide * lerp(0.36, wx_day_rain(), day));
        p.kind = float4(0, 1, 0, 0);
    } else if (instance < bolt + drops + far + dots) {
        // A drop that has landed throws up a few dots, which hop and are gone.
        uint which = instance - bolt - drops - far;
        Drop d = wx_drop(which / WX_DOTS * WX_SPLASHING, true);
        float age = d.trips.x * d.trips.w, life = lerp(0.13, 0.27, wx_random(which, d.trips.y, 31));
        if (age > life) return wx_nothing();
        float radius = max(lerp(0.0019, 0.0034, wx_random(which, d.trips.y, 34)), 1.0 * pixel);
        float up = lerp(0.07, 0.19, wx_random(which, d.trips.y, 36));
        at = float2(d.column + slant * land, land - 0.6 * radius);
        at += float2((wx_random(which, d.trips.y, 38) - 0.5) * 0.13 + slant * 0.1, -up + 0.62 * age) * age;
        at.y = min(at.y, land - 0.6 * radius);
        at += corner * radius;
        p.tint = float4(wx_wet_tint(), (1.0 - age / life) * d.light * lerp(0.8, 1.3 * wx_day_rain(), day));
        p.kind = float4(1, 1, 1, 0.5);
    } else if (instance < bolt + drops + far + dots + pellets) {
        // Sleet: thin white streaks, most of them barely there.
        uint n = instance - bolt - drops - far - dots, id = n + 200000;
        float near = wx_random(id, 0, 8);
        float len = lerp(0.010, 0.032, wx_random(id, 0, 5));
        float4 trips = wx_trips(lerp(1.3, 2.4, wx_random(id, 0, 7)), tall + 0.05, wx_random(id, 0, 2));
        float foot = land - (1.0 - trips.x) * (tall + 0.05);
        float above = (0.5 - corner.y * 0.5) * len;
        float column = wx_column(wx_random(id, trips.y, 1));
        float half_width = lerp(0.0014, 0.0019, near), wide = max(half_width, 0.7 * pixel);
        at = float2(column + slant * (foot - above) + corner.x * wide, foot - above);
        float light = (0.060 + 0.34 * pow(near, 9.0)) * saturate((sleeting - (float)n) / 12.0);
        p.tint = float4(lerp(wx_wet_tint(), 1.0, 0.3), light * half_width / wide * lerp(0.52, 1.0, day));
        p.kind = float4(0, 0, 0, 0);
    } else if (instance < bolt + drops + far + dots + pellets + balls) {
        // Hail: round and white; the near ones are larger, brighter and quicker.
        uint n = instance - bolt - drops - far - dots - pellets, id = n + 300000;
        float near = wx_random(id, 0, 5);
        float radius = lerp(0.0014, 0.0036, near) * lerp(0.85, 1.15, wx_random(id, 0, 6)), wide = max(radius, 0.9 * pixel);
        float4 trips = wx_trips(lerp(0.35, 1.05, near) * lerp(0.9, 1.1, wx_random(id, 0, 7)), tall + 0.02, wx_random(id, 0, 2));
        float y = land - (1.0 - trips.x) * (tall + 0.02) - radius;
        at = float2(wx_column(wx_random(id, trips.y, 1)) + slant * y, y) + corner * wide;
        float light = lerp(0.08, 0.78, pow(near, 1.4)) * saturate((hailing - (float)n) / 12.0);
        p.tint = float4(lerp(sky_gradient(0.4), 1.0, max(0.70 + 0.25 * day, wx_strike().x)), light * radius * radius / (wide * wide));
        p.kind = float4(3, 0, 0, 0);
    } else {
        uint which = instance - bolt - drops - far - dots - pellets - balls;
        bool lying = which >= flakes;
        uint id = lying ? (which - flakes) * WX_SETTLING : which;
        bool settles = id % WX_SETTLING == 0;
        Flake f = wx_flake(id, settles);
        // As snow sets in or ends, flakes come and go halfway down: the last few are faint.
        f.light *= saturate((snowing - (float)id) / 12.0);
        // Heavy snow also falls faster: the flakes it adds are quick ones.
        f.speed *= 1.0 + 0.35 * saturate(id / 2800.0 / area);
        float4 trips = wx_trips(f.speed, tall + 0.03, wx_random(id, 0, 22));
        float turn = lying ? trips.z : trips.y;
        float fall = lying ? 1.0 : trips.x;
        float2 random = float2(wx_random(id, turn, 13), wx_random(id, turn, 14));
        // Snow is light: it wanders, and wind carries it further than rain.
        float sway = sin(6.2832 * (random.y + fall * lerp(1.0, 2.6, random.x))) * lerp(0.008, 0.024, random.y);
        float wide = aspect + 0.1;
        float across = frac(random.x + slant * 2.2 * fall / wide) * wide - 0.05 + sway;
        float radius = max(f.radius, 0.9 * pixel);
        float light = f.light * f.radius * f.radius / (radius * radius);
        // Tumbling shows as a slow turn.
        float angle = 6.2832 * (random.y * 7.0 + fall * (random.x - 0.5) * 5.0);
        float2 shape = lerp(float2(1.0, lerp(0.78, 1.0, random.y)), 1.0, f.blur);
        float y = land - (1.0 - fall) * (tall + 0.03) - 0.55 * radius;
        if (lying) {
            float melted = smoothstep(0.35, 1.0, trips.x);
            light *= 1.0 - melted;
            radius *= 0.85 - 0.30 * melted;
        }
        at = float2(across, y) + wx_turned(corner * shape, angle) * radius * 1.2;
        p.tint = float4(lerp(sky_gradient(0.4), float3(0.90, 0.94, 1.0), 0.54 + 0.42 * day), light);
        p.kind = float4(1, f.blur, random);
    }
    p.pos = float4(at.x / aspect * 2 - 1, 1 - at.y / tall * 2, 0, 1);
    return p;
}

float4 ps_particles(Particle p) : SV_Target {
    float a = 0;
    if (p.kind.x < 0.5) {
        // A drop: blunt and brightest at its lower end, with a tail that fades to nothing.
        float t = p.uv.y * 0.5 + 0.5;
        float x = p.uv.x / lerp(0.80, 1.0, t);
        if (p.kind.y < 0.5) {
            float up = 1.0 - saturate(t / 0.85);
            a = saturate(1.0 - x * x) * (1.0 - up * sqrt(up)) * smoothstep(1.0, 0.92, t + 0.03 * x * x);
        } else {                    // out of focus
            a = saturate(1.0 - p.uv.x * p.uv.x) * smoothstep(0.0, 0.6, t) * smoothstep(1.0, 0.7, t);
        }
    } else if (p.kind.x < 1.5) {
        // A flake: an uneven, soft-edged chip in focus, a round blur out of focus.
        float r = length(p.uv);
        float2 q = p.uv;
        float chip = max(max(abs(q.x + 0.25 * q.y), abs(q.y * 1.05 - 0.35 * (p.kind.z - 0.5) * q.x)),
            abs(q.x * 0.72 - q.y * (0.55 + 0.35 * p.kind.w)) * 1.05);
        float q2 = lerp(chip, r, 0.55);
        float sharp = saturate(1.0 - q2 * q2);
        float soft = saturate(1.0 - r * r);
        a = lerp(sharp, soft * soft * (1.6 - 0.6 * soft), p.kind.y);
    } else if (p.kind.x > 2.5) {
        a = smoothstep(1.0, 0.55, length(p.uv));
    } else {
        float d = abs(p.uv.x);
        float core = 1.0 - smoothstep(p.kind.y - p.kind.z, p.kind.y + p.kind.z, d);
        float out_of_core = saturate((d - p.kind.y) / (1.0 - p.kind.y));
        float glow = pow(1.0 - out_of_core, 3.0) * 0.42;
        a = saturate(core + glow * (1.0 - core)) * p.tint.a;
        return float4(as_on_screen(p.tint.rgb) * a, a);
    }
    a *= p.tint.a;
    return float4(as_on_screen(p.tint.rgb) * a, a);
}
