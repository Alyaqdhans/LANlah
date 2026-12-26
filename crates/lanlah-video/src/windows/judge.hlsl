// Finds the pixels in which two pictures differ. Nobody looks at the result: it is
// enough to know how many there are.

Texture2D<float4> before : register(t0);
Texture2D<float4> now : register(t1);

// One triangle that covers everything.
float4 cover(uint corner : SV_VertexID) : SV_Position
{
    // Clockwise, because only the front of a triangle is drawn.
    return float4(corner == 2 ? 3 : -1, corner == 1 ? 3 : -1, 0, 1);
}

float4 compare(float4 place : SV_Position) : SV_Target
{
    int3 pixel = int3(place.xy, 0);
    if (all(before.Load(pixel).rgb == now.Load(pixel).rgb))
        discard;
    return 1;
}
