// campath_export.exe - the per-frame camera of one of our engine's recorded clips, for retailcap.dll to replay in
// retail. It runs the clip's cinema lines through the engine's own ke::cinema::Director (engine/src/app/Cinema.cpp,
// compiled in), so the path is evaluated by the same code that recorded the Remaster clip.
//
//   campath_export.exe <clip.txt> <out.csv> [--player x,y,z] [--fps 30] [--waitfor-ms N]
//
// Timing, as Application.cpp records with --record-fps 30 (Args.cpp: fixedDt = 1 / recordFps): `record start` and
// the shot line after it run on the same frame; recorded frame k shows Director::evaluate at shot time k * dt (dt
// accumulated in float, as Director::time_), one game step per recorded frame. The frame count is the script's
// waits between `record start` and `record stop` (15600 ms -> 468 frames at 30 fps, as the clips' run.log says).
// With no shot after `record start`, the last static `camera ex ey ez fx fy fz ux uy uz fovy` line holds.
// `orbit player ...` / `track player` need the player's feet position: --player.
//
// Pre-roll: the engine runs the input script from module time 0 at a fixed 1/fps step, so `record start` happens at
// module time = the script's waits before it. The CSV's first line `#preroll_ms,N` carries that time; retailcap
// starts capture frame 0 at the same module time, so whatever is timed from the module load (emitter loops, the
// birds of danm14aa) is at the same moment in both clips. A `waitfor` before `record start` lasts as long as the
// run needs; it counts as --waitfor-ms (default 0; the run.log says "input script: waitfor ... met after N ms").
//
// CSV: frame,eye_x,eye_y,eye_z,target_x,target_y,target_z,fovy,roll (KotOR world metres, z up, degrees).

#include "app/Cinema.h"

#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>

namespace {
std::vector<std::string> words(const std::string& line)
{
    std::istringstream in(line);
    std::vector<std::string> w;
    std::string s;
    while (in >> s) {
        w.push_back(s);
    }
    return w;
}
} // namespace

