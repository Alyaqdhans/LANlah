// Comes after `scaler.hlsl`: writes a picture to memory instead of a texture, first the rows of its
// brightness and then those of its colours.

RWByteAddressBuffer memory : register(u0);

// Four pixels of two rows, because nothing smaller than four bytes can be written.
[numthreads(8, 8, 1)]
void write(uint3 block : SV_DispatchThreadID)
{
    uint across = (uint)stride, down = (uint)rows;
    uint x = block.x * 4, y = block.y * 2;
    // There are a few more of these than blocks.
    if (x >= across || y >= down)
        return;
    for (uint row = 0; row < 2; row++)
    {
        uint four = 0;
        for (uint column = 0; column < 4; column++)
            four |= (uint)(bright(float2(x + column, y + row)) + 0.5) << (8 * column);
        memory.Store((y + row) * across + x, four);
    }
    uint pairs = 0;
    for (uint pair = 0; pair < 2; pair++)
    {
        uint2 both = (uint2)(colour(float2(x / 2 + pair, block.y)) + 0.5);
        pairs |= (both.x | both.y << 8) << (16 * pair);
    }
    memory.Store((down + block.y) * across + x, pairs);
}
