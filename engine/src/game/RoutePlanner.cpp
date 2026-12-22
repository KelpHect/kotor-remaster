// The route a walking creature takes: retail's line test, waypoint route, local grid planner and smoothing. The
// walkmesh search in Pathfinding.cpp says whether the target can be reached; this says which way a body walks there.
//
// Retail, in order (004c3260):
//   1. The straight line is walked when the line test 004bcb70 passes it.
//   2. A creature with an attack target (+0x50c) less than 5 m from its goal (0051f4f0 sets path data +0x194), and any
//      creature in an area without waypoints, plans on the local grid from where it stands to the goal (004c1a00).
//   3. Otherwise 004c2200 routes over the PTH waypoints: the nearest waypoint each end sees (004bd770), a depth-limited
//      search between them (004c0b30, 004bdb00), then the legs to and from them, straight when the line is clear and on
//      the local grid when it is not. A leg that fails drops its waypoint for the next one of the route.
//   4. The joined polyline is shortened and its corners are cut (004c13e0, 004bfe20) with the same line test.
// A placeable keeps a route off it through that line test (00506650 tests the body's width against its non-walk faces
// at any height), a waypoint edge through it is not used, and the grid planner goes round it.
#include "core/Env.h"
#include <cstdio>
#include <cstdlib>
#include "game/Pathfinding.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdlib>
#include <limits>
#include <map>
#include <tuple>
#include <utility>

namespace ke::nav {

using kotor::Vec3;

namespace {

float gap2D(Vec3 a, Vec3 b)
{
    return std::hypot(a.x - b.x, a.y - b.y);
}

float gap3D(Vec3 a, Vec3 b)
{
    return std::sqrt((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y) + (a.z - b.z) * (a.z - b.z));
}

float cross(float ax, float ay, float bx, float by)
{
    return ax * by - ay * bx;
}

// 004ac340, in plan.
bool segmentsMeet(Vec3 a, Vec3 b, Vec3 c, Vec3 d)
{
    const float den = cross(b.x - a.x, b.y - a.y, d.x - c.x, d.y - c.y);
    if (den == 0.0f) {
        return false;
    }
    const float s = cross(c.x - a.x, c.y - a.y, d.x - c.x, d.y - c.y) / den;
    const float t = cross(c.x - a.x, c.y - a.y, b.x - a.x, b.y - a.y) / den;
    return s >= 0.0f && s <= 1.0f && t >= 0.0f && t <= 1.0f;
}

// 004aab50, in plan: whether the segment passes within `radius` of the point.
bool circleMeets(Vec3 centre, float radius, Vec3 a, Vec3 b)
{
    const float dx = b.x - a.x;
    const float dy = b.y - a.y;
    const float fx = a.x - centre.x;
    const float fy = a.y - centre.y;
    const float qa = dx * dx + dy * dy;
    const float qb = 2.0f * (fx * dx + fy * dy);
    const float qc = fx * fx + fy * fy - radius * radius;
    const float disc = qb * qb - 4.0f * qa * qc;
    if (qa < 1.0e-12f || disc < 0.0f) {
        return false;
    }
    const float root = std::sqrt(disc);
    const float t0 = (-qb - root) / (2.0f * qa);
    const float t1 = (-qb + root) / (2.0f * qa);
    return (t0 >= 0.0f && t0 <= 1.0f) || (t1 >= 0.0f && t1 <= 1.0f);
}

// 005972b0 for a body of `radius` moving from -> to: the rectangle swept on both sides of the line and past its end,
// the disc at the end, and a start inside the face.
class Sweep {
public:
    Sweep(Vec3 from, Vec3 to, float radius, float zLo, float zHi)
        : from_(from), to_(to), radius_(radius), zLo_(zLo), zHi_(zHi), length_(gap2D(from, to))
    {
        if (length_ <= 0.0f) {
            min_ = max_ = from;
            return;
        }
        dx_ = (to.x - from.x) / length_;
        dy_ = (to.y - from.y) / length_;
        const float sideX = -dy_ * radius;
        const float sideY = dx_ * radius;
        corner_[0] = {from.x + sideX, from.y + sideY, 0.0f};
        corner_[1] = {to.x + sideX + dx_ * radius, to.y + sideY + dy_ * radius, 0.0f};
        corner_[2] = {to.x - sideX + dx_ * radius, to.y - sideY + dy_ * radius, 0.0f};
        corner_[3] = {from.x - sideX, from.y - sideY, 0.0f};
        min_ = max_ = corner_[0];
        for (const Vec3& c : corner_) {
            min_.x = std::min(min_.x, c.x);
            min_.y = std::min(min_.y, c.y);
            max_.x = std::max(max_.x, c.x);
            max_.y = std::max(max_.y, c.y);
        }
        min_.x -= 0.01f;
        min_.y -= 0.01f;
        max_.x += 0.01f;
        max_.y += 0.01f;
    }

    Vec3 min() const { return min_; }
    Vec3 max() const { return max_; }

    bool misses(Vec3 boxMin, Vec3 boxMax) const
    {
        return length_ <= 0.0f || boxMax.x < min_.x || boxMin.x > max_.x || boxMax.y < min_.y || boxMin.y > max_.y;
    }