int main(int argc, char** argv)
{
    if (argc < 3) {
        std::fprintf(stderr, "usage: campath_export <clip.txt> <out.csv> [--player x,y,z] [--fps 30] [--waitfor-ms N]\n");
        return 2;
    }
    int fps = 30;
    double waitforMs = 0.0;
    bool havePlayer = false;
    ke::cinema::V3 player;
    for (int i = 3; i + 1 < argc; i += 2) {
        const std::string k = argv[i];
        if (k == "--fps") {
            fps = std::atoi(argv[i + 1]);
        } else if (k == "--waitfor-ms") {
            waitforMs = std::atof(argv[i + 1]);
        } else if (k == "--player") {
            havePlayer = std::sscanf(argv[i + 1], "%f,%f,%f", &player.x, &player.y, &player.z) == 3;
        }
    }
    std::ifstream in(argv[1]);
    if (!in) {
        std::fprintf(stderr, "cannot read %s\n", argv[1]);
        return 2;
    }
    ke::cinema::Director director;
    bool inCampath = false;
    bool recording = false;
    bool recorded = false;
    double recordMs = 0.0;
    double prerollMs = 0.0; // module time of `record start`
    int waitfors = 0;
    bool haveStatic = false;
    ke::cinema::Pose staticPose;
    std::string line;
    int lineNo = 0;
    std::string playLine;
    double playAtMs = -1.0;
    while (std::getline(in, line)) {
        ++lineNo;
        if (!line.empty() && line.back() == '\r') {
            line.pop_back();
        }
        const std::vector<std::string> w = words(line);
        if (w.empty() || w[0][0] == '#') {
            continue;
        }
        const std::string& op = w[0];
        const bool cinema = op == "campath" || op == "track" || op == "orbit" || op == "dolly" || op == "dof" ||
                            (inCampath && op == "key");
        if (op == "campath" && w.size() > 1) {
            inCampath = w[1] == "begin" ? true : w[1] == "end" ? false : inCampath;
        }
        if (cinema && recording && w.size() > 1 && w[1] == "play") {
            // A shot started mid-recording: the camera holds the static pose until then.
            playLine = line;
            playAtMs = recordMs;
        } else if (cinema) {
            std::string message;
            if (!director.command(line, message)) {
                std::fprintf(stderr, "%s:%d: %s\n", argv[1], lineNo, message.c_str());
                return 1;
            }
        } else if (op == "camera" && w.size() == 11) {
            staticPose.eye = {std::strtof(w[1].c_str(), nullptr), std::strtof(w[2].c_str(), nullptr),
                              std::strtof(w[3].c_str(), nullptr)};
            const ke::cinema::V3 f{std::strtof(w[4].c_str(), nullptr), std::strtof(w[5].c_str(), nullptr),
                                   std::strtof(w[6].c_str(), nullptr)};
            staticPose.target = staticPose.eye + f;
            staticPose.fovy = std::strtof(w[10].c_str(), nullptr);
            staticPose.roll = 0.0f;
            haveStatic = true;
            if (!(w[7] == "0" && w[8] == "0" && w[9] == "1")) {
                std::fprintf(stderr, "%s:%d: camera up other than 0 0 1 is not supported\n", argv[1], lineNo);
                return 1;
            }
        } else if (op == "record" && w.size() > 1 && w[1] == "start") {
            recording = true;
        } else if (op == "record" && w.size() > 1 && w[1] == "stop") {
            recording = false;
            recorded = true;
        } else if (op == "wait" && w.size() > 1 && recording) {
            recordMs += std::atof(w[1].c_str());
        } else if (op == "wait" && w.size() > 1 && !recorded) {
            prerollMs += std::atof(w[1].c_str());
        } else if (op == "waitfor" && !recording && !recorded) {
            prerollMs += waitforMs;
            ++waitfors;
        }
    }
    if (!recorded || recordMs <= 0.0) {
        std::fprintf(stderr, "%s: no record start ... wait ... record stop\n", argv[1]);
        return 1;
    }
    const int frames = static_cast<int>(std::lround(recordMs * fps / 1000.0));
    const float dt = static_cast<float>(1.0 / fps);
    const auto resolve = [&](const std::string& who, ke::cinema::V3& at) {
        if (who == "player" && havePlayer) {
            at = player;
            return true;
        }
        return false;
    };
    FILE* out = std::fopen(argv[2], "w");
    if (!out) {
        std::fprintf(stderr, "cannot write %s\n", argv[2]);
        return 2;
    }
    std::fprintf(out, "#preroll_ms,%.0f\n", prerollMs);
    std::fprintf(out, "frame,eye_x,eye_y,eye_z,target_x,target_y,target_z,fovy,roll\n");
    for (int k = 0; k < frames; ++k) {
        ke::cinema::Pose pose;
        if (!playLine.empty() && k * 1000.0 / fps >= playAtMs) {
            std::string message;
            if (!director.command(playLine, message)) {
                std::fprintf(stderr, "%s: %s\n", argv[1], message.c_str());
                std::fclose(out);
                return 1;
            }
            std::printf("shot starts at frame %d (%.0f ms)\n", k, playAtMs);
            playLine.clear();
        }
        if (director.active()) {
            if (!director.evaluate(dt, 55.0f, resolve, pose)) {
                std::fprintf(stderr, "frame %d: the shot cannot be evaluated (orbit/track need --player)\n", k);
                std::fclose(out);
                return 1;
            }
        } else if (haveStatic) {
            pose = staticPose;
        } else {
            std::fprintf(stderr, "no camera for the recording\n");
            std::fclose(out);
            return 1;
        }
        std::fprintf(out, "%d,%.6f,%.6f,%.6f,%.6f,%.6f,%.6f,%.6f,%.6f\n", k, pose.eye.x, pose.eye.y, pose.eye.z,
                     pose.target.x, pose.target.y, pose.target.z, pose.fovy, pose.roll);
    }
    std::fclose(out);
    std::printf("%s: %d frames at %d fps (%s), pre-roll %.0f ms", argv[2], frames, fps,
                director.active() ? "cinema shot" : "static camera", prerollMs);
    if (waitfors > 0) {
        std::printf(" (%d waitfor counted as %.0f ms each, --waitfor-ms)", waitfors, waitforMs);
    }
    std::printf("\n");
    return 0;
}
