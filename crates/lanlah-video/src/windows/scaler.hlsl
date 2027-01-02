// Makes pictures smaller and changes their colours, in a single step of the graphics adapter.

Texture2D<float4> picture : register(t0);
SamplerState between : register(s0);

cbuffer Sizes : register(b0)
{
    // The size of the picture, and how many of its pixels become one.
    float2 size;
    float2 share;
    // The last pixel that is made of it. Whatever comes after that looks like it, so that nothing
    // shines through at the edge of blocks that are not full.
    float2 last;
    // Where it goes if it goes to memory: how many bytes there are from one row to the next, and
    // how many rows.
    float stride;
    float rows;
};

// One triangle that covers everything.
float4 cover(uint corner : SV_VertexID) : SV_Position
{
    // Clockwise, because only the front of a triangle is drawn.
    return float4(corner == 2 ? 3 : -1, corner == 1 ? 3 : -1, 0, 1);
}

// How much of two pixels, this one and the next one, is between two places.
float2 parts(float first, float begin, float end)
{
    float2 pixels = float2(first, first + 1);
    return max(min(pixels + 1, end) - max(pixels, begin), 0);
}

// The average of everything between two places of the picture. Whoever only looks at the middle
// misses thin lines, and letters get holes.
float3 average(float2 begin, float2 end)
{
    float3 sum = 0;
    for (float y = floor(begin.y); y < end.y; y += 2)
    {
        float2 rows = parts(y, begin.y, end.y);
        float down = rows.x + rows.y;
        for (float x = floor(begin.x); x < end.x; x += 2)
        {
            float2 columns = parts(x, begin.x, end.x);
            float across = columns.x + columns.y;
            // A look between four pixels sees all of them at once, each as much as it counts.
            float2 place = float2(x + columns.y / across, y + rows.y / down) + 0.5;
            sum += across * down * picture.SampleLevel(between, place / size, 0).rgb;
        }
    }
    float2 area = end - begin;
    return sum / (area.x * area.y);
}

// What belongs to a new pixel, or to several that share something.
float3 look(float2 place, float pixels)
{
    float2 first = min(place * pixels, last + 1 - pixels);
    return average(first * share, (first + pixels) * share);
}

float luma(float3 light)
{
    return dot(light, float3(0.2126, 0.7152, 0.0722));
}

// The brightness of a pixel as in films (BT.709), from 16 to 235.
float bright(float2 place)
{
    return 16 + 219 * luma(look(place, 1));
}

// The colour that four pixels share, which belongs exactly between them: blue and red, from 16 to
// 240.
float2 colour(float2 place)
{
    float3 light = look(place, 2);
    float y = luma(light);
    return 128 + 224 * float2((light.b - y) / 1.8556, (light.r - y) / 1.5748);
}

float brightness(float4 position : SV_Position) : SV_Target
{
    return bright(floor(position.xy)) / 255;
}

float2 colours(float4 position : SV_Position) : SV_Target
{
    return colour(floor(position.xy)) / 255;
}

// The same colours as before.
float4 whole(float4 position : SV_Position) : SV_Target
{
    return float4(look(floor(position.xy), 1), 1);
}
