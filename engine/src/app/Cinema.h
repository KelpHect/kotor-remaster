#pragma once

// Capture tooling for the blog video (not a player feature): a scriptable cinematic camera driven by
// --input-script lines (app/InputScript.h passes them through in order, see the grammar below), plus the
// depth of field request that goes with a shot. Pure math and state: the application resolves creature
// positions and hands the pose to the renderer. Everything is off until a script line turns it on.
//
// Lines (seconds, metres, degrees; KotOR world axes, z up):
//   campath begin <name>              start a path definition
//   key <t> <ex ey ez> <tx ty tz> <fovy> [roll]   one key inside a definition (eye, look-at target)
//   campath end                       close the definition
//   campath play <name> [ease in|out|inout|linear]   fly the path (default linear), then hold its last key
//   campath stop                      back to the game camera (`camera off` does the same)
//   campath load <file.campath>       run the lines of a standalone file (path definitions to reuse)
//   track <tag|player> [offset x y z] the look-at follows a creature (default offset 0 0 1.4), smoothed by a
//                                     critically damped spring; `track off` returns to the path's targets
//   orbit <tag|player> <radius> <height> <startDeg> <endDeg> <seconds> [fovy] [ease ...]
//   dolly <tag|player> <fromDist> <toDist> <height> <bearingDeg> <seconds> [fovy] [ease ...]
//                                     a push-in (or pull-out) along a bearing, looking at the creature
//   dof <focusDistance|track> <aperture>   depth of field (aperture is the f-number; `track` focuses on the
//                                     look-at target); `dof off`
//
// Position and target follow centripetal Catmull-Rom splines (alpha 0.5: no cusps, no overshoot between
// keys); the field of view and the roll are interpolated linearly. Time is the game clock (the frame dt),
// so a run with --fixed-dt is frame-for-frame deterministic.

#include <functional>
#include <map>
#include <string>
#include <vector>

namespace ke::cinema {

struct V3 {
    float x = 0.0f;
    float y = 0.0f;
    float z = 0.0f;
};
inline V3 operator+(V3 a, V3 b) { return {a.x + b.x, a.y + b.y, a.z + b.z}; }
inline V3 operator-(V3 a, V3 b) { return {a.x - b.x, a.y - b.y, a.z - b.z}; }
inline V3 operator*(V3 a, float s) { return {a.x * s, a.y * s, a.z * s}; }
float length(V3 a);

enum class Ease { Linear, In, Out, InOut };
bool parseEase(const std::string& word, Ease& out);
// u in [0, 1] (clamped) to [0, 1]; monotonic, ease(0) = 0, ease(1) = 1. In/Out are cubic, InOut is the cubic
// pair joined at 0.5 with zero slope at both ends.
float ease(Ease kind, float u);

// The centripetal Catmull-Rom point between p1 (s = 0) and p2 (s = 1), Barry-Goldman form with alpha 0.5.
V3 catmullRom(V3 p0, V3 p1, V3 p2, V3 p3, float s);

struct Key {
    float t = 0.0f;
    V3 eye;
    V3 target;
    float fovy = 55.0f;
    float roll = 0.0f;
};
struct Pose {
    V3 eye;
    V3 target;
    float fovy = 55.0f;
    float roll = 0.0f;
};
// The pose at key time t (keys sorted by t; before the first or after the last key, that key). The end
// segments use reflected phantom points, so the path starts and ends without a kink.
Pose samplePath(const std::vector<Key>& keys, float t);

// Critically damped spring towards a moving goal (exact step, stable for any dt). omega: stiffness in rad/s.
struct Spring {
    V3 x;
    V3 v;
    bool primed = false;
    void reset(V3 at)
    {
        x = at;
        v = {};
        primed = true;
    }
    V3 step(V3 goal, float omega, float dt);
};

class Director {
public:
    // A creature's position (feet) by tag, or "player"; false when there is none.
    using Resolve = std::function<bool(const std::string& who, V3& position)>;

    // One script line (see the grammar above). False with `message` on a bad line; `message` may also carry a
    // note on success (e.g. a defined path). This is the whole driving API: a walk script, a standalone
    // .campath file or a future cutscene timeline feed it the same lines at their game-clock times.
    bool command(const std::string& line, std::string& message);
    // Runs every line of a .campath file (same grammar, '#' comments), e.g. path definitions to reuse.
    bool loadFile(const std::string& path, std::string& message);
    // Back to the game camera (paths, track and depth of field are kept).
    void stop();
    // True while the cinematic camera owns the view.
    bool active() const { return mode_ != Mode::Off; }
    // This frame's pose, then advances the shot clock by dt. False when inactive. defaultFovy fills a shot
    // that names no field of view.
    bool evaluate(float dt, float defaultFovy, const Resolve& resolve, Pose& out);

    struct Dof {
        bool on = false;
        bool track = false;      // focus on the look-at target
        float focus = 5.0f;      // metres (when not tracking)
        float fNumber = 2.8f;
    };
    const Dof& dof() const { return dof_; }
    bool hasPath(const std::string& name) const { return paths_.count(name) != 0; }

private:
    enum class Mode { Off, Path, Orbit, Dolly };
    struct Track {
        bool on = false;
        std::string who;
        V3 offset{0.0f, 0.0f, 1.4f};
    };
    bool subject(const std::string& who, float dt, const Resolve& resolve, V3& out);

    std::map<std::string, std::vector<Key>> paths_;
    std::string defining_;
    bool inDefinition_ = false;
    Mode mode_ = Mode::Off;
    std::string path_;
    Ease ease_ = Ease::Linear;
    float time_ = 0.0f;
    // Orbit / dolly
    std::string who_;
    float a_ = 0.0f;      // orbit: radius; dolly: from distance
    float b_ = 0.0f;      // orbit: (unused); dolly: to distance
    float height_ = 0.0f;
    float deg0_ = 0.0f;   // orbit: start angle; dolly: bearing
    float deg1_ = 0.0f;   // orbit: end angle
    float seconds_ = 1.0f;
    float fovy_ = 0.0f;   // <= 0: the default
    Track track_;
    Spring spring_;
    std::string springWho_;
    Dof dof_;
};

} // namespace ke::cinema
