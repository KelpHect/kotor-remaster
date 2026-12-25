// A surface with holes, where the alpha of its texture is low.
#include "remaster/solid.hlsli"

Solid main(SurfaceVertex vertex) { return solid_pixel(vertex, true); }