    bool meets(const SolidFace& solid) const
    {
        if (misses(solid.min, solid.max) || solid.min.z > zHi_ || solid.max.z < zLo_) {
            return false;
        }
        const std::array<Vec3, 3>& face = solid.v;
        bool inside[3];
        for (int i = 0; i < 3; ++i) {
            const Vec3& p = face[static_cast<std::size_t>(i)];
            const float along = (p.x - from_.x) * dx_ + (p.y - from_.y) * dy_;
            const float across = std::fabs((p.x - from_.x) * -dy_ + (p.y - from_.y) * dx_);
            inside[i] = along >= 0.0f && along <= length_ ? across <= radius_ : gap2D(p, to_) <= radius_;
            if (inside[i] && p.z >= zLo_ && p.z <= zHi_) {
                return true;
            }
        }
        for (int e = 0; e < 3; ++e) {
            const int n = (e + 1) % 3;
            if (inside[e] && inside[n]) {
                continue;
            }
            const Vec3& p = face[static_cast<std::size_t>(e)];
            const Vec3& q = face[static_cast<std::size_t>(n)];
            // The far end's line is not tested: the disc is.
            if (segmentsMeet(p, q, corner_[0], corner_[1]) || segmentsMeet(p, q, corner_[2], corner_[3])
                || segmentsMeet(p, q, corner_[3], corner_[0]) || circleMeets(to_, radius_ + 0.001f, p, q)) {
                return true;
            }
        }
        bool left = true;
        bool right = true;
        for (int e = 0; e < 3; ++e) {
            const Vec3& p = face[static_cast<std::size_t>(e)];
            const Vec3& q = face[static_cast<std::size_t>((e + 1) % 3)];
            const float side = cross(q.x - p.x, q.y - p.y, from_.x - p.x, from_.y - p.y);
            left = left && side >= 0.0f;
            right = right && side <= 0.0f;
        }
        // A face seen from the side covers no ground to stand on.
        return left != right;
    }

private:
    Vec3 from_;
    Vec3 to_;
    float radius_;
    float zLo_;
    float zHi_;
    float length_;
    float dx_ = 0.0f;
    float dy_ = 0.0f;
    std::array<Vec3, 4> corner_{};
    Vec3 min_;
    Vec3 max_;
};

// 004bbcc0 / 004bbd80: two slots a key; 004bbc50 clears them.
class Visited {
public:
    Visited() : slots_(512) {}

    bool find(int x, int y, int& cost, int& left) const
    {
        const std::size_t key = keyOf(x, y);
        for (const std::size_t at : {key, key + 256}) {
            if (slots_[at].x == x && slots_[at].y == y) {
                cost = slots_[at].cost;
                left = slots_[at].left;
                return true;
            }
        }
        return false;
    }

    void store(int x, int y, int cost, int left)
    {
        std::size_t at = keyOf(x, y);
        const Slot& slot = slots_[at];
        if ((slot.x != x || slot.y != y) && slot.cost <= cost && (slot.cost != cost || slot.left <= left)) {
            at += 256;
        }
        slots_[at] = {x, y, cost, left};
    }

private:
    struct Slot {
        int x = 0;
        int y = 0;
        int cost = std::numeric_limits<int>::min();
        int left = 0;
    };

    static std::size_t keyOf(int x, int y)
    {
        // Retail takes the signed remainder; with these grid sizes (at most a few hundred cells) it is not negative.
        return static_cast<std::size_t>((x * 17 + 6000 + y * 23) & 0xff);
    }

    std::vector<Slot> slots_;
};

// 004c1a00: the local planner. Its grid has the goal at (0, 0), the start at (0, n) and the body's radius as step.
class GridPlanner {
public:
    GridPlanner(const RouteTest& test, Vec3 start, Vec3 goal) : test_(test), start_(start), goal_(goal)
    {
        step_ = std::max(test.radius, 0.1f);
        const float length = gap2D(start, goal);
        if (length > 0.0f) {
            dirX_ = (start.x - goal.x) / length * step_;
            dirY_ = (start.y - goal.y) / length * step_;
        }
        rows_ = static_cast<int>(length / step_ + 0.5f);
    }

    // Retail also takes the closest result or gives up by the clock when one pass overruns its time slice; those depend
    // on the machine and are left out. The depth limit, n + 36, is the one that decides here.
    bool run(std::vector<Vec3>& out)
    {
        if (rows_ > kMaxRows) {
            return false;
        }
        for (int depth = rows_ + 2; depth < rows_ + 36;) {
            depth += 2;
            expanded_ = 0;
            stop_ = false;
            path_.clear();
            if (visit(0, 0, depth, 0, rows_)) {
                out.assign(1, start_);
                for (std::size_t i = 1; i < path_.size(); ++i) {
                    out.push_back(at(path_[i].first, path_[i].second));
                }
                return true;
            }
        }
        return false;
    }

private:
    struct Candidate {
        int cost;
        int x;
        int y;
    };

    static constexpr int kMaxExpanded = 64;
    static constexpr int kMaxRows = 512; // Not retail's: a guard on the recursion depth.

    Vec3 at(int x, int y) const
    {
        const float fx = static_cast<float>(x);
        const float fy = static_cast<float>(y);
        return {goal_.x + fx * dirY_ + fy * dirX_, goal_.y - fx * dirX_ + fy * dirY_, start_.z};
    }

    // The passes ask for the same lines again and again.
    bool walks(bool fromStart, int x, int y, int toX, int toY) const
    {
        auto [known, fresh] = lines_.try_emplace({fromStart, x, y, toX, toY}, false);
        if (fresh) {
            known->second = test_.clear(fromStart ? start_ : at(x, y), at(toX, toY));
        }
        return known->second;
    }

