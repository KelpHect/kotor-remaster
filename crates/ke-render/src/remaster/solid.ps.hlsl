// A surface without holes.
#include "remaster/solid.hlsli"

Solid main(SurfaceVertex vertex) { return solid_pixel(vertex, false); }
