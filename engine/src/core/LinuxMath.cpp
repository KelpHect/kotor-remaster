// Float libm on Linux, matched to the Windows (MSVC UCRT) engine builds.
//
// The simulation calls std::sin/cos/atan2/... on floats. glibc's float functions are not correctly rounded
// (measured on one million inputs: atan2f differs from the Windows result for 16% of inputs, atanf 7%, acosf 8%,
// tanf 4%, asinf 4%, sinf/cosf 1.4%), so NPC headings and anything derived from them drift by one ulp and a long
// walk then differs from the Windows trace in the last printed digit. The UCRT's float functions are the double
// functions rounded to float (atan2f: 2 in a million inputs differ; sinf/cosf 0.13%). Defining the float symbols
// here, as that same double-then-round computation, makes the executable use them instead of libm's.
// Not compiled on Windows; the Windows results are the reference and stay unchanged.
//
// asinf is left to libm: the UCRT asinf is neither the double function rounded nor glibc (6% differ either way).
//
// Compiled with -fno-builtin so the compiler cannot turn (float)sin((double)x) back into a call to sinf.
#include <cmath>

extern "C" {

float sinf(float x) noexcept { return static_cast<float>(::sin(static_cast<double>(x))); }
float cosf(float x) noexcept { return static_cast<float>(::cos(static_cast<double>(x))); }
float tanf(float x) noexcept { return static_cast<float>(::tan(static_cast<double>(x))); }
float acosf(float x) noexcept { return static_cast<float>(::acos(static_cast<double>(x))); }
float atanf(float x) noexcept { return static_cast<float>(::atan(static_cast<double>(x))); }
float atan2f(float y, float x) noexcept { return static_cast<float>(::atan2(static_cast<double>(y), static_cast<double>(x))); }
float expf(float x) noexcept { return static_cast<float>(::exp(static_cast<double>(x))); }
float logf(float x) noexcept { return static_cast<float>(::log(static_cast<double>(x))); }
float log10f(float x) noexcept { return static_cast<float>(::log10(static_cast<double>(x))); }
float powf(float x, float y) noexcept { return static_cast<float>(::pow(static_cast<double>(x), static_cast<double>(y))); }

} // extern "C"