    // 004c0930.
    bool visit(std::size_t depth, int cost, int left, int x, int y)
    {
        path_.resize(depth);
        path_.emplace_back(x, y);
        if (x == 0 && y == 0) {
            return true;
        }
        if (std::abs(x) + std::abs(y) > left) {
            return false;
        }
        int seenCost = 0;
        int seenLeft = 0;
        if (visited_.find(x, y, seenCost, seenLeft) && !(cost <= seenCost && seenLeft < left)) {
            return false;
        }
        if (++expanded_ >= kMaxExpanded) {
            stop_ = true;
        }
        bool found = false;
        for (const Candidate& next : candidates(cost, left, x, y)) {
            if (found || stop_) {
                break;
            }
            found = visit(depth + 1, cost + next.cost, left - next.cost, next.x, next.y);
        }
        visited_.store(x, y, cost, left);
        return found;
    }

    // 004bcee0: the eight neighbours the body can walk to, nearest to the goal first. With four steps left, or every
    // sixth step, the goal itself is tried first and then the farthest clear point toward it.
    std::vector<Candidate> candidates(int cost, int left, int x, int y) const
    {
        if (left == 4 || (left > 4 && cost % 6 == 4)) {
            if (walks(cost == 0, x, y, 0, 0)) {
                return {{std::abs(x) + std::abs(y), 0, 0}};
            }
            bool found = false;
            Candidate best{};
            float part = 0.5f;
            for (float half = 0.25f; half > 0.005f; half *= 0.5f) {
                const int px = static_cast<int>(part * static_cast<float>(-x)) + x;
                const int py = static_cast<int>(part * static_cast<float>(-y)) + y;
                if ((px != x || py != y) && walks(cost == 0, x, y, px, py)) {
                    best = {std::abs(x - px) + std::abs(y - py), px, py};
                    found = true;
                    part += half;
                } else {
                    part -= half;
                }
            }
            if (found) {
                return {best};
            }
        }
        std::vector<Candidate> out;
        for (int dy = -1; dy <= 1; ++dy) {
            for (int dx = -1; dx <= 1; ++dx) {
                if ((dx == 0 && dy == 0) || !walks(cost == 0, x, y, x + dx, y + dy)) {
                    continue;
                }
                out.push_back({std::abs(dx) + std::abs(dy), x + dx, y + dy});
                for (std::size_t i = out.size() - 1; i > 0; --i) {
                    const auto reach = [](const Candidate& c) { return std::abs(c.x) + std::abs(c.y); };
                    if (reach(out[i]) <= reach(out[i - 1])) {
                        std::swap(out[i], out[i - 1]);
                    }
                }
            }
        }
        return out;
    }

    const RouteTest& test_;
    Vec3 start_;
    Vec3 goal_;
    float step_ = 0.1f;
    float dirX_ = 0.0f;
    float dirY_ = 0.0f;
    int rows_ = 0;
    int expanded_ = 0;
    bool stop_ = false;
    std::vector<std::pair<int, int>> path_;
    Visited visited_;
    mutable std::map<std::tuple<bool, int, int, int, int>, bool> lines_;
};

// 004c04e0 (004c0180 is the same with a limit of 1.1): goes on to the farthest later point in a clear line, and splits a
// leg of `limit` or more into pieces of one metre.
std::vector<Vec3> shorten(const RouteTest& test, const std::vector<Vec3>& in, bool split, bool skip, float limit)
{
    std::vector<Vec3> out{in.front()};
    std::vector<Vec3> pieces;
    const int last = static_cast<int>(in.size()) - 1;
    int i = 0;
    while (i < last || !pieces.empty()) {
        int advance = 0;
        const int tri = skip ? test.mesh.locate(out.back()) : -1;
        if (skip) {
            for (int j = last - i; j > 0;) {
                if (tri >= 0 && test.line(out.back(), in[static_cast<std::size_t>(i + j)], tri) == LineHit::Clear) {
                    advance = j;
                    break;
                }
                j = j < 5 ? j - 1 : j >> 1;
            }
        } else if (pieces.empty()) {
            advance = 1;
        }
        Vec3 next;
        if (advance > 0) {
            i += advance;
            pieces.clear();
            next = in[static_cast<std::size_t>(i)];
        } else if (pieces.empty()) {
            next = in[static_cast<std::size_t>(++i)];
        } else {
            next = pieces.back();
            pieces.pop_back();
        }
        const float length = gap2D(out.back(), next);
        if (split && length >= limit) {
            const Vec3 from = out.back();
            const Vec3 to = next;
            pieces.clear();
            for (float rest = length; rest > 0.0f; rest -= 1.0f) {
                const float t = rest / length;
                pieces.push_back({from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t,
                                  from.z + (to.z - from.z) * t});
            }
            next = pieces.back();
            pieces.pop_back();
        }
        out.push_back(next);
    }
    return out;
}

// 004be3a0: cuts the corner at b with the longest clear line between its two legs.
bool cutCorner(const RouteTest& test, Vec3 a, Vec3 b, Vec3 c, Vec3& p, Vec3& q)
{
    const float before = gap2D(a, b);
    const float after = gap2D(b, c);
    if (before < 1.0e-4f || after < 1.0e-4f
        || ((b.x - a.x) * (c.x - b.x) + (b.y - a.y) * (c.y - b.y)) / (before * after) >= 0.9f) {
        return false;
    }
    const float reach = std::min(before, after);
    const auto along = [](Vec3 from, Vec3 to, float t) {
        return Vec3{from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t, from.z + (to.z - from.z) * t};
    };
    bool found = false;
    float part = 0.5f;
    float half = 0.25f;
    for (bool first = true; first || half * reach > 0.1f; first = false, half *= 0.5f) {
        const Vec3 near = along(b, a, part * reach / before);
        const Vec3 far = along(b, c, part * reach / after);
        if (test.clear(near, far)) {
            p = near;
            q = far;
            found = true;
            part += half;
        } else {
            part -= half;
        }
    }
    return found;
}

// 004bfe20.
std::vector<Vec3> cutCorners(const RouteTest& test, const std::vector<Vec3>& in)
{
    std::vector<Vec3> out{in.front()};
    for (std::size_t i = 1; i + 1 < in.size(); ++i) {
        Vec3 p, q, a, b, c, d;
        if (!cutCorner(test, out.back(), in[i], in[i + 1], p, q)) {
            out.push_back(in[i]);
            continue;
        }
        if (cutCorner(test, out.back(), p, q, a, b)) {
            out.push_back(a);
            out.push_back(b);
            if (cutCorner(test, b, q, in[i + 1], c, d)) {
                out.push_back(c);
                out.push_back(d);
            } else {
                out.push_back(q);
            }
        } else {
            out.push_back(p);
            if (cutCorner(test, p, q, in[i + 1], a, b)) {
                out.push_back(a);
                out.push_back(b);
            } else {
                out.push_back(q);
            }
        }
    }
    out.push_back(in.back());
    return out;
}

// 004c0b30 / 004bdb00: the depth-limited search over the waypoints, neighbours nearest the goal first. Retail keeps its
// visited nodes in a two-slot hash by position; one record a node gives the same order of search without evictions.
class WaypointSearch {
public:
    WaypointSearch(const NavMesh& mesh, const RouteTest& test, int goal)
        : mesh_(mesh), test_(test), goal_(goal), seen_(mesh.waypoints().size())
    {
    }

