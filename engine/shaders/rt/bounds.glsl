// The clamp helper for runtime-sized buffer arrays (the shader lint, scripts/shaders.py, requires it):
// AT(a, i) is a[i] with i clamped into the array, so a wrong index reads or writes the last element
// instead of memory past the binding. Correct indices are unchanged.
#ifndef KE_BOUNDS_GLSL
#define KE_BOUNDS_GLSL

uint keClampIndex(uint i, uint count) { return min(i, max(count, 1u) - 1u); }
#define AT(a, i) a[keClampIndex(uint(i), uint(a.length()))]

#endif
