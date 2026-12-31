// The light of the sky, worked out once per frame. Must match `Paint` in src/sky/mod.rs.
// Owner: stage 2. Weather may read all of it.
// Every time of day is a scene that holds these values still; they move only while one
// scene fades into the next. The real sun (sun_dir, sun_alt) keeps moving, so use these.
// Colours are display (sRGB) values. Positions are fractions of the screen, y down, and
// keep moving smoothly when they are off it. The sun and moon are up on the main monitor;
// on the others these places are outside the picture, in the main one's direction.

cbuffer SkyLight : register(b1) {
    float4 sky_stops[4];   // background gradient, top to bottom: colour, and height in w.
                           // Already greyed and darkened for the weather.
    float3 light_direct;   // sunlight or moonlight on a cloud
    float day;             // 0 night, 1 day
    float3 light_shadow;   // the side of a cloud turned away from it
    float sky_hidden;      // 0 open sky, 1 fully behind cloud, rain or fog
    float2 sun_pos;
    float2 moon_pos;
    float3 sun_color;
    float sun_disc;        // strength of the sun itself; 0 when it is down or hidden
    float3 moon_lit;       // direction of the light on the moon: right, down, to the viewer
    float moon_disc;
    float sun_glow;        // strength of the light around the sun, which outlasts the disc
    float sun_low;         // 1 near the horizon, 0 high up
    float moonlight;       // 0 to 1
    float stars;
    float4 meteor;         // shooting star: head, then the way back along its tail
    float meteor_light;
    float sun_lens;        // rainbow ring and lens ghosts
    float2 star_turn;      // cosine and sine of the star field's angle
    // Slow movements of the sun's glare, for sky.hlsl only.
    float4 glare_rays;     // cosine and minus sine of the phases of two sets of rays
    float2 glare_rays2;    // and of the third
    float2 glare_strength;
    float2 ghost_sway;
    float glare_core;
    float ring_radius;
    float4 ghost_light;
    float ring_phase;
    float glare_shaft;
    float2 middle;         // of the main monitor's picture, in units of the shorter side
    float sun_beams;       // broad shafts of light round a low sun
    float haze_sun;        // the sun as it shows through haze
    float smoke_sun;       // and through smoke
    float spare;
    float4 beam_phase;
};

// In the units of clouds(uv).
float2 sun_screen() { return sun_pos * float2(1, tall); }
float2 moon_screen() { return moon_pos * float2(1, tall); }
float3 cloud_light() { return light_direct; }
float3 cloud_shadow() { return light_shadow; }