    // `distance` is that between the ends of the route, not of the waypoints.
    bool run(int start, float distance, std::vector<int>& out)
    {
        float limit = distance * 0.25f + 10.0f;
        // Retail has no bound on the passes but its own 4096 nodes a pass and 100 frames a request; this is ours.
        for (int pass = 0; pass < kMaxPasses; ++pass) {
            limit += distance * 0.25f;
            expanded_ = 0;
            stop_ = false;
            path_.clear();
            if (visit(0, 0.0f, limit, start)) {
                out = path_;
                return true;
            }
            if (stop_) {
                return false;
            }
        }
        return false;
    }

private:
    static constexpr int kMaxExpanded = 4096;
    static constexpr int kMaxPasses = 32;

    struct Seen {
        bool known = false;
        float cost = 0.0f;
        float left = 0.0f;
    };

    Vec3 point(int node) const { return mesh_.waypoints()[static_cast<std::size_t>(node)].point; }

    bool visit(std::size_t depth, float cost, float left, int node)
    {
        path_.resize(depth);
        path_.push_back(node);
        if (node == goal_) {
            return true;
        }
        Seen& seen = seen_[static_cast<std::size_t>(node)];
        if (left < gap2D(point(node), point(goal_)) || (seen.known && (seen.cost < cost || left <= seen.left))) {
            return false;
        }
        if (++expanded_ >= kMaxExpanded) {
            stop_ = true;
        }
        seen = {true, cost, left};
        std::vector<std::pair<float, int>> next;
        for (const int other : mesh_.waypoints()[static_cast<std::size_t>(node)].neighbours) {
            auto [edge, fresh] = edges_.try_emplace({node, other}, false);
            if (fresh) {
                edge->second = test_.edgeOpen(node, other);
            }
            if (edge->second) {
                next.emplace_back(gap2D(point(other), point(goal_)), other);
            }
        }
        std::stable_sort(next.begin(), next.end(), [](const auto& l, const auto& r) { return l.first < r.first; });
        for (const auto& [far, other] : next) {
            if (stop_) {
                break;
            }
            const float length = test_.edgeCost(node, other);
            if (visit(depth + 1, cost + length, left - length, other)) {
                return true;
            }
        }
        return false;
    }

