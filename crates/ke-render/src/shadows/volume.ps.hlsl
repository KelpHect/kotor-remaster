// Counts how many volumes a line of sight enters and leaves behind what it hits. Alpha 0 adds to what is there.
float4 main(float4 position : SV_Position, bool is_front : SV_IsFrontFace) : SV_Target
{
    return float4(is_front ? -1 : 1, 0, 0, 0);
}
