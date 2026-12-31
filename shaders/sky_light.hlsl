// Light worked out in src/sky.rs, for the sky and for the clouds. Owner: stage 2.

cbuffer SkyLight : register(b1) {
    float4 daylight;    // x: 0 at night to 1 by day
};