    const NavMesh& mesh_;
    const RouteTest& test_;
    int goal_;
    int expanded_ = 0;
    bool stop_ = false;
    std::vector<int> path_;
    std::vector<Seen> seen_;
    std::map<std::pair<int, int>, bool> edges_; // Asked again on every pass.
};

} // namespace

SolidFace makeSolidFace(std::array<Vec3, 3> v)
{
    SolidFace face;
    face.v = v;
    face.min = {std::min({v[0].x, v[1].x, v[2].x}), std::min({v[0].y, v[1].y, v[2].y}), std::min({v[0].z, v[1].z, v[2].z})};
    face.max = {std::max({v[0].x, v[1].x, v[2].x}), std::max({v[0].y, v[1].y, v[2].y}), std::max({v[0].z, v[1].z, v[2].z})};
    return face;
}

int RoomFaces::column(float at) const
{
    return std::clamp(static_cast<int>(std::floor((at - x) / kCell)), 0, std::max(columns - 1, 0));
}

int RoomFaces::row(float at) const
{
    return std::clamp(static_cast<int>(std::floor((at - y) / kCell)), 0, std::max(rows - 1, 0));
}

void RoomFaces::index()
{
    cells.clear();
    if (faces.empty()) {
        return;
    }
    Vec3 lo = faces.front().min;
    Vec3 hi = faces.front().max;
    for (const SolidFace& face : faces) {
        lo = {std::min(lo.x, face.min.x), std::min(lo.y, face.min.y), 0.0f};
        hi = {std::max(hi.x, face.max.x), std::max(hi.y, face.max.y), 0.0f};
    }
    x = lo.x;
    y = lo.y;
    columns = static_cast<int>((hi.x - lo.x) / kCell) + 1;
    rows = static_cast<int>((hi.y - lo.y) / kCell) + 1;
    cells.resize(static_cast<std::size_t>(columns) * static_cast<std::size_t>(rows));
    for (std::size_t i = 0; i < faces.size(); ++i) {
        for (int r = row(faces[i].min.y); r <= row(faces[i].max.y); ++r) {
            for (int c = column(faces[i].min.x); c <= column(faces[i].max.x); ++c) {
                cells[static_cast<std::size_t>(r * columns + c)].push_back(static_cast<std::uint32_t>(i));
            }
        }
    }
}

// ---- the line test -----------------------------------------------------------

LineHit RouteTest::line(Vec3 from, Vec3 to, int fromTri, int* endTri) const
{
    const int tri = fromTri >= 0 ? fromTri : mesh.locate(from);
    if (tri < 0) {
        return LineHit::OffMesh;
    }
    if (gap2D(from, to) < 1.0e-6f) {
        if (endTri != nullptr) {
            *endTri = tri;
        }
        return LineHit::Clear;
    }
    const RayResult ray = mesh.ray(from, tri, to, closed);
    // Retail goes room by room; which of the three stops the line makes no difference to a route, so the cheap ones go
    // first.
    if (!ray.clear) {
        return ray.hitDoor >= 0 ? LineHit::Door : LineHit::OffMesh;
    }
    if (const LineHit hit = objects(from, to); hit != LineHit::Clear) {
        return hit;
    }
    // 00579680 over each room the line passes, up to the body's height over the floor it crosses.
    std::vector<RoomSpan> spans;
    mesh.ray(from, tri, to, closed, &spans);
    for (const RoomSpan& span : spans) {
        const Sweep sweep(span.from, span.to, radius, span.zMin - 0.1f, span.zMax + height + 0.1f);
        if (span.room >= 0 && static_cast<std::size_t>(span.room) < mesh.roomFaces().size()) {
            const RoomFaces& room = mesh.roomFaces()[static_cast<std::size_t>(span.room)];
            const int lastRow = room.row(sweep.max().y);
            const int lastColumn = room.column(sweep.max().x);
            for (int row = room.row(sweep.min().y); row <= lastRow && !room.cells.empty(); ++row) {
                for (int column = room.column(sweep.min().x); column <= lastColumn; ++column) {
                    for (const std::uint32_t face : room.cells[static_cast<std::size_t>(row * room.columns + column)]) {
                        if (sweep.meets(room.faces[face])) {
                            return LineHit::Room;
                        }
                    }
                }
            }
        }
    }
    if (endTri != nullptr) {
        *endTri = ray.endTri;
    }
    return body(from, to) != nullptr ? LineHit::Creature : LineHit::Clear;
}

// 004bc590: a creature stands closer to the line than both creature spaces and a centimetre.
const RouteBody* RouteTest::body(Vec3 from, Vec3 to) const
{
    const float dx = to.x - from.x;
    const float dy = to.y - from.y;
    const float square = dx * dx + dy * dy;
    for (const RouteBody& other : bodies) {
        const float ox = other.position.x - from.x;
        const float oy = other.position.y - from.y;
        const float t = square > 0.0f ? std::clamp((ox * dx + oy * dy) / square, 0.0f, 1.0f) : 0.0f;
        if (std::hypot(ox - dx * t, oy - dy * t) < space + 0.01f + other.space) {
            return &other;
        }
    }
    return nullptr;
}

// An edge a creature stands on costs the way round that creature.
float RouteTest::edgeCost(int a, int b) const
{
    const Vec3 from = mesh.waypoints()[static_cast<std::size_t>(a)].point;
    const Vec3 to = mesh.waypoints()[static_cast<std::size_t>(b)].point;
    const float length = gap2D(from, to);
    const RouteBody* other = body(from, to);
    if (other == nullptr || length <= 0.0f) {
        return length;
    }
    const float off = (other->personal + radius) / length;
    const Vec3 round{other->position.x - (to.y - from.y) * off, other->position.y + (to.x - from.x) * off, 0.0f};
    return gap2D(round, to) + gap2D(from, round);
}

// 00506650 / 004bbe20: the area's placeables and doors, at any height (004bcb70 gives it 1000 m each way).
LineHit RouteTest::objects(Vec3 from, Vec3 to) const
{
    constexpr float kAnyHeight = 1.0e6f;
    return objects(from, to, -kAnyHeight, kAnyHeight);
}

LineHit RouteTest::objects(Vec3 from, Vec3 to, float zLo, float zHi, std::size_t* hitEntity) const
{
    const Sweep sweep(from, to, radius, zLo, zHi);
    for (const SolidObject& object : mesh.solids()) {
        if (sweep.misses(object.min, object.max) || object.min.z > zHi || object.max.z < zLo) {
            continue;
        }
        if (object.door < 0 && entities != nullptr && object.entity < entities->size()
            && (*entities)[object.entity].dead) {
            continue;
        }
        if (object.door >= 0) {
            // 005890f0 takes the walkmesh of the door's open state (+0x2cc).
            const std::size_t d = static_cast<std::size_t>(object.door);
            if (d >= doorStates.size() || doorStates[d] != object.doorState) {
                continue;
            }
        }
        for (const SolidFace& face : object.faces) {
            if (sweep.meets(face)) {
                if (hitEntity != nullptr) {
                    *hitEntity = object.entity;
                }
                return object.door >= 0 ? LineHit::Door : LineHit::Placeable;
            }
        }
    }
    return LineHit::Clear;
}

// 004bdb00: a placeable across the edge takes it out of the search, a door that can open does not. A door that is
// closed takes it out here too: whether the way leads through a closed door is findPath's answer (DoorBlocked).
bool RouteTest::edgeOpen(int a, int b) const
{
    const std::vector<Waypoint>& nodes = mesh.waypoints();
    if (a < 0 || b < 0 || static_cast<std::size_t>(a) >= nodes.size() || static_cast<std::size_t>(b) >= nodes.size()) {
        return false;
    }
    const Vec3 from = nodes[static_cast<std::size_t>(a)].point;
    const Vec3 to = nodes[static_cast<std::size_t>(b)].point;
    for (std::size_t d = 0; d < mesh.doors().size() && d < closed.size(); ++d) {
        if (closed[d] != 0 && segmentsMeet(from, to, mesh.doors()[d].a, mesh.doors()[d].b)) {
            return false;
        }
    }
    return objects(from, to) != LineHit::Placeable;
}

// 004be5e0 without the creatures: a spot the body can stand on.
bool RouteTest::stands(Vec3 point) const
{
    const Vec3 from{point.x - 0.01f, point.y - 0.01f, point.z};
    const Vec3 to{point.x + 0.01f, point.y + 0.01f, point.z};
    const LineHit hit = line(from, to);
    // Retail 004be5e0 ends with 004bc590(.., a8 = 0), for which 004bba40 counts every creature within both creature
    // spaces and a centimetre of the point (all but the walker +0x2c, its target +0x30, the dead): such a point is
    // unsafe. Not ported yet: the walking line test here (GameSession::routeTest bodies) still leaves out creatures
    // near the start and the goal, which 004bba40 does not, so creatures crowd into each other, and counting them
    // here then moves walkers by up to 2 m at every plan (kotor_walk_tatooine_hunt_departure loses its party to the
    // Dark Jedi). Both go in together.
    return hit == LineHit::Clear || hit == LineHit::Creature;
}

// ---- the route ---------------------------------------------------------------

void NavMesh::setPlanData(const kotor::Scene& scene, std::vector<SolidObject> solids, std::vector<Waypoint> waypoints)
{
    solids_ = std::move(solids);
    waypoints_ = std::move(waypoints);
    roomFaces_.clear();
    for (const kotor::CollisionFacet& facet : scene.collision) {
        if (facet.walkable) {
            continue;
        }
        if (facet.room >= roomFaces_.size()) {
            roomFaces_.resize(facet.room + 1);
        }
        roomFaces_[facet.room].faces.push_back(makeSolidFace({scene.collisionVertices[facet.a],
                                                        scene.collisionVertices[facet.b],
                                                        scene.collisionVertices[facet.c]}));
    }
    for (RoomFaces& room : roomFaces_) {
        room.index();
    }
    // A waypoint has no height: it takes that of the floor under it. Where floors lie above each other that is the
    // lowest, and planRoute drops a plan that leaves the search's floor.
    for (Waypoint& waypoint : waypoints_) {
        bool found = false;
        for (std::size_t t = 0; t < tris_.size(); ++t) {
            if (containsPoint(static_cast<int>(t), waypoint.point.x, waypoint.point.y)) {
                const float z = height(static_cast<int>(t), waypoint.point.x, waypoint.point.y);
                waypoint.point.z = found ? std::min(waypoint.point.z, z) : z;
                found = true;
            }
        }
    }
}

// 004bd770: the nearest waypoint with a clear line to it, looked for in a square that grows by 10 m a side.
int NavMesh::nearestWaypoint(const RouteTest& test, Vec3 point) const
{
    float best = std::numeric_limits<float>::max();
    int found = -1;
    const int tri = locate(point);
    for (float reach = 10.0f; found < 0 && reach <= 510.0f; reach += 10.0f) {
        bool any = false;
        for (std::size_t i = 0; i < waypoints_.size(); ++i) {
            const Vec3 node = waypoints_[i].point;
            const float side = std::max(std::fabs(node.x - point.x), std::fabs(node.y - point.y));
            any = any || side > reach;
            if (side > reach || (reach > 10.0f && side <= reach - 10.0f)) {
                continue;
            }
            const float distance = gap2D(node, point);
            if (distance >= best) {
                continue;
            }
            if (const LineHit hit = test.line(point, node, tri); hit == LineHit::Clear || hit == LineHit::Creature) {
                best = distance;
                found = static_cast<int>(i);
            }
        }
        if (!any) {
            break;
        }
    }
    return found;
}

namespace {
// Diagnostic only (KOTOR_PATHTRACE): the stages of a waypoint route.
bool stageTraceOn()
{
    static const bool on = [] {
        const bool set = ke::envValue("KOTOR_PATHTRACE").has_value();
        return set;
    }();
    return on;
}

void traceStage(const char* name, const RouteTest& test, const std::vector<Vec3>& points)
{
    if (!stageTraceOn()) {
        return;
    }
    std::fprintf(stdout, "[INFO] PATHSTAGE %s", name);
    for (std::size_t i = 0; i < points.size(); ++i) {
        std::fprintf(stdout, " (%.3f,%.3f)", static_cast<double>(points[i].x), static_cast<double>(points[i].y));
        if (i > 0) {
            const LineHit hit = test.line(points[i - 1], points[i]);
            if (hit != LineHit::Clear) {
                std::fprintf(stdout, "!%d", static_cast<int>(hit));
            }
        }
    }
    std::fprintf(stdout, "\n");
}
} // namespace

// 004c2200. False when no route was found; `out` runs from start to goal.
bool NavMesh::waypointRoute(const RouteTest& test, Vec3 start, Vec3 goal, std::vector<Vec3>& out) const
{
    const int first = nearestWaypoint(test, start);
    const int last = first < 0 ? -1 : nearestWaypoint(test, goal);
    if (last < 0) {
        return false;
    }
    std::vector<int> nodes{first};
    if (first != last && !WaypointSearch(*this, test, last).run(first, gap3D(start, goal), nodes)) {
        return false;
    }
    const auto pointOf = [&](int node) { return waypoints_[static_cast<std::size_t>(node)].point; };
    // The leg to the route and the leg from it: straight, else on the grid, else from the next waypoint.
    // The legs of a route over more than one waypoint ignore the creatures (+0x210).
    RouteTest bare = test;
    bare.bodies.clear();
    const RouteTest& legTest = nodes.size() > 1 ? bare : test;
    const auto leg = [&](bool head, std::vector<Vec3>& points) {
        while (!nodes.empty()) {
            const Vec3 node = pointOf(head ? nodes.front() : nodes.back());
            const Vec3 from = head ? start : node;
            const Vec3 to = head ? node : goal;
            // Retail tests the last leg from the goal.
            const LineHit hit = head ? legTest.line(from, to) : legTest.line(to, from);
            if (hit == LineHit::Clear || (!head && hit == LineHit::Creature)) {
                points = {from, to};
                return true;
            }
            if (GridPlanner(legTest, from, to).run(points)) {
                return true;
            }
            if (nodes.size() < 2) {
                return false;
            }
            nodes.erase(head ? nodes.begin() : nodes.end() - 1);
        }
        return false;
    };
    std::vector<Vec3> headLeg;
    std::vector<Vec3> tailLeg;
    if (!leg(true, headLeg) || !leg(false, tailLeg)) {
        return false;
    }
    out.assign(headLeg.begin(), headLeg.end() - 1);
    for (const int node : nodes) {
        out.push_back(pointOf(node));
    }
    out.insert(out.end(), tailLeg.begin() + 1, tailLeg.end());
    traceStage("head", test, headLeg);
    traceStage("joined", test, out);
    RouteTest wide = test;
    wide.radius += 0.001f;
    out = shorten(wide, out, true, false, 5.0f);
    out = shorten(wide, out, true, true, 1.1f);
    traceStage("shortened", test, out);
    out = shorten(wide, out, false, true, 1.1f);
    out = cutCorners(test, out);
    // A PTH edge can run through the swung leaf of an open door. The room ray
    // accepts that edge, but the body sweep aborts it on every retry. Keep the
    // waypoint route on either side and walk around the leaf on the local grid.
    for (std::size_t i = 1; i < out.size(); ++i) {
        std::size_t hit = static_cast<std::size_t>(-1);
        if (bare.entities == nullptr
            || bare.objects(out[i - 1], out[i], -1.0e6f, 1.0e6f, &hit) != LineHit::Door
            || hit >= bare.entities->size() || !(*bare.entities)[hit].open) {
            continue;
        }
        std::size_t end = i;
        while (end < out.size() && !bare.stands(out[end])) {
            ++end;
        }
        std::vector<Vec3> detour;
        if (end == out.size() || !GridPlanner(bare, out[i - 1], out[end]).run(detour) || detour.size() < 2) {
            continue;
        }
        detour.back() = out[end];
        if (!bare.clear(detour[detour.size() - 2], detour.back())) {
            continue;
        }
        out.erase(out.begin() + i, out.begin() + end + 1);
        out.insert(out.begin() + i, detour.begin() + 1, detour.end());
        i += detour.size() - 2;
    }
    traceStage("cut", test, out);
    return true;
}

// 004be860. The point itself when the body stands there (004be5e0); else square rings of half-width r from 1 m, growing
// by the body's radius (+0x4) while r < reach: first the ring's bottom row from x - r, then its left column from y - r +
// step, each while below the far side (the loops step the rows by 2r and stop at the top row and the right column). A
// spot must stand and, when the point itself is on the walkmesh (00506400) and `lineTest` is set, see the point: the
// planner's line from the spot (004bcb70) is clear or meets only a creature on the row, and is anything but off the mesh
// on the column. 0050ca10, which both also ask, is not ported.
bool NavMesh::safeSpot(const RouteTest& test, Vec3 point, float reach, bool lineTest, Vec3& out) const
{
    out = point;
    if (test.stands(point)) {
        return true;
    }
    const bool sees = lineTest && locate(point) >= 0;
    const float step = test.radius;
    if (step <= 0.0f) {
        return false;
    }
    const auto accept = [&](float x, float y, bool row) {
        const int tri = locate({x, y, point.z});
        if (tri < 0) {
            return false;
        }
        const Vec3 spot{x, y, height(tri, x, y)};
        // A replacement for a physically blocked point must leave room for
        // the walker. stands() alone also accepts occupied points.
        if (!test.stands(spot) || test.body(spot, spot) != nullptr) {
            return false;
        }
        if (sees) {
            const LineHit hit = test.line(spot, point, tri);
            if (row ? (hit != LineHit::Clear && hit != LineHit::Creature) : hit == LineHit::OffMesh) {
                return false;
            }
        }
        out = spot;
        return true;
    };
    for (float r = 1.0f; r < reach; r += step) {
        const float x0 = point.x - r;
        const float x1 = point.x + r;
        const float y0 = point.y - r;
        const float y1 = point.y + r;
        for (float x = x0; x < x1; x += step) {
            if (accept(x, y0, true)) {
                return true;
            }
        }
        for (float y = y0 + step; y < y1 - step; y += step) {
            if (accept(x0, y, false)) {
                return true;
            }
        }
    }
    return false;
}

RouteKind NavMesh::planRoute(PathResult& path, const RouteTest& test, bool grid) const
{
    // The way to a closed door is planned too; a target nothing leads to keeps the search's way to the nearest spot.
    if (path.status == PathStatus::Unreachable || path.status == PathStatus::NoMesh || path.points.size() < 2) {
        return RouteKind::Kept;
    }
    const Vec3 start = path.points.front();
    const Vec3 end = path.points.back();
    if (test.clear(start, end)) {
        path.points = {start, end};
        path.length = gap3D(start, end);
        return RouteKind::Straight;
    }
    // The waypoint plan moves a start or goal nobody can stand on to a safe spot (004c2200, below). The local grid plan
    // (004c1a00) was not traced for it: there the plan runs between the first and last spots of the search's way where
    // the body can stand, with the parts cut off before and after (the walking step tests the placeables as the plan
    // does, 00512fd0, so a stride into one ends the walk).
    std::vector<Vec3> head;
    std::vector<Vec3> tail;
    const auto trim = [&](std::vector<Vec3>& way, std::vector<Vec3>& cut) {
        constexpr float kStep = 0.1f;
        constexpr int kMaxSteps = 60;
        int steps = 0;
        while (way.size() >= 2 && !test.stands(way.back())) {
            if (++steps > kMaxSteps) {
                return false;
            }
            if (cut.empty()) {
                cut.push_back(way.back());
            }
            const Vec3 from = way.back();
            const Vec3 to = way[way.size() - 2];
            const float length = gap2D(from, to);
            if (length <= kStep) {
                way.pop_back();
                cut.push_back(way.back());
            } else {
                const float t = kStep / length;
                way.back() = {from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t,
                              from.z + (to.z - from.z) * t};
            }
        }
        return way.size() >= 2;
    };
    std::vector<Vec3> way = path.points;
    const bool waypointPlan = !grid && !waypoints_.empty();
    if (waypointPlan) {
        // 004c2200: a start or goal nobody can stand on moves to the safe spot 004be860 finds within 2 m (0x40000000,
        // line test on): the goal at 004c2347, the start at 004c22b8, where the creature is put on it (004cd1a0). With
        // no safe spot the point stays as it is.
        constexpr float kSafeReach = 2.0f;
        Vec3 safe;
        if (!test.stands(way.back()) && safeSpot(test, way.back(), kSafeReach, true, safe)) {
            if (stageTraceOn()) {
                const Vec3 p = way.back();
                const Vec3 a{p.x - 0.01f, p.y - 0.01f, p.z};
                const Vec3 b{p.x + 0.01f, p.y + 0.01f, p.z};
                std::size_t entity = static_cast<std::size_t>(-1);
                test.objects(a, b, -1.0e6f, 1.0e6f, &entity);
                std::fprintf(stdout, "[INFO] PATHSTAGE goal (%.3f,%.3f,%.3f) stands=0 hit=%d entity=%d radius=%.3f -> (%.3f,%.3f)\n",
                             static_cast<double>(p.x), static_cast<double>(p.y), static_cast<double>(p.z),
                             static_cast<int>(test.line(a, b)), static_cast<int>(entity), static_cast<double>(test.radius),
                             static_cast<double>(safe.x), static_cast<double>(safe.y));
                std::fflush(stdout);
            }
            way.back() = safe;
        }
        if (!test.stands(way.front()) && safeSpot(test, way.front(), kSafeReach, true, safe)) {
            way.front() = safe;
            path.startMoved = true;
        }
    } else {
        if (!trim(way, tail)) {
            return RouteKind::Kept;
        }
        std::reverse(way.begin(), way.end());
        if (!trim(way, head)) {
            return RouteKind::Kept;
        }
        std::reverse(way.begin(), way.end());
    }
    const Vec3 from = way.front();
    const Vec3 to = way.back();
    std::vector<Vec3> route;
    RouteKind kind = RouteKind::Kept;
    if (!tail.empty() && gap2D(from, to) <= test.radius) {
        route = {from, to}; // At the object already.
        kind = RouteKind::Straight;
    } else if (test.clear(from, to)) {
        route = {from, to};
        kind = RouteKind::Straight;
    } else if (grid || waypoints_.empty()) {
        if (GridPlanner(test, from, to).run(route)) {
            // 004c15f0, 004bfe20.
            route = shorten(test, route, true, false, 1.1f);
            route = shorten(test, route, true, true, 1.1f);
            route = shorten(test, route, false, true, 1.1f);
            route = cutCorners(test, route);
            kind = RouteKind::Grid;
        }
    } else if (waypointRoute(test, from, to, route)) {
        kind = RouteKind::Waypoints;
    }
    if (kind == RouteKind::Kept) {
        return kind;
    }
    // Heights, and the walkmesh along it: a waypoint on another floor must not lead off this one.
    int tri = locate(from);
    for (std::size_t i = 1; i < route.size(); ++i) {
        const RayResult ray = tri < 0 ? RayResult{} : this->ray(route[i - 1], tri, route[i], test.closed);
        if (!ray.clear) {
            return RouteKind::Kept;
        }
        route[i].z = ray.end.z;
        tri = ray.endTri;
    }
    if (std::fabs(route.back().z - to.z) > 0.5f) {
        return RouteKind::Kept;
    }
    std::vector<Vec3> points(head.begin(), head.end());
    points.insert(points.end(), route.begin(), route.end());
    path.points.clear();
    path.length = 0.0f;
    for (const Vec3& point : points) {
        if (!path.points.empty()) {
            const float length = gap2D(path.points.back(), point);
            if (length <= 1.0e-3f) {
                continue;
            }
            path.length += gap3D(path.points.back(), point);
        }
        path.points.push_back(point);
    }
    if (path.points.size() == 1) {
        path.points.push_back(path.points.front());
    }
    return kind;
}

} // namespace ke::nav
