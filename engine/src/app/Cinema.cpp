#include "app/Cinema.h"

#include <algorithm>
#include <cmath>
#include <fstream>
#include <sstream>

namespace ke::cinema {

namespace {

constexpr float kPi = 3.14159265358979f;
// The tracked look-at settles in about half a second (critically damped: no overshoot).
constexpr float kTrackOmega = 8.0f;

V3 lerp(V3 a, V3 b, float s) { return a + (b - a) * s; }

bool number(const std::string& word, float& out)
{
    try {
        std::size_t used = 0;
        out = std::stof(word, &used);
        return used == word.size();
    } catch (const std::exception&) {
        return false;
    }
}

// The words after a shot's numbers: [fovy] [ease <kind>] (the word `ease` may be left out).
bool shotTail(const std::vector<std::string>& words, std::size_t from, float& fovy, Ease& kind)
{
    for (std::size_t i = from; i < words.size(); ++i) {
        float value = 0.0f;
        if (words[i] == "ease") {
            if (i + 1 >= words.size() || !parseEase(words[i + 1], kind)) {
                return false;
            }
            ++i;
        } else if (parseEase(words[i], kind)) {
        } else if (number(words[i], value)) {
            fovy = value;
        } else {
            return false;
        }
    }
    return true;
}

} // namespace

float length(V3 a) { return std::sqrt(a.x * a.x + a.y * a.y + a.z * a.z); }

bool parseEase(const std::string& word, Ease& out)
{
    if (word == "linear") {
        out = Ease::Linear;
    } else if (word == "in") {
        out = Ease::In;
    } else if (word == "out") {
        out = Ease::Out;
    } else if (word == "inout") {
        out = Ease::InOut;
    } else {
        return false;
    }
    return true;
}

float ease(Ease kind, float u)
{
    u = std::clamp(u, 0.0f, 1.0f);
    switch (kind) {
    case Ease::Linear:
        return u;
    case Ease::In:
        return u * u * u;
    case Ease::Out: {
        const float v = 1.0f - u;
        return 1.0f - v * v * v;
    }
    case Ease::InOut:
        if (u < 0.5f) {
            return 4.0f * u * u * u;
        } else {
            const float v = -2.0f * u + 2.0f;
            return 1.0f - v * v * v * 0.5f;
        }
    }
    return u;
}

V3 catmullRom(V3 p0, V3 p1, V3 p2, V3 p3, float s)
{
    s = std::clamp(s, 0.0f, 1.0f);
    const float span = length(p2 - p1);
    if (span < 1e-6f) {
        return lerp(p1, p2, s);
    }
    // Knot spacing |d|^alpha with alpha = 0.5 (centripetal); coincident neighbours get a tiny spacing.
    const auto knot = [](V3 a, V3 b) { return std::max(std::sqrt(length(b - a)), 1e-4f); };
    const float t0 = 0.0f;
    const float t1 = t0 + knot(p0, p1);
    const float t2 = t1 + std::sqrt(span);
    const float t3 = t2 + knot(p2, p3);
    const float t = t1 + (t2 - t1) * s;
    const V3 a1 = p0 * ((t1 - t) / (t1 - t0)) + p1 * ((t - t0) / (t1 - t0));
    const V3 a2 = p1 * ((t2 - t) / (t2 - t1)) + p2 * ((t - t1) / (t2 - t1));
    const V3 a3 = p2 * ((t3 - t) / (t3 - t2)) + p3 * ((t - t2) / (t3 - t2));
    const V3 b1 = a1 * ((t2 - t) / (t2 - t0)) + a2 * ((t - t0) / (t2 - t0));
    const V3 b2 = a2 * ((t3 - t) / (t3 - t1)) + a3 * ((t - t1) / (t3 - t1));
    return b1 * ((t2 - t) / (t2 - t1)) + b2 * ((t - t1) / (t2 - t1));
}

Pose samplePath(const std::vector<Key>& keys, float t)
{
    Pose pose;
    if (keys.empty()) {
        return pose;
    }
    const auto at = [](const Key& key) {
        Pose p;
        p.eye = key.eye;
        p.target = key.target;
        p.fovy = key.fovy;
        p.roll = key.roll;
        return p;
    };
    if (keys.size() == 1 || t <= keys.front().t) {
        return at(keys.front());
    }
    if (t >= keys.back().t) {
        return at(keys.back());
    }
    std::size_t i = 0;
    while (i + 2 < keys.size() && t >= keys[i + 1].t) {
        ++i;
    }
    const Key& k1 = keys[i];
    const Key& k2 = keys[i + 1];
    const float span = k2.t - k1.t;
    const float s = span > 0.0f ? (t - k1.t) / span : 1.0f;
    const auto point = [&](V3 Key::*member) {
        const V3 p1 = k1.*member;
        const V3 p2 = k2.*member;
        const V3 p0 = i > 0 ? keys[i - 1].*member : p1 + (p1 - p2);
        const V3 p3 = i + 2 < keys.size() ? keys[i + 2].*member : p2 + (p2 - p1);
        return catmullRom(p0, p1, p2, p3, s);
    };
    pose.eye = point(&Key::eye);
    pose.target = point(&Key::target);
    pose.fovy = k1.fovy + (k2.fovy - k1.fovy) * s;
    pose.roll = k1.roll + (k2.roll - k1.roll) * s;
    return pose;
}

V3 Spring::step(V3 goal, float omega, float dt)
{
    if (!primed) {
        reset(goal);
        return x;
    }
    const V3 delta = x - goal;
    const float decay = std::exp(-omega * dt);
    const V3 carry = (v + delta * omega) * dt;
    x = goal + (delta + carry) * decay;
    v = (v - carry * omega) * decay;
    return x;
}

bool Director::command(const std::string& line, std::string& message)
{
    std::istringstream in(line);
    std::vector<std::string> w;
    for (std::string word; in >> word;) {
        w.push_back(word);
    }
    if (w.empty()) {
        return true;
    }
    const auto bad = [&](const char* why) {
        message = std::string(why) + ": '" + line + "'";
        return false;
    };
    float f[8]{};
    const auto numbers = [&](std::size_t from, std::size_t count) {
        if (w.size() < from + count) {
            return false;
        }
        for (std::size_t i = 0; i < count; ++i) {
            if (!number(w[from + i], f[i])) {
                return false;
            }
        }
        return true;
    };
    if (w[0] == "key") {
        // key <t> <ex ey ez> <tx ty tz> <fovy> [roll]
        if (!inDefinition_ || (w.size() != 9 && w.size() != 10)) {
            return bad("key outside campath begin/end, or not t ex ey ez tx ty tz fovy [roll]");
        }
        Key key;
        float values[9]{};
        for (std::size_t i = 1; i < w.size(); ++i) {
            if (!number(w[i], values[i - 1])) {
                return bad("key needs numbers");
            }
        }
        key.t = values[0];
        key.eye = {values[1], values[2], values[3]};
        key.target = {values[4], values[5], values[6]};
        key.fovy = values[7];
        key.roll = w.size() == 10 ? values[8] : 0.0f;
        paths_[defining_].push_back(key);
        return true;
    }
    if (w[0] == "campath") {
        if (w.size() >= 3 && w[1] == "begin") {
            defining_ = w[2];
            inDefinition_ = true;
            paths_[defining_].clear();
            return true;
        }
        if (w.size() == 2 && w[1] == "end") {
            if (!inDefinition_) {
                return bad("campath end without begin");
            }
            inDefinition_ = false;
            std::vector<Key>& keys = paths_[defining_];
            std::stable_sort(keys.begin(), keys.end(), [](const Key& a, const Key& b) { return a.t < b.t; });
            if (keys.empty()) {
                return bad("campath without keys");
            }
            std::ostringstream note;
            note << "path " << defining_ << ": " << keys.size() << " keys over " << keys.back().t - keys.front().t << " s";
            message = note.str();
            return true;
        }
        if (w.size() >= 3 && w[1] == "play") {
            const auto found = paths_.find(w[2]);
            if (found == paths_.end() || found->second.empty()) {
                return bad("campath play: no such path");
            }
            Ease kind = Ease::Linear;
            float unused = 0.0f;
            if (!shotTail(w, 3, unused, kind)) {
                return bad("campath play <name> [ease in|out|inout|linear]");
            }
            mode_ = Mode::Path;
            path_ = w[2];
            ease_ = kind;
            time_ = 0.0f;
            return true;
        }
        if (w.size() == 3 && w[1] == "load") {
            return loadFile(w[2], message);
        }
        if (w.size() == 2 && w[1] == "stop") {
            mode_ = Mode::Off;
            return true;
        }
        return bad("campath begin <name> | end | play <name> [ease ...] | stop");
    }
    if (w[0] == "track") {
        if (w.size() == 2 && w[1] == "off") {
            track_.on = false;
            return true;
        }
        if (w.size() != 2 && !(w.size() == 6 && w[2] == "offset" && numbers(3, 3))) {
            return bad("track <tag|player> [offset x y z] | track off");
        }
        track_.on = true;
        track_.who = w[1];
        track_.offset = w.size() == 6 ? V3{f[0], f[1], f[2]} : V3{0.0f, 0.0f, 1.4f};
        return true;
    }
    if (w[0] == "orbit" || w[0] == "dolly") {
        // orbit <who> <radius> <height> <startDeg> <endDeg> <seconds> [fovy] [ease ...]
        // dolly <who> <fromDist> <toDist> <height> <bearingDeg> <seconds> [fovy] [ease ...]
        if (w.size() < 7 || !numbers(2, 5)) {
            return bad(w[0] == "orbit" ? "orbit <tag|player> <radius> <height> <startDeg> <endDeg> <seconds> [fovy] [ease ...]"
                                       : "dolly <tag|player> <fromDist> <toDist> <height> <bearingDeg> <seconds> [fovy] [ease ...]");
        }
        float fovy = 0.0f;
        Ease kind = Ease::Linear;
        if (!shotTail(w, 7, fovy, kind) || f[4] <= 0.0f) {
            return bad("bad shot options");
        }
        who_ = w[1];
        if (w[0] == "orbit") {
            mode_ = Mode::Orbit;
            a_ = f[0];
            height_ = f[1];
            deg0_ = f[2];
            deg1_ = f[3];
        } else {
            mode_ = Mode::Dolly;
            a_ = f[0];
            b_ = f[1];
            height_ = f[2];
            deg0_ = f[3];
        }
        seconds_ = f[4];
        fovy_ = fovy;
        ease_ = kind;
        time_ = 0.0f;
        return true;
    }
    if (w[0] == "dof") {
        if (w.size() == 2 && w[1] == "off") {
            dof_.on = false;
            return true;
        }
        float focus = 0.0f;
        float aperture = 0.0f;
        if (w.size() != 3 || !number(w[2], aperture) || aperture <= 0.0f
            || (w[1] != "track" && (!number(w[1], focus) || focus <= 0.0f))) {
            return bad("dof <focusDistance|track> <aperture f-number> | dof off");
        }
        dof_.on = true;
        dof_.track = w[1] == "track";
        dof_.focus = dof_.track ? dof_.focus : focus;
        dof_.fNumber = aperture;
        return true;
    }
    return bad("not a cinema line");
}

bool Director::loadFile(const std::string& path, std::string& message)
{
    std::ifstream in(path);
    if (!in) {
        message = "cannot read " + path;
        return false;
    }
    std::string line;
    std::string notes;
    for (int number = 1; std::getline(in, line); ++number) {
        if (const std::size_t hash = line.find('#'); hash != std::string::npos) {
            line.erase(hash);
        }
        std::string note;
        if (!command(line, note)) {
            message = path + ":" + std::to_string(number) + ": " + note;
            return false;
        }
        if (!note.empty()) {
            notes += (notes.empty() ? "" : "; ") + note;
        }
    }
    if (inDefinition_) {
        inDefinition_ = false;
        message = path + ": campath begin without end";
        return false;
    }
    message = path + ": " + (notes.empty() ? std::string("no paths") : notes);
    return true;
}

void Director::stop()
{
    mode_ = Mode::Off;
}

bool Director::subject(const std::string& who, float dt, const Resolve& resolve, V3& out)
{
    V3 position;
    if (!resolve || !resolve(who, position)) {
        if (springWho_ == who && spring_.primed) {
            out = spring_.x; // gone (despawned): hold where it was
            return true;
        }
        return false;
    }
    if (springWho_ != who) {
        springWho_ = who;
        spring_.reset(position);
    }
    out = spring_.step(position, kTrackOmega, dt);
    return true;
}

bool Director::evaluate(float dt, float defaultFovy, const Resolve& resolve, Pose& out)
{
    if (mode_ == Mode::Off) {
        return false;
    }
    const float shotTime = time_;
    time_ += std::max(dt, 0.0f);
    if (mode_ == Mode::Path) {
        const std::vector<Key>& keys = paths_[path_];
        const float span = keys.back().t - keys.front().t;
        const float t = span > 0.0f ? keys.front().t + ease(ease_, shotTime / span) * span : keys.front().t;
        out = samplePath(keys, t);
        if (track_.on) {
            V3 at;
            if (subject(track_.who, dt, resolve, at)) {
                out.target = at + track_.offset;
            }
        }
        return true;
    }
    // Orbit and dolly look at their own creature; `track` on the same creature sets the look-at offset.
    const V3 lookOffset = track_.on && track_.who == who_ ? track_.offset : V3{0.0f, 0.0f, 1.4f};
    V3 at;
    if (!subject(who_, dt, resolve, at)) {
        return false;
    }
    const float u = ease(ease_, shotTime / seconds_);
    out.fovy = fovy_ > 0.0f ? fovy_ : defaultFovy;
    out.roll = 0.0f;
    out.target = at + lookOffset;
    if (mode_ == Mode::Orbit) {
        const float angle = (deg0_ + (deg1_ - deg0_) * u) * kPi / 180.0f;
        out.eye = at + V3{a_ * std::cos(angle), a_ * std::sin(angle), height_};
    } else {
        const float bearing = deg0_ * kPi / 180.0f;
        const float distance = a_ + (b_ - a_) * u;
        out.eye = at + V3{distance * std::cos(bearing), distance * std::sin(bearing), height_};
    }
    return true;
}

} // namespace ke::cinema
