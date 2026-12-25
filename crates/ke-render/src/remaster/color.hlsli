// Colours as the files store them, and as light.
#ifndef KE_COLOR_HLSLI
#define KE_COLOR_HLSLI

// The games multiply and add the colours as they are stored, and displays show a stored value as its power of 2.2. With the
// same power here, a texture under its lightmap comes out as in the original, to the last bit that shows.
static const float DISPLAY = 2.2;

float3 to_light(float3 stored) { return pow(abs(stored), DISPLAY); }
float3 to_stored(float3 light) { return pow(max(light, 0), 1 / DISPLAY); }

// How bright a colour of light looks.
float luminance(float3 light) { return dot(light, float3(0.2126, 0.7152, 0.0722)); }

#endif
