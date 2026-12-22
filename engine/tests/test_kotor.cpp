#include "app/Cinema.h"
#include "app/FramePacer.h"
#include "game/DialogueShots.h"
#include "kotor/Formats.h"
#include "kotor/ParticleVfx.h"
#include "kotor/SceneLight.h"
#include "kotor/SaveTransaction.h"
#include "kotor/SciFi.h"
#include "kotor/SurfaceMaterial.h"
#include "kotor/TextureCache.h"
#include "render/Culling.h"
#include "kotor/Water.h"
#include "render/GpuSafety.h"
#include "render/SpirvCapabilities.h"
#include "render/RemasterSettings.h"
#include "render/SaberLights.h"
#include "script/ActionTable.h"
#include "script/Ncs.h"
#include "script/Random.h"
#include "script/Vm.h"
#include "script/World.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <limits>
#include <map>
#include <string>
#include <vector>

namespace {

int failures = 0;

void expect(bool condition, const char* what)
{
    if (!condition) {
        std::cerr << "FAIL: " << what << '\n';
        ++failures;
    } else {
        std::cout << "ok: " << what << '\n';
    }
}

void testSaveTransaction()
{
    namespace fs = std::filesystem;
    namespace slot = ke::kotor::saveSlot;
    const auto root = fs::temp_directory_path()
        / ("kotor-slot-" + std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
    if (!fs::create_directory(root)) {
        throw std::runtime_error("could not reserve save test directory");
    }
    const auto write = [](const fs::path& dir, char value) {
        for (const char* name : slot::files) {
            std::ofstream(dir / name) << value;
        }
    };
    const auto complete = [&](char value) {
        return std::all_of(slot::files.begin(), slot::files.end(), [&](const char* name) {
            return std::ifstream(root / name).get() == value;
        });
    };
    std::ofstream(root / "notes.txt") << 'x';
    slot::replace(root, [&](const fs::path& stage) { write(stage, 'a'); });
    bool failed = false;
    try {
        slot::replace(root, [&](const fs::path& stage) {
            write(stage, 'b');
            throw std::runtime_error("simulated validation failure");
        });
    } catch (const std::runtime_error&) {
        failed = true;
    }
    expect(failed && complete('a'), "failed validation preserves live slot");
    slot::replace(root, [&](const fs::path& stage) { write(stage, 'c'); });
    expect(complete('c'), "successful replacement publishes all files");
    bool recovered = true;
    for (std::size_t moves = 0; moves <= 2 * slot::files.size(); ++moves) {
        const auto pending = root / ".kotor-save-pending";
        fs::create_directories(pending / "slot-v1");
        fs::create_directory(pending / "previous");
        fs::create_directory(pending / "next");
        write(pending / "next", 'd');
        for (std::size_t i = 0; i < moves; ++i) {
            const char* name = slot::files[i / 2];
            if (i % 2 == 0) {
                fs::rename(root / name, pending / "previous" / name);
            } else {
                fs::rename(pending / "next" / name, root / name);
            }
        }
        slot::recover(root);
        slot::recover(root);
        recovered = recovered && complete('c') && !fs::exists(pending);
    }
    expect(recovered, "all interrupted promotion steps roll back to the previous slot");
    expect(std::ifstream(root / "notes.txt").get() == 'x', "save replacement preserves unrelated files");
    fs::remove_all(root);
}

// Retail, logged at 005a13d0 and 006bd260 on end_trask01: index 9, step 1, forward; lines get
// 2, 2, 3 and the spoken reply on the third line's list gets 2. A constant 2 fails on the 3.
void testDialogueShots()
{
    ke::DialogueShots shots("end_trask01");
    expect(shots.enterEntry(52, 0) == 2, "first line is angle 2");
    shots.beginReplies();
    expect(shots.offerReply(1, 0) == 2, "first reply list is angle 2");
    expect(shots.enterEntry(53, 0) == 2, "index 11 is angle 2");
    shots.beginReplies();
    expect(shots.offerReply(2, 0) == 1, "index 12 is angle 1");
    expect(shots.enterEntry(54, 0) == 3, "index 13 is angle 3");
    shots.beginReplies();
    expect(shots.offerReply(3, 0) == 2, "index 14 is angle 2");
    expect(shots.offerReply(4, 0) == 2, "one list shares one step");
    expect(shots.enterEntry(55, 6) == 6, "an authored angle is kept");
    expect(shots.enterEntry(53, 0) == 2, "a revisited line keeps its angle");
    ke::DialogueShots other("a");
    expect(other.enterEntry(0, 0) == 2, "first line is angle 2 on any seed");
}

// ACT_200 lowers the tag (005e6080): k_ptar_attack finds tag "droid1" as "Droid1".
// A creature's bearing is the way it faces and its model faces +Y; a door turns by Bearing itself.
void testCreatureDrawBearing()
{
    ke::kotor::Entity creature;
    creature.kind = ke::kotor::EntityKind::Creature;
    creature.bearing = 1.0f;
    const float yaw = creature.drawBearing();
    // Model +Y under a turn of yaw.
    const float fx = -std::sin(yaw);
    const float fy = std::cos(yaw);
    expect(std::fabs(fx - std::cos(1.0f)) < 1e-5f, "creature model faces its bearing, x");
    expect(std::fabs(fy - std::sin(1.0f)) < 1e-5f, "creature model faces its bearing, y");
    ke::kotor::Entity door;
    door.kind = ke::kotor::EntityKind::Door;
    door.bearing = 1.0f;
    expect(door.drawBearing() == 1.0f, "door turns by its bearing");
}

void testTagLookupIgnoresCase()
{
    ke::script::World world;
    world.tags["droid1"].push_back(77);
    expect(world.byTag("Droid1", 0) == 77, "tag lookup ignores case");
    expect(world.byTag("droid1", 0) == 77, "tag lookup exact");
    expect(world.byTag("Droid1", 1) == ke::script::kObjectInvalid, "tag lookup nth past the end");
}

void testSha()
{
    const char* abc = "abc";
    expect(ke::kotor::sha256Bytes(reinterpret_cast<const std::uint8_t*>(abc), 3)
               == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
           "sha256 abc");
}

void testResref()
{
    expect(ke::kotor::normalizeResref("End_Door05") == "end_door05", "resref lowercases");
    expect(ke::kotor::normalizeResref(std::string("ABC\0tail", 8)) == "abc", "resref stops at NUL");
}

void testLyt()
{
    const std::string text =
        "#MAXLAYOUT\nbeginlayout\nroomcount 1\nm01aa_01a 1.0 2.0 3.0 0.0 0.0 0.0\n"
        "doorhookcount 1\nm01aa_01a door 0 4.0 5.0 6.0 1.0 0.0 0.0 0.0\n";
    const std::vector<std::uint8_t> bytes(text.begin(), text.end());
    const ke::kotor::Lyt lyt = ke::kotor::parseLyt(bytes, "test.lyt");
    expect(lyt.rooms.size() == 1, "LYT room count");
    expect(lyt.rooms[0].room == "m01aa_01a", "LYT room name");
    expect(lyt.rooms[0].origin.x == 1.0f && lyt.rooms[0].origin.z == 3.0f, "LYT room origin");
    expect(lyt.hooks.size() == 1 && lyt.hooks[0].node == "door", "LYT door hook");
}

void put32(std::vector<std::uint8_t>& bytes, std::size_t offset, std::uint32_t value)
{
    bytes[offset] = static_cast<std::uint8_t>(value & 0xFFu);
    bytes[offset + 1] = static_cast<std::uint8_t>((value >> 8) & 0xFFu);
    bytes[offset + 2] = static_cast<std::uint8_t>((value >> 16) & 0xFFu);
    bytes[offset + 3] = static_cast<std::uint8_t>((value >> 24) & 0xFFu);
}

void putF32(std::vector<std::uint8_t>& bytes, std::size_t offset, float value)
{
    std::uint32_t bits = 0;
    std::memcpy(&bits, &value, sizeof(bits));
    put32(bytes, offset, bits);
}

void testWok()
{
    // The BWM count table ends at 0x60 (96). Keep the vertex/face/surface data
    // after it; overlapping the table makes the parser read zero counts.
    const std::size_t header = 96;
    const std::size_t vertices = 3 * 12;
    const std::size_t faces = 12;
    const std::size_t surface = 4;
    std::vector<std::uint8_t> bytes(header + vertices + faces + surface, 0);
    std::memcpy(bytes.data(), "BWM V1.0", 8);
    put32(bytes, 8, 0); // no per-face normals: derive from winding
    put32(bytes, 72, 3); put32(bytes, 76, static_cast<std::uint32_t>(header));
    put32(bytes, 80, 1); put32(bytes, 84, static_cast<std::uint32_t>(header + vertices));
    put32(bytes, 88, static_cast<std::uint32_t>(header + vertices + faces));
    put32(bytes, 92, 0);
    const float xyz[3][3] = {{0.0f, 0.0f, 0.0f}, {1.0f, 0.0f, 0.0f}, {0.0f, 1.0f, 0.0f}};
    for (int i = 0; i < 3; ++i) {
        for (int j = 0; j < 3; ++j) {
            putF32(bytes, header + static_cast<std::size_t>(i) * 12 + static_cast<std::size_t>(j) * 4, xyz[i][j]);
        }
    }
    const std::size_t face = header + vertices;
    // Faces are three u32 vertex indices. Reading them as u16 was the cause of walks
    // being blocked on shipped walkmeshes, so index 1 and 2 are checked explicitly.
    put32(bytes, face + 0, 0);
    put32(bytes, face + 4, 1);
    put32(bytes, face + 8, 2);
    put32(bytes, header + vertices + faces, 7);
    putF32(bytes, 0x0C, 0.25f); putF32(bytes, 0x10, 0.5f); putF32(bytes, 0x14, 0.0f);   // relative use point 1
    putF32(bytes, 0x18, -0.25f); putF32(bytes, 0x1C, -0.5f); putF32(bytes, 0x20, 0.0f); // relative use point 2
    const ke::kotor::Wok wok = ke::kotor::parseWok(bytes, "test.wok");
    expect(wok.use[0].x == 0.25f && wok.use[0].y == 0.5f && wok.use[1].x == -0.25f && wok.use[1].y == -0.5f,
           "WOK/PWK use points at 0x0C and 0x18 (retail 00584c20 picks the nearer as the use goal)");
    expect(wok.vertices.size() == 3, "WOK vertices");
    expect(wok.faces.size() == 1 && wok.faces[0].floor, "WOK upward face is floor");
    expect(wok.faces[0].a == 0 && wok.faces[0].b == 1 && wok.faces[0].c == 2, "WOK face indices are u32");
    expect(wok.faces[0].surface == 7, "WOK surface id");
}

void testTwoDa()
{
    std::vector<std::uint8_t> bytes;
    const auto append = [&](const char* text, std::size_t size) {
        bytes.insert(bytes.end(), text, text + size);
    };
    const auto appendU16 = [&](std::uint16_t value) {
        bytes.push_back(static_cast<std::uint8_t>(value & 0xFFu));
        bytes.push_back(static_cast<std::uint8_t>((value >> 8) & 0xFFu));
    };
    const auto appendU32 = [&](std::uint32_t value) {
        const std::size_t offset = bytes.size();
        bytes.resize(offset + 4);
        put32(bytes, offset, value);
    };
    append("2DA V2.b\n", 9);
    append("label\tvalue\t", 12);
    bytes.push_back(0);
    appendU32(1);          // row count
    append("0\t", 2);      // row label
    appendU16(0);          // cell 0 -> "foo"
    appendU16(4);          // cell 1 -> "bar"
    appendU16(8);          // string table size
    append("foo\0bar\0", 8); // NOLINT(bugprone-string-literal-with-embedded-nul): a 2DA string table
    const ke::kotor::TwoDa table = ke::kotor::TwoDa::parse(std::move(bytes), "test.2da");
    expect(table.rowCount() == 1 && table.columnCount() == 2, "2DA counts");
    expect(table.cell("0", "label") == "foo" && table.cell("0", "value") == "bar", "2DA cells");
    expect(table.columnIndex("LABEL") == 0, "2DA column lookup is case-insensitive");
}

void testTlk()
{
    std::vector<std::uint8_t> bytes(20 + 40 + 5, 0);
    std::memcpy(bytes.data(), "TLK V3.0", 8);
    put32(bytes, 8, 0);   // language
    put32(bytes, 12, 1);  // entry count
    put32(bytes, 16, 60); // text table offset
    put32(bytes, 48, 0);  // first string offset
    put32(bytes, 52, 5);  // first string length
    std::memcpy(bytes.data() + 60, "Hello", 5);
    const ke::kotor::Tlk tlk = ke::kotor::Tlk::parse(std::move(bytes), "test.tlk");
    expect(tlk.size() == 1, "TLK entries");
    expect(tlk.text(0) == "Hello", "TLK text");
    expect(tlk.text(1).empty(), "TLK missing strref is empty");
}

void putBE32(std::vector<std::uint8_t>& bytes, std::uint32_t value)
{
    bytes.push_back(static_cast<std::uint8_t>((value >> 24) & 0xFFu));
    bytes.push_back(static_cast<std::uint8_t>((value >> 16) & 0xFFu));
    bytes.push_back(static_cast<std::uint8_t>((value >> 8) & 0xFFu));
    bytes.push_back(static_cast<std::uint8_t>(value & 0xFFu));
}

void testActionTable()
{
    expect(ke::script::actionTable().size() == 772, "action table has 772 rows");
    expect(std::string(ke::script::actionSpec(0).name) == "Random", "action 0 is Random");
    expect(std::string(ke::script::actionSpec(771).name) == "YavinHackCloseDoor",
           "action 771 is YavinHackCloseDoor");
    bool complete = true;
    for (std::size_t i = 0; i < ke::script::actionTable().size(); ++i) {
        if (ke::script::actionTable()[i].id != i
            || std::string(ke::script::actionTable()[i].name).empty()) {
            complete = false;
        }
    }
    expect(complete, "action table ids and names are complete");
}

void testNcsVm()
{
    // CONST 1; CONST 2; ADD int; RETN
    std::vector<std::uint8_t> bytes;
    const char magic[8] = {'N', 'C', 'S', ' ', 'V', '1', '.', '0'};
    bytes.insert(bytes.end(), magic, magic + 8);
    bytes.push_back(0x42);
    putBE32(bytes, 29);
    bytes.push_back(0x04); bytes.push_back(0x03); putBE32(bytes, 1);
    bytes.push_back(0x04); bytes.push_back(0x03); putBE32(bytes, 2);
    bytes.push_back(0x14); bytes.push_back(0x20);
    bytes.push_back(0x20); bytes.push_back(0x00);

    const std::vector<ke::script::Instruction> instructions = ke::script::decodeNcs(bytes);
    expect(instructions.size() == 4, "NCS instruction count");
    expect(ke::script::validateControlFlow(instructions).empty(), "NCS control flow");
    ke::script::Vm vm(instructions);
    const ke::script::VmResult result = vm.run();
    expect(result.status == ke::script::VmStatus::Returned, "NCS VM returned");
    expect(result.steps == 4, "NCS VM steps");
    expect(result.top.has_value() && result.top->type == ke::script::ValueType::Int
               && result.top->integer == 3,
           "NCS VM add result");
}

void testPythonRandom()
{
    ke::script::PythonRandom rng(0x4B4F544F52ULL);
    const std::uint32_t expected[5] = {21, 97, 17, 49, 86};
    for (std::uint32_t value : expected) {
        expect(rng.randrange(100) == value, "Python MT19937 randrange parity");
    }
    ke::script::PythonRandom dice(0x4B4F544F52ULL);
    const std::int32_t expectedDice[5] = {3, 3, 7, 7, 4};
    for (std::int32_t value : expectedDice) {
        expect(dice.randint(1, 8) == value, "Python MT19937 randint parity");
    }
}

} // namespace

void testFramePacing()
{
    using ke::nextFrameDeadline;
    using ke::pacedFps;
    // Interactive: the default cap, whatever vsync does, and the background rate when not in front.
    expect(pacedFps(-1, 15, false, false) == ke::kDefaultMaxFps, "frame pacing");
    expect(pacedFps(-1, 15, false, true) == 15.0, "frame pacing");
    expect(pacedFps(120, 15, false, false) == 120.0, "frame pacing");
    expect(pacedFps(0, 15, false, false) == 0.0, "frame pacing");
    expect(pacedFps(0, 15, false, true) == 15.0, "frame pacing");
    expect(pacedFps(-1, 0, false, true) == ke::kDefaultMaxFps, "frame pacing");
    expect(pacedFps(10, 15, false, true) == 10.0, "frame pacing");
    // A run with its own budget stays as fast as it was unless a cap was asked for.
    expect(pacedFps(-1, 15, true, false) == 0.0, "frame pacing");
    expect(pacedFps(-1, 15, true, true) == 0.0, "frame pacing");
    expect(pacedFps(30, 15, true, false) == 30.0, "frame pacing");
    // Deadlines advance by whole periods; a long stall restarts instead of rushing.
    expect(nextFrameDeadline(0, 1000, 100) == 1100, "frame pacing");
    expect(nextFrameDeadline(1100, 1090, 100) == 1200, "frame pacing");
    expect(nextFrameDeadline(1100, 1150, 100) == 1200, "frame pacing");
    expect(nextFrameDeadline(1100, 1500, 100) == 1600, "frame pacing");
}

namespace {

// A 32-bit uncompressed TGA, top-left origin when `topDown`, of a w x h image whose texel (x, y) of
// the picture is colour(x, y).
void writeTga(const std::filesystem::path& file, int w, int h, bool topDown, bool alpha,
              std::uint8_t (*colour)(int, int, int))
{
    std::vector<std::uint8_t> bytes(18, 0u);
    bytes[2] = 2;
    bytes[12] = static_cast<std::uint8_t>(w & 0xff);
    bytes[13] = static_cast<std::uint8_t>(w >> 8);
    bytes[14] = static_cast<std::uint8_t>(h & 0xff);
    bytes[15] = static_cast<std::uint8_t>(h >> 8);
    bytes[16] = 32;
    bytes[17] = static_cast<std::uint8_t>(8u | (topDown ? 0x20u : 0u));
    for (int row = 0; row < h; ++row) {
        const int y = topDown ? row : h - 1 - row;
        for (int x = 0; x < w; ++x) {
            bytes.push_back(colour(x, y, 2));
            bytes.push_back(colour(x, y, 1));
            bytes.push_back(colour(x, y, 0));
            bytes.push_back(alpha ? colour(x, y, 3) : 255u);
        }
    }
    std::ofstream(file, std::ios::binary).write(reinterpret_cast<const char*>(bytes.data()),
                                                static_cast<std::streamsize>(bytes.size()));
}

std::uint8_t gradient(int x, int y, int channel)
{
    return channel == 3 ? static_cast<std::uint8_t>(x < 4 ? 0 : 255)
                        : static_cast<std::uint8_t>(channel == 0 ? x * 30 : channel == 1 ? y * 30 : 77);
}

// The texture the loader makes from a shipped w x h picture of `gradient` (picture rows top first).
ke::kotor::Texture shippedTexture(const char* name, int w, int h, bool alpha)
{
    ke::kotor::Texture texture;
    texture.name = name;
    texture.image.width = w;
    texture.image.height = h;
    for (int y = 0; y < h; ++y) {
        for (int x = 0; x < w; ++x) {
            const int px = x * 8 / w;
            const int py = y * 8 / h;
            for (int c = 0; c < 4; ++c) {
                texture.image.rgba.push_back(c == 3 && !alpha ? 255u : gradient(px, py, c));
            }
        }
    }
    texture.hasAlpha = alpha;
    return texture;
}

// AMD's FSR mip bias (FidelityFX SDK 2.4.0 super-resolution-upscaler.md "Mipmap biasing"): the doc's table
// for the presets, 0 at native and for an empty size.
void testRemasterMipLodBias()
{
    const auto approx = [](float a, float b) { return std::fabs(a - b) < 0.01f; };
    expect(approx(ke::remasterMipLodBias(1280, 1920), -1.58f), "FSR Quality (1.5x) bias -1.58");
    expect(approx(ke::remasterMipLodBias(1129, 1920), -1.77f), "FSR Balanced (1.7x) bias -1.76");
    expect(approx(ke::remasterMipLodBias(960, 1920), -2.0f), "FSR Performance (2x) bias -2.0");
    expect(approx(ke::remasterMipLodBias(640, 1920), -2.58f), "FSR Ultra Performance (3x) bias -2.58");
    expect(ke::remasterMipLodBias(1920, 1920) == 0.0f && ke::remasterMipLodBias(2560, 1920) == 0.0f,
           "native keeps bias 0");
    expect(ke::remasterMipLodBias(0, 1920) == 0.0f && ke::remasterMipLodBias(1280, 0) == 0.0f, "empty size: 0");
}

// Remaster alpha: the one alpha test rays, shadow maps, the haze depth and the G-buffer share (kotor::matterAlphaRef).
void testMatterAlphaRef()
{
    ke::kotor::TextureBatch opaque;
    expect(ke::kotor::matterAlphaRef(opaque) < 0.0f, "opaque: no test");
    ke::kotor::TextureBatch cutout;
    cutout.alphaRef = 0.6f;
    expect(ke::kotor::matterAlphaRef(cutout) == 0.6f, "punch-through keeps its reference");
    ke::kotor::TextureBatch leaf;
    leaf.blend = ke::kotor::BlendMode::Alpha;
    leaf.alphaRef = 0.0f; // retail's default blend state: every texel above 0 is drawn
    expect(ke::kotor::matterAlphaRef(leaf) == 0.5f, "blended leaf card or pane: matter from half alpha up");
    leaf.alphaRef = 0.7f;
    expect(ke::kotor::matterAlphaRef(leaf) == 0.7f, "blended with a higher reference keeps it");
    ke::kotor::TextureBatch envMasked;
    envMasked.blend = ke::kotor::BlendMode::Alpha;
    envMasked.envMask = true;
    envMasked.alphaRef = 0.0f;
    expect(ke::kotor::matterAlphaRef(envMasked) == 0.0f, "environment-masked: alpha selects the map, not cover");
    envMasked.alphaRef = -1.0f;
    expect(ke::kotor::matterAlphaRef(envMasked) == 0.5f, "environment-masked blended without a reference: one half");
    envMasked.lightmap = 3u; // danm14aa's Enclave paths (lda_flr01/02 under cm_dantne): a lightmapped floor
    expect(ke::kotor::matterAlphaRef(envMasked) < 0.0f, "environment-masked, lightmapped, blended, no reference: solid");
}

// rm-post settings: settings.ini keys and --remaster-* options land in RemasterSettings; defaults are off.
void testRemasterPostSettings()
{
    ke::RemasterSettings defaults;
    expect(!defaults.postAny() && !defaults.ao && !defaults.bloom && !defaults.tonemap && defaults.msaa == 1
               && defaults.anisotropy == 0 && defaults.anisotropyLevel() == 1 && defaults.hiresTextures.empty(),
           "rm-post settings default to off");
    {
        // Anisotropy not set: 16x with the remaster frame on, off in Classic; an explicit 1 stays off.
        ke::RemasterSettings on;
        on.enabled = true;
        expect(on.anisotropyLevel() == 16, "remaster defaults to 16x anisotropy");
        expect(ke::applyRemasterArg("--remaster-anisotropy", "1", on) && on.anisotropyLevel() == 1,
               "--remaster-anisotropy 1 turns it off with the remaster on");
        expect(ke::applyRemasterArg("--remaster-anisotropy", "4", on) && on.anisotropyLevel() == 4,
               "--remaster-anisotropy 4");
    }
    namespace fs = std::filesystem;
    const fs::path file = fs::temp_directory_path() / "kotor_remaster_post_settings.ini";
    {
        std::ofstream out(file, std::ios::binary);
        out << "music=1\r\nremaster.msaa=4\r\nremaster.anisotropy=16\r\nremaster.ao=1\r\nremaster.bloom=1\r\n"
               "remaster.bloom_intensity=6\r\nremaster.tonemap=1\r\nremaster.hires_textures=D:/packs/hd \r\n";
    }
    ke::RemasterSettings read;
    expect(ke::readRemasterSettings(file, read), "remaster.* keys are read");
    expect(read.msaa == 4 && read.anisotropy == 16 && read.ao && read.bloom && read.tonemap, "rm-post switches read");
    expect(std::fabs(read.bloomIntensity - 0.06f) < 1e-6f, "bloom_intensity in percent");
    expect(read.hiresTextures == fs::path("D:/packs/hd"), "hires_textures path, trailing space and CR trimmed");
    expect(!read.enabled, "rm-post keys do not turn the remaster frame on");
    std::error_code ec;
    fs::remove(file, ec);
    ke::RemasterSettings args;
    expect(ke::applyRemasterArg("--remaster-msaa", "8", args) && args.msaa == 8, "--remaster-msaa");
    expect(!ke::applyRemasterArg("--remaster-msaa", "0", args) && !ke::applyRemasterArg("--remaster-msaa", "x", args),
           "--remaster-msaa rejects 0 and text");
    expect(ke::applyRemasterArg("--remaster-ao-radius", "2.5", args) && args.aoRadius == 2.5f, "--remaster-ao-radius");
    expect(ke::applyRemasterArg("--remaster-bloom-knee", "0.5", args) && args.bloomKnee == 0.5f, "--remaster-bloom-knee");
    expect(ke::applyRemasterArg("--remaster-post-fallback", "msaa,bloom", args) && args.postFalls("msaa")
               && args.postFalls("bloom") && !args.postFalls("ao") && !args.postFalls("bloo"),
           "--remaster-post-fallback list");
    expect(!ke::applyRemasterArg("--remaster-hires-textures", "", args), "--remaster-hires-textures needs a folder");
}

// Lane relight: the solar model, the time of day, the file's relight keys (kotor/Relight.h).
void testRelight()
{
    using ke::kotor::Vec3;
    float elevation = 0.0f;
    // Equator at the equinox (day 80): the sun rises in the east at six, stands overhead at noon, sets at six.
    const Vec3 noon = ke::kotor::solarDirection(12.0f, 0.0f, 0.0f, 80.0f, &elevation);
    expect(elevation > 88.0f && noon.z > 0.999f, "relight: equinox noon on the equator is overhead");
    const Vec3 morning = ke::kotor::solarDirection(6.0f, 0.0f, 0.0f, 80.0f, &elevation);
    expect(std::fabs(elevation) < 1.5f && morning.x > 0.99f, "relight: six in the morning, on the horizon in the east (+X)");
    const Vec3 evening = ke::kotor::solarDirection(18.0f, 0.0f, 0.0f, 80.0f, &elevation);
    expect(std::fabs(elevation) < 1.5f && evening.x < -0.99f, "relight: six in the evening, on the horizon in the west");
    // Northern latitude at the June solstice: noon sun due south at 90 - 35 + 23.44 degrees.
    const Vec3 south = ke::kotor::solarDirection(12.0f, 35.0f, 0.0f, 172.0f, &elevation);
    expect(std::fabs(elevation - 78.44f) < 0.5f && south.y < 0.0f && std::fabs(south.x) < 1e-3f,
           "relight: solstice noon at 35N is due south at 78.4 degrees");
    // North on the area's compass at 90 (+X): the noon sun moves from -Y to -X.
    const Vec3 turned = ke::kotor::solarDirection(12.0f, 35.0f, 90.0f, 172.0f);
    expect(turned.x < -0.15f && std::fabs(turned.y) < 1e-3f, "relight: north_azimuth turns the compass");
    ke::kotor::solarDirection(0.0f, 35.0f, 0.0f, 172.0f, &elevation);
    expect(elevation < -20.0f, "relight: midnight sun below the horizon");
    float moonElevation = 0.0f;
    ke::kotor::lunarDirection(0.0f, 35.0f, 0.0f, 172.0f, &moonElevation);
    expect(moonElevation > 20.0f, "relight: the moon is up at midnight");
    expect(std::fabs(ke::kotor::wrapHours(25.5f) - 1.5f) < 1e-5f && std::fabs(ke::kotor::wrapHours(-1.0f) - 23.0f) < 1e-5f,
           "relight: hours wrap");

    // The sky: a white sun at noon, gold and dimmer low, none at night (the moon then), lamps on at night.
    ke::kotor::TimeOfDaySettings time;
    const ke::kotor::SkyState day = ke::kotor::skyAt(time, 12.0f);
    const ke::kotor::SkyState low = ke::kotor::skyAt(time, 18.5f);
    const ke::kotor::SkyState night = ke::kotor::skyAt(time, 23.0f);
    expect(!day.keyIsMoon && day.night < 0.01f && day.sunRadiance.z > 0.8f * day.sunRadiance.x,
           "relight: noon sun near white, day");
    expect(low.sunElevation > 0.0f && low.sunElevation < 15.0f && low.sunRadiance.x > 1.8f * low.sunRadiance.z
               && low.sunRadiance.x < day.sunRadiance.x,
           "relight: low sun warm and dimmer");
    expect(night.keyIsMoon && night.sunRadiance.x == 0.0f && night.moonRadiance.z > night.moonRadiance.x
               && night.night > 0.99f && night.skyRadiance.x < day.skyRadiance.x * 0.2f,
           "relight: night lit by a cool moon, lamps on");

    // The file: relight and time of day keys, lamps, the shared sun.
    ke::kotor::SceneLight file;
    std::string error;
    const char* json = R"({
        "relight": {"lightmap_ao": 0.4, "roughness": 0.6, "retail_lights": 0.5},
        "time_of_day": {"hours": 7, "latitude": 30, "north_azimuth": 0},
        "lights": [{"position": [1, 2, 3], "colour": [1, 0.8, 0.5], "intensity": 2, "on_at_night": true}]
    })";
    expect(ke::kotor::parseSceneLight(json, file, error), "relight: a file with relight and time_of_day parses");
    expect(file.relight && std::fabs(file.relight->lightmapAo - 0.4f) < 1e-6f && file.timeOfDay
               && file.timeOfDay->hours == 7.0f && file.lights.size() == 1 && file.lights[0].onAtNight,
           "relight: keys read");
    ke::kotor::SceneLight refusedFile;
    expect(!ke::kotor::parseSceneLight(R"({"time_of_day": {"hours": 7}, "sun": {"azimuth": 1, "elevation": 2}})",
                                       refusedFile, error),
           "relight: a sun direction with time_of_day refused");
    expect(!ke::kotor::parseSceneLight(R"({"relight": {"lightmap_ao": 2}})", refusedFile, error),
           "relight: lightmap_ao out of range refused");

    // Lane worlds: the night look and the moon key from the sky's moon discs.
    {
        ke::kotor::SceneLight nightFile;
        expect(ke::kotor::parseSceneLight(R"({
            "time_of_day": {"hours": 22.5, "moon_key": "sky",
                            "night": {"exposure": -0.5, "saturation": 0.6, "temperature": -0.3, "fill": 0.5, "sky_gain": 1.2}},
            "sky": {"moons": [{"azimuth": -59, "elevation": 16, "night": 1.0}, {"azimuth": -41, "elevation": 13, "night": 0.9}]}
        })", nightFile, error) && nightFile.timeOfDay && nightFile.timeOfDay->moonKeyFromSky && nightFile.timeOfDay->night
                   && nightFile.timeOfDay->night->fill == 0.5f && nightFile.timeOfDay->night->skyGain == 1.2f,
               "relight: time_of_day night look and moon_key read");
        expect(nightFile.timeOfDay->night->objects && nightFile.timeOfDay->night->objectFloor == 0.0f,
               "relight: the night relights Classic-lit objects with no Classic floor by default");
        ke::kotor::SceneLight objectsFile;
        expect(ke::kotor::parseSceneLight(R"({"time_of_day": {"night": {"objects": false, "object_floor": 0.25}}})", objectsFile, error)
                   && objectsFile.timeOfDay && !objectsFile.timeOfDay->night->objects
                   && objectsFile.timeOfDay->night->objectFloor == 0.25f
                   && !ke::kotor::parseSceneLight(R"({"time_of_day": {"night": {"object_floor": 2}}})", refusedFile, error),
               "relight: night objects and object_floor read, out of range refused");
        expect(!ke::kotor::parseSceneLight(R"({"time_of_day": {"moon_key": "both"}})", refusedFile, error),
               "relight: an unknown moon_key refused");
        ke::kotor::SceneLight dayFace;
        expect(ke::kotor::parseSceneLight(R"({"sky": {"moon_day_face": 0.8}})", dayFace, error)
                   && dayFace.sky.moonDayFace == 0.8f && nightFile.sky.moonDayFace == 0.0f
                   && !ke::kotor::parseSceneLight(R"({"sky": {"moon_day_face": 2}})", refusedFile, error),
               "sky: moon_day_face read (0 by default), out of range refused");
        ke::kotor::TimeOfDaySettings fromSky;
        ke::kotor::MoonDisc keyDisc;
        keyDisc.azimuth = -59.0f;
        keyDisc.elevation = 16.0f;
        fromSky.moonKeyDisc = keyDisc;
        const ke::kotor::SkyState atRef = ke::kotor::skyAt(fromSky, 22.5f);
        expect(atRef.keyIsMoon && std::fabs(atRef.moonElevation - 16.0f) < 0.01f && atRef.keyDirection.x < -0.8f,
               "relight: the moon key stands on the sky's moon disc at its own time");
        const ke::kotor::SkyState keyed = ke::kotor::skyAt(fromSky, 23.0f);
        expect(keyed.keyIsMoon && keyed.keyDirection.x < -0.7f && keyed.moonElevation > 10.0f && keyed.moonElevation < 20.0f,
               "relight: the moon key follows the sky's moon disc");
    }

    // Lane worlds: a moon disc turns with the sun (moonDirectionAt). It stands at its azimuth and elevation at atHours,
    // rises in the east and sets in the west, keeps pace with the sun unless its orbit drifts, and its crescent faces the sun.
    {
        constexpr float kPiT = 3.14159265f;
        ke::kotor::TimeOfDaySettings equator; // on the equator at the equinox the moon's arc is the hour circle
        equator.latitude = 0.0f;
        equator.dayOfYear = 80.0f;
        ke::kotor::MoonDisc rising;
        rising.azimuth = 90.0f;
        rising.elevation = 0.0f;
        rising.atHours = 6.0f;
        float moonEl = 0.0f;
        const Vec3 atRise = ke::kotor::moonDirectionAt(rising, 6.0f, equator, &moonEl);
        expect(std::fabs(moonEl) < 0.01f && atRise.x > 0.999f, "moon: at its own time it stands at its azimuth and elevation");
        const Vec3 overhead = ke::kotor::moonDirectionAt(rising, 12.0f, equator, &moonEl);
        expect(moonEl > 89.0f && overhead.z > 0.999f, "moon: six hours on from rising it is overhead");
        const Vec3 atSet = ke::kotor::moonDirectionAt(rising, 18.0f, equator, &moonEl);
        expect(std::fabs(moonEl) < 0.01f && atSet.x < -0.999f, "moon: it sets in the west twelve hours after it rises");
        // No drift: the moon keeps pace with the sun, so a day on it is back where it was.
        const Vec3 nextDay = ke::kotor::moonDirectionAt(rising, 30.0f, equator, nullptr);
        expect(ke::kotor::length(nextDay - atRise) < 1e-3f, "moon: with no drift it is back in the same place a day on");
        // Earth-like drift (27.3 days on a 24-hour day): 15 x 24 / (24 x 27.3) = 0.549 degrees an hour. At night (18:00 to
        // 06:00) the moon turns 15 - 0.549 = 14.451 degrees an hour; the day balances the drift, so it is back a day on.
        ke::kotor::MoonDisc drifting = rising;
        drifting.periodDays = 27.3f;
        const auto angleBetween = [kPiT](const Vec3& a, const Vec3& b) {
            return std::acos(std::clamp(ke::kotor::dot(a, b), -1.0f, 1.0f)) * 180.0f / kPiT;
        };
        const float nightTurn = angleBetween(ke::kotor::moonDirectionAt(drifting, 20.0f, equator, nullptr),
                                             ke::kotor::moonDirectionAt(drifting, 22.0f, equator, nullptr));
        expect(std::fabs(nightTurn - 2.0f * 14.451f) < 0.05f, "moon: at night the orbit turns it 14.45 degrees an hour");
        const Vec3 driftRise = ke::kotor::moonDirectionAt(drifting, 6.0f, equator, nullptr);
        const Vec3 driftNext = ke::kotor::moonDirectionAt(drifting, 30.0f, equator, nullptr);
        expect(angleBetween(driftRise, driftNext) < 0.01f,
               "moon: the day balances the drift, so the moon is in the same place a day on");
        const Vec3 beforeMidnight = ke::kotor::moonDirectionAt(drifting, 23.999f, equator, nullptr);
        const Vec3 atMidnight = ke::kotor::moonDirectionAt(drifting, 0.0f, equator, nullptr);
        expect(angleBetween(beforeMidnight, atMidnight) < 0.05f,
               "moon: no step at midnight (the game clock wraps with no day count)");

        // The crescent: the disc's lit part is the part whose surface faces the sun (worldsMoons' rule), sampled over the
        // face. Its share is (1 - cos elongation) / 2, and its bright side faces the sun.
        ke::kotor::TimeOfDaySettings danm; // danm14aa's time of day: latitude 35, north 0, day 200
        danm.dayOfYear = 200.0f;
        ke::kotor::MoonDisc moonA;
        moonA.azimuth = -59.0f;
        moonA.elevation = 16.0f;
        const auto litShare = [&](const ke::kotor::MoonDisc& moon, float hours, float& alignment) {
            const Vec3 centre = ke::kotor::moonDirectionAt(moon, hours, danm);
            const Vec3 sun = ke::kotor::solarDirection(hours, danm.latitude, danm.northAzimuth, danm.dayOfYear);
            const Vec3 e1 = ke::kotor::normalize(sun - centre * ke::kotor::dot(sun, centre)); // the sun's side of the disc
            const Vec3 e2 = ke::kotor::cross(centre, e1);
            constexpr int kRings = 400;
            constexpr int kSpokes = 720;
            float lit = 0.0f;
            float area = 0.0f;
            Vec3 litSum{};
            for (int r = 0; r < kRings; ++r) {
                const float x = (static_cast<float>(r) + 0.5f) / kRings; // angle / radius across the disc
                for (int s = 0; s < kSpokes; ++s) {
                    const float phi = (static_cast<float>(s) + 0.5f) * 2.0f * kPiT / kSpokes;
                    const Vec3 across = e1 * std::cos(phi) + e2 * std::sin(phi);
                    const Vec3 normal = across * x - centre * std::sqrt(1.0f - x * x);
                    area += x;
                    if (ke::kotor::dot(normal, sun) > 0.0f) {
                        lit += x;
                        litSum = litSum + across * x;
                    }
                }
            }
            alignment = ke::kotor::length(litSum) > 0.0f ? ke::kotor::dot(ke::kotor::normalize(litSum), e1) : 0.0f;
            return lit / area;
        };
        float brightLimb = 0.0f;
        const float share22 = litShare(moonA, 22.5f, brightLimb);
        const float expected22 = (1.0f - ke::kotor::dot(ke::kotor::moonDirectionAt(moonA, 22.5f, danm),
                                                        ke::kotor::solarDirection(22.5f, 35.0f, 0.0f, 200.0f))) * 0.5f;
        expect(std::fabs(share22 - expected22) < 0.01f && brightLimb > 0.99f,
               "moon: a crescent is lit on the sun's side (its share is (1 - cos elongation) / 2)");
        float unused = 0.0f;
        const float share20 = litShare(moonA, 20.0f, unused);
        expect(std::fabs(share20 - share22) < 0.01f,
               "moon: the crescent holds its phase through the evening, the moon turning with the sun");
        ke::kotor::MoonDisc moonADrift = moonA;
        moonADrift.periodDays = 27.3f;
        const float driftShare20 = litShare(moonADrift, 20.0f, unused);
        const float driftShare22 = litShare(moonADrift, 22.5f, unused);
        expect(std::fabs(driftShare20 - driftShare22) < 0.02f,
               "moon: with its orbital drift the phase still barely changes over the evening");
    }

    // Lane nature: the "nature" block, the wind fallback, the dense grass built from retail's blades.
    {
        ke::kotor::SceneLight natureFile;
        expect(ke::kotor::parseSceneLight(R"({"nature": {"wind": {"azimuth": 90, "gustiness": 0.5},
            "grass": {"density": 2, "distance": 40, "flowers": 0.05, "cover": 2}, "textures": {"LKA_Vine01": {"sway": "hanging", "flex": 2}}}})",
                                          natureFile, error),
               "nature: the block parses");
        expect(natureFile.nature && natureFile.nature->grassDensity == 2.0f && !natureFile.nature->windStrength
                   && natureFile.nature->grassFlowers == 0.05f && natureFile.nature->grassCover == 2.0f && natureFile.nature->grassFlowerHue == 270.0f
                   && natureFile.nature->textures.count("lka_vine01") == 1
                   && natureFile.nature->textures.at("lka_vine01").sway == ke::kotor::NatureSway::Hanging,
               "nature: keys read, texture names lower case");
        expect(!ke::kotor::parseSceneLight(R"({"nature": {"textures": {"a": {"sway": "sideways"}}}})", refusedFile, error),
               "nature: an unknown sway refused");
        ke::kotor::Scene grassScene;
        grassScene.grassField.wind = {0.7f, 0.7f, 0.0f};
        const ke::kotor::NatureWind wind = ke::kotor::natureWind(*natureFile.nature, grassScene);
        expect(std::fabs(wind.direction.x - 1.0f) < 1e-5f && std::fabs(wind.direction.y) < 1e-5f && wind.strength > 0.6f,
               "nature: azimuth 90 blows along +x, the strength from WindPower");
        // One retail blade (BL, BR, TR, TL) in one grass batch: it stays and gains a neighbour.
        for (const Vec3 p : {Vec3{0.0f, 0.0f, 0.0f}, Vec3{1.0f, 0.0f, 0.0f}, Vec3{1.0f, 0.0f, 1.0f}, Vec3{0.0f, 0.0f, 1.0f}}) {
            ke::kotor::SceneVertex v;
            v.position = p;
            v.normal = {0.0f, 0.0f, 1.0f};
            grassScene.vertices.push_back(v);
        }
        grassScene.indices = {0, 1, 2, 0, 2, 3};
        ke::kotor::TextureBatch grassBatch;
        grassBatch.indexCount = 6;
        grassBatch.maxDistance = 30.0f;
        grassBatch.blend = ke::kotor::BlendMode::Alpha;
        grassScene.batches.push_back(grassBatch);
        grassScene.grassField.bins.push_back({});
        ke::kotor::NatureSettings noCover = *natureFile.nature;
        noCover.grassCover = 0.0f;
        const std::size_t blades = ke::kotor::buildNatureGrass(grassScene, noCover);
        expect(blades == 2 && grassScene.batches.size() == 2 && grassScene.batches[0].indexCount == 0
                   && grassScene.batches[1].natureGrass && grassScene.batches[1].indexCount == 24
                   && !grassScene.batches[1].twoSided
                   && grassScene.batches[1].blend == ke::kotor::BlendMode::Opaque && grassScene.grassField.bins.empty(),
               "nature: the retail blade gives way to two dense blades (each drawn both ways round), solid, and the CPU "
               "sway stops");
        const std::uint32_t firstBlade = grassScene.batches[1].firstIndex;
        const ke::kotor::SceneVertex& tip = grassScene.vertices[grassScene.indices[firstBlade + 2]];
        const ke::kotor::SceneVertex& root = grassScene.vertices[grassScene.indices[firstBlade]];
        const ke::kotor::SceneVertex& second = grassScene.vertices[grassScene.indices[firstBlade + 12]];
        expect(tip.selfIllum.x == 1.0f && tip.selfIllum.z > 0.5f && grassScene.vertices.size() % 4u == 0u
                   && std::fabs(root.normal.z + 0.5f) < 1e-5f && root.normal.x == 0.0f && root.normal.y == 0.0f
                   && root.selfIllum.y <= second.selfIllum.y,
               "nature: a blade carries its height fraction, height, the ground normal and its half width, sorted by "
               "its random");
        {
            ke::kotor::Scene coverScene;
            coverScene.vertices.assign(grassScene.vertices.begin(), grassScene.vertices.begin() + 4);
            coverScene.indices = {0, 1, 2, 0, 2, 3};
            coverScene.batches.push_back(grassBatch);
            coverScene.grassField.bins.push_back({});
            float tallest = 0.0f;
            float lowest = 10.0f;
            const std::size_t withCover = ke::kotor::buildNatureGrass(coverScene, *natureFile.nature);
            for (const ke::kotor::SceneVertex& v : coverScene.vertices) {
                if (v.selfIllum.x == 1.0f) {
                    tallest = std::max(tallest, v.selfIllum.z);
                    lowest = std::min(lowest, v.selfIllum.z);
                }
            }
            expect(withCover == 4 && lowest < 0.5f * tallest,
                   "nature: the ground cover adds short blades under the tall ones");
        }
        expect(ke::kotor::natureGrassShare(10.0f, 25.0f) == 1.0f && ke::kotor::natureGrassShare(100.0f, 25.0f) == 0.25f,
               "nature: the grass LOD keeps every blade near and near / d of them past it");
    }
    ke::kotor::Scene scene;
    ke::kotor::applySceneLight(std::make_shared<ke::kotor::SceneLight>(file), scene);
    expect(scene.relight != nullptr && scene.relight->relight && scene.relight->fileLightCount == 1,
           "relight: state on the scene");
    const Vec3 shared = ke::kotor::sunDirection(scene);
    const Vec3 expected = ke::kotor::solarDirection(7.0f, 30.0f, 0.0f, time.dayOfYear);
    expect(ke::kotor::dot(shared, expected) > 0.9999f
               && ke::kotor::dot(ke::kotor::normalize(scene.sunPosition), expected) > 0.9999f,
           "relight: the shared sun and Scene::sunPosition follow the hours");
    expect(ke::kotor::setTimeOfDay(scene, 23.0f) && scene.relight->sky.keyIsMoon
               && std::fabs(scene.lights.back().colour.x - 2.0f) < 1e-3f,
           "relight: at night the moon is the key light and the lamp is on");
    ke::kotor::setTimeOfDay(scene, 12.0f);
    expect(scene.lights.back().colour.x < 1e-3f, "relight: at noon the lamp is off");
    ke::kotor::Scene plain;
    expect(!ke::kotor::setTimeOfDay(plain, 12.0f), "relight: no time of day without the block");

    // Lamps: on_at with a spread, a warm-up, and the lamp's own geometry glowing with it.
    ke::kotor::SceneLight lampFile;
    expect(ke::kotor::parseSceneLight(
               R"({"lights": [{"position": [0, 0, 3], "on_at": 2, "spread": 1, "warmup": "flicker", "warmup_span": 1,
                               "emissive_textures": ["LDA_Lamp01"]},
                              {"position": [30, 0, 3], "on_at": -1, "intensity": 0, "emissive_textures": ["lda_win02"],
                               "emissive_strength": 3}]})",
               lampFile, error),
           "relight: lamp keys parse");
    const ke::kotor::SceneLight::Light& lamp = lampFile.lights[0];
    ke::kotor::SkyState lampDay;
    lampDay.sunElevation = 20.0f;
    ke::kotor::SkyState lampDark;
    lampDark.sunElevation = -10.0f;
    expect(ke::kotor::lampSwitches(lamp) && ke::kotor::lampLevel(lamp, 0, lampDay) == 0.0f
               && ke::kotor::lampLevel(lamp, 0, lampDark) == 1.0f,
           "relight: a lamp is off by lampDay, on at night");
    bool rises = true;
    float last = 0.0f;
    ke::kotor::SceneLight::Light ramp = lamp;
    ramp.warmup = ke::kotor::SceneLight::Light::Warmup::Ramp;
    for (int step = 0; step <= 100; ++step) {
        ke::kotor::SkyState sky;
        sky.sunElevation = 4.0f - 0.05f * static_cast<float>(step);
        const float level = ke::kotor::lampLevel(ramp, 0, sky);
        rises = rises && level >= last - 1e-6f && level == ke::kotor::lampLevel(ramp, 0, sky);
        last = level;
    }
    expect(rises && last == 1.0f, "relight: a ramp lamp comes on smoothly as the sun sinks, the same every time");
    bool spreadDiffers = false;
    for (std::size_t i = 1; i < 8; ++i) {
        ke::kotor::SkyState dusk;
        dusk.sunElevation = 2.0f;
        spreadDiffers = spreadDiffers || ke::kotor::lampLevel(ramp, i, dusk) != ke::kotor::lampLevel(ramp, 0, dusk);
    }
    expect(spreadDiffers, "relight: the spread staggers lamps by index");
    const std::optional<ke::kotor::LampGlow> bulb = ke::kotor::lampGlowFor(&lampFile, "lda_lamp01", {}, 0.0f, 0.0f, false);
    const std::optional<ke::kotor::LampGlow> window =
        ke::kotor::lampGlowFor(&lampFile, "lda_win02", {30.0f, 0.0f, 3.0f}, 0.0f, 0.0f, false);
    expect(bulb && bulb->lamps.size() == 1u && bulb->strength == 4.0f && window && window->strength == 3.0f
               && ke::kotor::lampGlowStrength(*bulb, &lampFile, lampDay) == 0.0f
               && ke::kotor::lampGlowStrength(*bulb, &lampFile, lampDark) == 4.0f
               && !ke::kotor::lampGlowFor(&lampFile, "lda_wall01", {}, 0.0f, 0.0f, false),
           "relight: a lamp's own geometry glows with it");
    const std::optional<ke::kotor::LampGlow> nearby = ke::kotor::lampGlowFor(nullptr, "lhr_lit01", {}, 6.0f, 0.72f, false);
    expect(nearby && nearby->lamps.empty() && ke::kotor::lampGlowStrength(*nearby, nullptr, lampDay) == 6.0f,
           "relight: a table emitter without lamps always glows");

    // Lane headlights: a lamp's visible source and its beam's haze scale.
    ke::kotor::SceneLight sourceFile;
    expect(ke::kotor::parseSceneLight(
               R"({"lights": [{"type": "spot", "position": [0, 0, 1], "direction": [0, -1, 0], "on_at": -2, "haze": 2.5,
                               "source": {"size": [0.2, 0.07], "luminance": 40, "glare": 0.8, "glare_size": 0.5,
                                          "streak": 1, "streak_length": 0.15, "facing": 60, "side": 0.2, "offset": 0.03}},
                              {"position": [1, 0, 1], "source": {}}]})",
               sourceFile, error)
               && sourceFile.lights[0].source && sourceFile.lights[0].source->width == 0.2f
               && sourceFile.lights[0].source->height == 0.07f && sourceFile.lights[0].source->luminance == 40.0f
               && sourceFile.lights[0].source->streak == 1.0f && sourceFile.lights[0].source->facing == 60.0f
               && sourceFile.lights[0].haze == 2.5f && sourceFile.lights[1].source
               && sourceFile.lights[1].source->luminance == 20.0f && sourceFile.lights[1].haze == 1.0f,
           "relight: lamp source keys parse");
    ke::kotor::SceneLight badSource;
    expect(!ke::kotor::parseSceneLight(R"({"lights": [{"position": [0, 0, 1], "source": {"size": [0.2]}}]})", badSource,
                                       error)
               && !ke::kotor::parseSceneLight(R"({"lights": [{"position": [0, 0, 1], "source": {"glow": 1}}]})",
                                              badSource, error),
           "relight: a bad lamp source is refused");
}

// Lane atmos: the scene light file reader, the settings keys and the data-level apply.
void testSceneLight()
{
    using ke::kotor::SceneLight;
    SceneLight light;
    std::string error;
    const char* json = R"({
        // a comment line
        "version": 1, "module": "DANM13", "_note": "ignored",
        "sun": {"azimuth": 90, "elevation": 30, "color": [1.0, 0.8, 0.6], "intensity": 1.5},
        "ambient": {"intensity": 0.5},
        "exposure": 0.5,
        "grade": {"temperature": 0.2, "saturation": 1.1},
        "fog": {"enabled": false, "density": 2},
        "lights": [{"type": "spot", "position": [1, 2, 3], "direction": [0, 0, -2], "cone": 20, "relight": true}],
        "volumetrics": {"enabled": true, "density": 0.02, "base_height": null, "max_distance": 60,
                        "clear_distance": 12, "sky_veil": 0.4}
    })";
    expect(ke::kotor::parseSceneLight(json, light, error), "scene light: a full file parses");
    expect(light.appliesTo("danm13") && !light.appliesTo("danm14"), "scene light: module match ignores case");
    const std::optional<ke::kotor::Vec3> sun = light.sunDirection();
    expect(sun && std::fabs(sun->x - 0.866f) < 1e-3f && std::fabs(sun->y) < 1e-3f && std::fabs(sun->z - 0.5f) < 1e-3f,
           "scene light: azimuth 90 is +X (east), elevation 30");
    expect(light.lights.size() == 1 && light.lights[0].spot && std::fabs(light.lights[0].direction.z + 1.0f) < 1e-6f
               && light.lights[0].relight,
           "scene light: a spot light, its direction normalised");
    expect(light.volumetrics.enabled && *light.volumetrics.enabled && !light.volumetrics.baseHeight
               && light.volumetrics.maxDistance == 60.0f,
           "scene light: volumetrics");
    expect(light.volumetrics.clearDistance == 12.0f && std::fabs(light.volumetrics.skyVeil - 0.4f) < 1e-6f,
           "scene light: clear distance and sky veil");
    {
        SceneLight withClouds;
        expect(ke::kotor::parseSceneLight(R"({"sky": {"stars": 2, "clouds": {"coverage": 0.3}}})", withClouds, error)
                   && withClouds.sky.enabled && withClouds.sky.stars == 2.0f && withClouds.sky.cloudCoverage == 0.3f
                   && withClouds.needsComposite(),
               "scene light: sky");
    }
    {
        // The procedural sky follows whatever sun it is given (the shared one, kotor/Relight.h).
        ke::kotor::SkyParams params;
        params.enabled = true;
        const auto at = [](float elevationDegrees) {
            const float e = elevationDegrees * 3.14159265f / 180.0f;
            return ke::kotor::Vec3{0.0f, std::cos(e), std::sin(e)};
        };
        const ke::kotor::AtmosSky noon = ke::kotor::computeAtmosSky(params, at(65.0f), at(-65.0f));
        const ke::kotor::AtmosSky dusk = ke::kotor::computeAtmosSky(params, at(4.0f), at(-4.0f));
        const ke::kotor::AtmosSky night = ke::kotor::computeAtmosSky(params, at(-40.0f), at(40.0f));
        expect(noon.night == 0.0f && night.night == 1.0f && dusk.twilight > 0.5f, "sky: night and twilight weights");
        expect(dusk.sunColour.z < dusk.sunColour.x && dusk.sunColour.x < noon.sunColour.x,
               "sky: low sun is dimmer and redder");
        expect(dusk.hazeDensityScale > noon.hazeDensityScale, "sky: thicker haze at dusk");
        expect(night.skyAdaptation > noon.skyAdaptation && night.moonColour.z > night.moonColour.x,
               "sky: the eye adapts at night, the moon is blue");
        ke::kotor::Scene scene;
        const auto [sharedSun, sharedMoon] = ke::kotor::sharedSunAndMoon(scene);
        expect(sharedSun.z > 0.0f && std::fabs(sharedMoon.z + sharedSun.z) < 1e-5f, "sky: without a time of day, retail's sun");
    }
    expect(light.needsComposite(), "scene light: exposure and grade need the composite");
    {
        SceneLight gi;
        expect(gi.giStrength == ke::kotor::kDefaultGiStrength && ke::kotor::parseSceneLight(R"({"gi_strength": 0.25})", gi, error)
                   && gi.giStrength == 0.25f,
               "scene light: gi_strength");
        expect(!ke::kotor::parseSceneLight(R"({"gi_strength": -1})", gi, error), "scene light: gi_strength out of range refused");
    }

    ke::kotor::Scene scene;
    scene.diffuse = {0.5f, 0.5f, 0.5f};
    scene.ambient = {0.4f, 0.4f, 0.4f};
    scene.dynamicAmbient = {0.2f, 0.2f, 0.2f};
    scene.fogOn = true;
    scene.fogNear = 10.0f;
    scene.fogFar = 100.0f;
    const std::size_t lightsBefore = scene.lights.size();
    auto shared = std::make_shared<SceneLight>(light);
    const std::vector<std::string> log = ke::kotor::applySceneLight(shared, scene);
    expect(!log.empty() && scene.sceneLight == shared, "scene light: applied and kept on the scene");
    expect(std::fabs(scene.diffuse.x - 1.5f) < 1e-6f && std::fabs(scene.diffuse.z - 0.9f) < 1e-6f,
           "scene light: sun colour times intensity");
    expect(std::fabs(scene.ambient.x - 0.2f) < 1e-6f && std::fabs(scene.dynamicAmbient.x - 0.1f) < 1e-6f,
           "scene light: ambient intensity scales both ambients");
    expect(!scene.fogOn && scene.fogNear == 5.0f && scene.fogFar == 50.0f, "scene light: fog off, density halves the range");
    expect(scene.lights.size() == lightsBefore + 1 && scene.lights.back().dynamicType == 1, "scene light: light appended");
    expect(std::fabs(ke::kotor::length(scene.sunPosition) - ke::kotor::length(ke::kotor::Vec3{4000.0f, 4500.0f, 7000.0f}))
               < 1.0f && scene.sunPosition.x > 0.0f,
           "scene light: the sun keeps retail's distance in the asked direction");

    const auto refused = [&](const char* text) {
        SceneLight ignored;
        std::string why;
        return !ke::kotor::parseSceneLight(text, ignored, why) && !why.empty();
    };
    expect(refused(R"({"sun": {"azimuth": 10}})"), "scene light: azimuth without elevation refused");
    expect(refused(R"({"sunn": {}})"), "scene light: unknown key refused");
    expect(refused(R"({"volumetrics": {"sky_veil": 2}})"), "scene light: sky veil above 1 refused");
    expect(refused(R"({"sky": {"time_of_day": 12}})"), "scene light: the hour belongs to time_of_day, not sky");
    expect(refused(R"({"exposure": 99})"), "scene light: out of range refused");
    expect(refused(R"({"lights": [{"colour": [1, 1, 1]}]})"), "scene light: a light without a position refused");
    expect(refused(R"({"exposure": 1,})"), "scene light: trailing comma refused");
    expect(refused(R"({"exposure": 1} x)"), "scene light: text after the document refused");
    {
        // Lane worlds: sun discs, volumetric clouds, the horizon, the ground dust and the light-shaft limit.
        SceneLight worlds;
        const char* text = R"({
            "sky": {"enabled": false, "rooms": ["m18aa_05a"],
                    "suns": [{"diameter": 0.6}, {"azimuth_offset": 14, "elevation_offset": -3, "light": 0.4}],
                    "volumetric_clouds": {"type": "cirrus", "coverage": 0.2, "bottom": 8000, "shadows": 0.1}},
            "horizon": {"match": 0.8, "keep_below": 3, "far_terrain": {"amplitude": 9, "fade_start": 2000, "fade_end": 6000}},
            "volumetrics": {"shaft_limit": 1.5, "shaft_phase_max": 4,
                            "ground_dust": {"density": 0.05, "height": 1.2, "wind_direction": 200, "gusts": 0.8}}
        })";
        expect(ke::kotor::parseSceneLight(text, worlds, error) && !worlds.sky.enabled && worlds.needsComposite(),
               "worlds: a file with the worlds keys parses and needs the composite");
        expect(worlds.sky.suns.size() == 2 && worlds.sky.suns[0].diameter == 0.6f && worlds.sky.suns[1].light == 0.4f
                   && worlds.sky.suns[1].intensity < worlds.sky.suns[0].intensity,
               "worlds: sun discs, the second dimmer by default");
        expect(worlds.sky.clouds.enabled && worlds.sky.clouds.type == ke::kotor::VolumetricClouds::Type::Cirrus
                   && worlds.sky.clouds.bottom == 8000.0f,
               "worlds: volumetric clouds");
        expect(worlds.horizon.enabled && worlds.horizon.keepBelow == 3.0f && worlds.horizon.farTerrain.enabled
                   && worlds.horizon.farTerrain.amplitude == 9.0f,
               "worlds: horizon and far terrain");
        expect(worlds.volumetrics.groundDust.enabled && worlds.volumetrics.groundDust.windDirection == 200.0f
                   && worlds.volumetrics.groundDust.gusts == 0.8f && worlds.volumetrics.shaftLimit == 1.5f,
               "worlds: ground dust and shaft limit");
        expect(refused(R"({"sky": {"volumetric_clouds": {"type": "nimbus"}}})"), "worlds: unknown cloud type refused");
        {
            // Lane clouds: the cirrus sheet, the moons' light, the erosion and the sky's share; defaults without them.
            SceneLight clouds;
            expect(ke::kotor::parseSceneLight(R"({"sky": {"volumetric_clouds": {"cirrus": 0.3, "cirrus_height": 8500,
                       "moon_light": 1.5, "erosion": 0.5, "sky_light": 1.2}}})",
                                              clouds, error)
                       && clouds.sky.clouds.cirrus == 0.3f && clouds.sky.clouds.cirrusHeight == 8500.0f
                       && clouds.sky.clouds.moonLight == 1.5f && clouds.sky.clouds.erosion == 0.5f
                       && clouds.sky.clouds.skyLight == 1.2f,
                   "clouds: cirrus, moon light, erosion and sky light parse");
            expect(worlds.sky.clouds.cirrus == 0.0f && worlds.sky.clouds.moonLight == 1.0f
                       && worlds.sky.clouds.erosion == 1.0f && worlds.sky.clouds.skyLight == 1.0f,
                   "clouds: no cirrus and unit gains by default");
            expect(refused(R"({"sky": {"volumetric_clouds": {"cirrus": 1.5}}})"), "clouds: cirrus above 1 refused");
        }
        expect(refused(R"({"horizon": {"far_terrain": {"fade_start": 5000, "fade_end": 4000}}})"),
               "worlds: far terrain fading out before it fades in refused");
        expect(refused(R"({"sky": {"suns": [{}, {}, {}, {}, {}]}})"), "worlds: more than four suns refused");
    }
    SceneLight empty;
    expect(ke::kotor::parseSceneLight("{}", empty, error) && !empty.needsComposite() && !empty.sunDirection(),
           "scene light: an empty file changes nothing");
    ke::kotor::Scene untouched;
    const ke::kotor::Vec3 sunBefore = untouched.sunPosition;
    ke::kotor::applySceneLight(std::make_shared<SceneLight>(empty), untouched);
    expect(untouched.sunPosition.x == sunBefore.x && untouched.fogFar == ke::kotor::Scene{}.fogFar,
           "scene light: an empty file keeps the area's values");

    ke::RemasterSettings settings;
    expect(!settings.atmosphereAsked(), "atmosphere settings default to off");
    expect(ke::applyRemasterArg("--remaster-volumetrics", "", settings) && settings.volumetrics,
           "--remaster-volumetrics");
    expect(ke::applyRemasterArg("--remaster-scene-light", "C:/a/b.json", settings)
               && settings.sceneLight == std::filesystem::path("C:/a/b.json"),
           "--remaster-scene-light");
    expect(!ke::applyRemasterArg("--remaster-scene-light-dir", "", settings), "--remaster-scene-light-dir needs a folder");
    namespace fs = std::filesystem;
    const fs::path dir = fs::temp_directory_path() / "kotor_scene_light_test";
    std::error_code ec;
    fs::create_directories(dir, ec);
    {
        std::ofstream out(dir / "danm13.json");
        out << "{}";
    }
    expect(ke::kotor::resolveSceneLight("x.json", dir, "danm13") == dir / "danm13.json"
               && ke::kotor::resolveSceneLight("x.json", dir, "danm14") == fs::path("x.json"),
           "scene light: <dir>/<module>.json first, the file otherwise");
    const fs::path ini = dir / "settings.ini";
    {
        std::ofstream out(ini, std::ios::binary);
        out << "remaster.volumetrics=1\r\nremaster.scene_light_dir=D:/lights \r\n";
    }
    ke::RemasterSettings read;
    expect(ke::readRemasterSettings(ini, read) && read.volumetrics && read.sceneLightDir == fs::path("D:/lights"),
           "remaster.volumetrics and remaster.scene_light_dir keys");
    fs::remove_all(dir, ec);
}

void testTextureCache()
{
    namespace fs = std::filesystem;
    using ke::kotor::TextureCache;
    const fs::path root = fs::temp_directory_path() / "kotor_texture_cache_test";
    std::error_code ec;
    fs::remove_all(root, ec);
    fs::create_directories(root / "pack" / "sub");
    const fs::path install = root / "install";
    fs::create_directories(install / "override");
    // 16x16 replacements of 8x8 shipped textures; bottom-up TGA rows are addressed in file order.
    writeTga(root / "pack" / "good.tga", 16, 16, true, false, [](int x, int y, int c) { return gradient(x / 2, y / 2, c); });
    writeTga(root / "pack" / "wide.tga", 32, 16, true, false, [](int x, int y, int c) { return gradient(x / 4, y / 2, c); });
    writeTga(root / "pack" / "small.tga", 4, 4, true, false, [](int x, int y, int c) { return gradient(x, y, c); });
    writeTga(root / "pack" / "cutout.tga", 16, 16, true, false, [](int x, int y, int c) { return gradient(x / 2, y / 2, c); });
    writeTga(root / "pack" / "keepalpha.tga", 16, 16, true, true, [](int x, int y, int c) { return gradient(x / 2, y / 2, c); });
    writeTga(root / "pack" / "opaque.tga", 16, 16, true, true, [](int x, int y, int c) { return gradient(x / 2, y / 2, c); });
    writeTga(root / "pack" / "water.tga", 16, 16, true, false, [](int x, int y, int c) { return gradient(x / 2, y / 2, c); });
    writeTga(root / "pack" / "sub" / "good.tga", 16, 16, true, false, [](int, int, int) { return std::uint8_t{9}; });
    writeTga(root / "pack" / "flip.tga", 16, 16, false, false, [](int x, int y, int c) { return gradient(x / 2, y / 2, c); });
    std::ofstream(root / "pack" / "pic.png") << "png";

    std::string error;
    expect(TextureCache::open(install / "override", install, error) == nullptr && !error.empty(),
           "texture cache: a folder inside the install is refused");
    expect(TextureCache::open(root / "missing", install, error) == nullptr, "texture cache: a missing folder is refused");
    auto cache = TextureCache::open(root / "pack", install, error);
    expect(cache != nullptr && cache->entries() == 9, "texture cache: indexes the folder");
    if (!cache) {
        return;
    }
    // A picture-order (PNG) file stored upside down is turned to match the shipped texels.
    cache->setDecoder(".png", [](const fs::path&, ke::kotor::Image& out, std::string&) {
        out.width = 16;
        out.height = 16;
        for (int y = 0; y < 16; ++y) {
            for (int x = 0; x < 16; ++x) {
                for (int c = 0; c < 4; ++c) {
                    out.rgba.push_back(c == 3 ? 255u : gradient(x / 2, (15 - y) / 2, c));
                }
            }
        }
        return true;
    });

    ke::kotor::Texture out;
    const ke::kotor::Texture good = shippedTexture("good", 8, 8, false);
    expect(cache->replacement(good, out) && out.image.width == 16 && out.image.height == 16,
           "texture cache: replaces a shipped texture");
    // Sorted folder order: pack/good.tga wins over pack/sub/good.tga.
    expect(out.image.rgba[0] == gradient(0, 0, 0) && out.image.rgba[(15 * 16 + 15) * 4 + 1] == gradient(7, 7, 1),
           "texture cache: first folder wins, file order kept");
    expect(ke::kotor::downsampleImage(out.image, 8, 8).rgba == good.image.rgba,
           "texture cache: replacement matches the shipped texels when reduced");
    expect(!cache->replacement(shippedTexture("wide", 8, 8, false), out) && !cache->refusal("wide").empty(),
           "texture cache: another aspect is refused");
    expect(!cache->replacement(shippedTexture("small", 8, 8, false), out), "texture cache: a smaller image is refused");
    expect(!cache->replacement(shippedTexture("cutout", 8, 8, true), out),
           "texture cache: an opaque replacement of an alpha texture is refused");
    expect(cache->replacement(shippedTexture("keepalpha", 8, 8, true), out) && out.hasAlpha && out.image.rgba[3] == 0u,
           "texture cache: alpha kept when the shipped texture has alpha");
    expect(cache->replacement(shippedTexture("opaque", 8, 8, false), out) && !out.hasAlpha && out.image.rgba[3] == 255u,
           "texture cache: alpha forced opaque when the shipped texture has none");
    ke::kotor::Texture water = shippedTexture("water", 8, 8, false);
    water.txi.procedure = ke::kotor::TxiInfo::Procedure::Water;
    expect(!cache->replacement(water, out), "texture cache: animated water/arturo procedures keep the shipped texels");
    ke::kotor::Texture pic = shippedTexture("pic", 8, 8, false);
    expect(cache->replacement(pic, out) && ke::kotor::downsampleImage(out.image, 8, 8).rgba == pic.image.rgba,
           "texture cache: picture-order file oriented as the shipped texture");
    ke::kotor::Texture clamped = shippedTexture("good", 8, 8, false);
    clamped.clamp = 3;
    clamped.txi.envMap = "cm_baremetal";
    expect(cache->replacement(clamped, out) && out.clamp == 3 && out.txi.envMap == "cm_baremetal",
           "texture cache: TXI and wrap stay the shipped ones");
    ke::kotor::Texture flip = shippedTexture("flip", 8, 8, false);
    expect(cache->replacement(flip, out) && out.image.rgba[1] == gradient(0, 7, 1),
           "texture cache: a bottom-up TGA is addressed in file order, as the shipped loader does");
    expect(fs::is_empty(install / "override") && cache->stats().refused == 4,
           "texture cache: nothing written, each refusal counted once");
    fs::remove_all(root, ec);
}

// GPU safety (render/GpuSafety.h): SHA-256, the crash sentinel and safe mode, the quarantine, the driver blocklist
// and the geometry sanitising, all CPU-side.
void testGpuSafety()
{
    namespace fs = std::filesystem;
    const auto hex = [](const std::string& text) { return ke::sha256Hex(ke::sha256(text.data(), text.size())); };
    expect(hex("") == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "sha256 empty");
    expect(hex("abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", "sha256 abc");
    expect(hex("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")
               == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
           "sha256 two-block padding");
    expect(hex(std::string(1000, 'a')) == "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3",
           "sha256 1000 bytes");
    const ke::ShaderManifestEntry manifest[] = {{"abc", 3u, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}};
    expect(ke::findShaderManifestEntry(manifest, ke::sha256("abc", 3), 3) == &manifest[0], "manifest finds a listed blob");
    expect(ke::findShaderManifestEntry(manifest, ke::sha256("abd", 3), 3) == nullptr, "manifest refuses a changed blob");

    // Feature groups.
    ke::RemasterSettings classic;
    expect(ke::gpuFeaturesOf(classic) == 0, "default settings run no GPU feature (Classic)");
    ke::RemasterSettings rt;
    rt.enabled = true;
    rt.rayTracing.shadows = true;
    rt.rayTracing.pathTracing = true;
    rt.frameGeneration = true;
    const std::uint32_t asked = ke::gpuFeaturesOf(rt);
    expect(ke::gpuFeatureList(asked) == "remaster,rt_shadows,pt,frame_generation,fsr", "feature list names");
    expect(ke::parseGpuFeatureList(ke::gpuFeatureList(asked)) == asked, "feature list round trip");
    ke::RemasterSettings off = rt;
    ke::disableGpuFeatures(off, ke::kGpuRtShadows | ke::kGpuFrameGen);
    expect(!off.rayTracing.shadows && !off.frameGeneration && off.rayTracing.pathTracing && off.enabled,
           "disable turns off only what is named");
    ke::disableGpuFeatures(off, ke::kGpuRemasterFrame);
    expect(!off.enabled && !off.rayTracing.pathTracing && ke::gpuFeaturesOf(off) == 0, "remaster off is Classic");

    // The crash sentinel: a marker left by an unfinished run starts the next one in safe mode.
    const fs::path dir = fs::temp_directory_path() / "kotor_gpu_safety_test";
    std::error_code ec;
    fs::remove_all(dir, ec);
    {
        ke::GpuSentinel first;
        first.setDirectory(dir);
        ke::RemasterSettings settings = rt;
        const ke::GpuSafetyStartup start = first.startup(settings, false);
        expect(!start.safeMode && start.refused == 0 && start.notice.empty(), "first run: no safe mode");
        first.arm(ke::gpuFeaturesOf(settings), "startup");
        expect(fs::exists(first.markerPath()), "arm writes the marker");
        // The process dies here (device lost, hard reset): the marker stays.
    }
    {
        ke::GpuSentinel second;
        second.setDirectory(dir);
        ke::RemasterSettings settings = rt;
        const ke::GpuSafetyStartup start = second.startup(settings, false);
        expect(start.safeMode, "a leftover marker starts safe mode");
        expect(!settings.enabled && ke::gpuFeaturesOf(settings) == 0, "safe mode is Classic");
        expect((start.quarantined & asked) == asked, "every feature in the marker is quarantined");
        expect(!fs::exists(second.markerPath()) && fs::exists(second.quarantinePath()),
               "the marker is consumed, the quarantine written");
        expect(start.notice.find("--remaster-reset-safe-mode") != std::string::npos, "the notice says how to re-enable");
    }
    {
        // A later run: no marker, but the quarantine keeps the crashed features off (no repeat on its own).
        ke::GpuSentinel third;
        third.setDirectory(dir);
        ke::RemasterSettings settings = rt;
        settings.bloom = true;
        const ke::GpuSafetyStartup start = third.startup(settings, false);
        expect(!start.safeMode && start.refused == asked, "quarantined features refused again");
        expect(!settings.enabled && !settings.bloom, "remaster quarantined: Classic");
        // Clean frames clear the marker; a clean exit too.
        third.arm(ke::kGpuHiresTextures, "startup");
        for (std::uint32_t i = 0; i < ke::GpuSentinel::kClearAfterFrames; ++i) {
            third.frameCompleted();
        }
        expect(!fs::exists(third.markerPath()), "the marker goes after the first frames");
        third.arm(ke::kGpuHiresTextures, "module");
        third.clear();
        expect(!fs::exists(third.markerPath()), "a clean exit removes the marker");
    }
    {
        ke::GpuSentinel reset;
        reset.setDirectory(dir);
        ke::RemasterSettings settings = rt;
        const ke::GpuSafetyStartup start = reset.startup(settings, true);
        expect(!start.safeMode && start.refused == 0 && settings == rt && !fs::exists(reset.quarantinePath()),
               "--remaster-reset-safe-mode re-enables everything");
        // The watchdog's quarantine and a fatal GPU error's are both remembered.
        reset.arm(ke::gpuFeaturesOf(settings), "startup");
        reset.quarantine(ke::kGpuPathTracing, "GPU watchdog: test");
        reset.fatal("device lost: test");
        reset.clear();
    }
    {
        ke::GpuSentinel after;
        after.setDirectory(dir);
        ke::RemasterSettings settings = rt;
        settings.rayTracing.pathTracing = false;
        const ke::GpuSafetyStartup start = after.startup(settings, false);
        expect(!start.safeMode && (start.quarantined & ke::kGpuPathTracing) != 0
                   && (start.quarantined & ke::kGpuRtShadows) != 0,
               "watchdog and fatal-error quarantines persist");
    }
    fs::remove_all(dir, ec);

    // Driver blocklist.
    ke::GpuDeviceIdentity amd;
    amd.vendorId = 0x1002;
    amd.driverVersion = 8414210;
    amd.deviceName = "AMD Radeon RX 9070 XT";
    const ke::GpuBlockEntry table[] = {{0x1002, 0, 0, 8414000, 8414999, ke::kGpuRtShadows, "test"}};
    std::vector<std::string> lines;
    expect(ke::gpuBlockedFeatures(amd, table, lines) == ke::kGpuRtShadows && lines.size() == 1, "blocklist match");
    amd.driverVersion = 9000000;
    expect(ke::gpuBlockedFeatures(amd, table, lines) == 0, "blocklist version range");
    amd.vendorId = 0x10DE;
    amd.driverVersion = 8414210;
    expect(ke::gpuBlockedFeatures(amd, table, lines) == 0, "blocklist vendor");

    // Geometry sanitising.
    const float nan = std::numeric_limits<float>::quiet_NaN();
    const float positions[] = {0, 0, 0, 1, 0, 0, 0, 1, 0, 2, 0, 0, nan, 0, 0, 2e6f, 0, 0};
    const std::uint32_t good[] = {0, 1, 2};
    const std::uint32_t mixed[] = {0, 1, 2, 0, 1, 3, 0, 1, 4, 0, 1, 5, 0, 1, 9, 0, 0, 1};
    ke::GeometryCheck check = ke::checkTriangles(positions, 12, 6, good, 0, 3);
    expect(!check.rejected() && check.triangles == 1 && check.degenerate == 0, "a good triangle passes");
    check = ke::checkTriangles(positions, 12, 6, mixed, 0, 18);
    expect(check.triangles == 6 && check.degenerate == 2 && check.nonFinite == 1 && check.outOfRange == 1
               && check.badIndex == 1 && check.rejected(),
           "collinear and repeated-index triangles counted, NaN / huge / bad index rejected");
    const float identity[16] = {1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 5, 6, 7, 1};
    float broken[16];
    std::copy(std::begin(identity), std::end(identity), broken);
    expect(ke::finiteTransform(identity), "an affine transform passes");
    broken[5] = nan;
    expect(!ke::finiteTransform(broken), "a NaN transform is refused");
    std::copy(std::begin(identity), std::end(identity), broken);
    broken[3] = 0.5f;
    expect(!ke::finiteTransform(broken), "a projective transform is refused");
}

// The runtime shader capability gate (render/SpirvCapabilities.h): what a module declares against what a device
// enabled. The device below is the RX 9070 XT as vulkaninfo reports it (driver 2.0.416): no
// VK_NV_cooperative_matrix2. KOTOR_FSR_SIGNEDBIN=<dir with amd_fidelityfx_framegeneration_vk.dll> adds the FSR
// frame generation runtime's own modules (its SPIR-V is stored plain).
void testSpirvCapabilities()
{
    // OpCapability Shader, OpCapability CooperativeMatrixConversionsNV, OpExtension "SPV_NV_cooperative_matrix2",
    // then OpFunction (where the scan stops).
    std::vector<std::uint32_t> module = {0x07230203u, 0x00010500u, 0u, 10u, 0u, (2u << 16) | 17u, 1u,
                                         (2u << 16) | 17u, 5431u};
    const char text[] = "SPV_NV_cooperative_matrix2";
    std::vector<std::uint32_t> words((sizeof(text) + 3) / 4, 0u);
    std::memcpy(words.data(), text, sizeof(text));
    module.push_back(static_cast<std::uint32_t>((words.size() + 1) << 16) | 10u);
    module.insert(module.end(), words.begin(), words.end());
    module.push_back((5u << 16) | 54u);
    module.insert(module.end(), {1u, 2u, 0u, 3u});
    const ke::SpirvDeclarations declared = ke::scanSpirv(module.data(), module.size() * 4);
    expect(declared.valid && declared.capabilities.size() == 2 && declared.extensions.size() == 1
               && declared.extensions[0] == "SPV_NV_cooperative_matrix2",
           "SPIR-V scan finds the capabilities and the extension before the first function");

    ke::DeviceShaderSupport rx9070;
    rx9070.apiVersion = (1u << 22) | (4u << 12);
    rx9070.subgroupOperations = 0xFFu;
    rx9070.extensions = {"VK_KHR_cooperative_matrix", "VK_EXT_shader_float8", "VK_KHR_compute_shader_derivatives",
                         "VK_EXT_shader_image_atomic_int64", "VK_KHR_shader_bfloat16"};
    rx9070.features = {"shaderFloat16", "shaderInt8", "shaderInt16", "shaderInt64", "shaderBufferInt64Atomics",
                       "variablePointers", "variablePointersStorageBuffer", "vulkanMemoryModel",
                       "shaderStorageImageReadWithoutFormat", "shaderStorageImageWriteWithoutFormat",
                       "cooperativeMatrix", "shaderFloat8", "shaderFloat8CooperativeMatrix",
                       "computeDerivativeGroupLinear", "computeDerivativeGroupQuads", "shaderImageInt64Atomics",
                       "shaderDemoteToHelperInvocation", "shaderIntegerDotProduct"};
    const std::string unmet = ke::unmetSpirvRequirement(declared, rx9070);
    expect(unmet.find("CooperativeMatrixConversionsNV") != std::string::npos
               && unmet.find("VK_NV_cooperative_matrix2") != std::string::npos,
           "a cooperative matrix 2 module is refused on a device without VK_NV_cooperative_matrix2");
    ke::DeviceShaderSupport withMatrix2 = rx9070;
    withMatrix2.extensions.insert("VK_NV_cooperative_matrix2");
    withMatrix2.features.insert("cooperativeMatrixConversions");
    expect(ke::unmetSpirvRequirement(declared, withMatrix2).empty(),
           "the same module passes once the extension and its feature are enabled");
    module[8] = 99999u; // a capability the table does not know
    expect(!ke::unmetSpirvRequirement(ke::scanSpirv(module.data(), module.size() * 4), withMatrix2).empty(),
           "an unknown capability is refused, not assumed");
    expect(!ke::scanSpirv(module.data(), 12).valid, "a truncated module is not valid");

    const std::string signedbin = ke::gpuSafetyEnv("KOTOR_FSR_SIGNEDBIN");
    if (signedbin.empty()) {
        return;
    }
    std::ifstream file(std::filesystem::path(signedbin) / "amd_fidelityfx_framegeneration_vk.dll", std::ios::binary);
    const std::vector<char> bytes((std::istreambuf_iterator<char>(file)), std::istreambuf_iterator<char>());
    std::size_t modules = 0;
    std::size_t refused = 0;
    std::size_t refusedForMatrix2 = 0;
    for (std::size_t at = 0; at + 20 <= bytes.size(); at += 4) {
        std::uint32_t magic = 0;
        std::memcpy(&magic, bytes.data() + at, 4);
        if (magic != 0x07230203u) {
            continue;
        }
        std::vector<std::uint32_t> code((bytes.size() - at) / 4);
        std::memcpy(code.data(), bytes.data() + at, code.size() * 4);
        const ke::SpirvDeclarations found = ke::scanSpirv(code.data(), code.size() * 4);
        if (!found.valid || found.capabilities.empty()) {
            continue;
        }
        ++modules;
        const std::string why = ke::unmetSpirvRequirement(found, rx9070);
        refused += why.empty() ? 0u : 1u;
        refusedForMatrix2 += why.find("cooperative_matrix2") != std::string::npos
            || why.find("CooperativeMatrixConversionsNV") != std::string::npos;
        if (!why.empty() && why.find("ooperative") == std::string::npos) {
            std::cerr << "FSR frame generation module refused for another reason: " << why << "\n";
        }
    }
    std::cout << "FSR frame generation SPIR-V: " << modules << " modules, " << refused << " refused on the RX 9070 XT ("
              << refusedForMatrix2 << " for VK_NV_cooperative_matrix2)\n";
    expect(modules > 0 && refused == refusedForMatrix2 && refusedForMatrix2 > 0,
           "only the cooperative matrix 2 modules of the FSR frame generation runtime are refused");
}

// Capture tooling (app/Cinema.h): easing, the centripetal Catmull-Rom spline, the spring and the director.
void testCinema()
{
    using namespace ke::cinema;
    bool endpoints = true;
    bool monotonic = true;
    for (Ease kind : {Ease::Linear, Ease::In, Ease::Out, Ease::InOut}) {
        endpoints = endpoints && ease(kind, 0.0f) == 0.0f && std::fabs(ease(kind, 1.0f) - 1.0f) < 1e-6f
            && ease(kind, -1.0f) == 0.0f && std::fabs(ease(kind, 2.0f) - 1.0f) < 1e-6f;
        float previous = 0.0f;
        for (int i = 1; i <= 100; ++i) {
            const float value = ease(kind, static_cast<float>(i) / 100.0f);
            monotonic = monotonic && value >= previous;
            previous = value;
        }
    }
    expect(endpoints, "cinema: every ease maps 0 to 0 and 1 to 1, clamped outside");
    expect(monotonic, "cinema: every ease is monotonic");
    expect(std::fabs(ease(Ease::InOut, 0.5f) - 0.5f) < 1e-6f && std::fabs(ease(Ease::In, 0.5f) - 0.125f) < 1e-6f
               && std::fabs(ease(Ease::Out, 0.5f) - 0.875f) < 1e-6f,
           "cinema: cubic in / out / in-out values at the midpoint");
    expect(std::fabs(ease(Ease::InOut, 0.25f) + ease(Ease::InOut, 0.75f) - 1.0f) < 1e-6f,
           "cinema: in-out is point-symmetric about the midpoint");
    Ease parsed = Ease::Linear;
    expect(parseEase("inout", parsed) && parsed == Ease::InOut && !parseEase("bounce", parsed), "cinema: ease names");

    const V3 a{0.0f, 0.0f, 0.0f};
    const V3 b{1.0f, 0.0f, 0.0f};
    const V3 c{1.1f, 0.0f, 0.0f};
    const V3 e{5.0f, 0.0f, 0.0f};
    expect(length(catmullRom(a, b, c, e, 0.0f) - b) < 1e-5f && length(catmullRom(a, b, c, e, 1.0f) - c) < 1e-5f,
           "cinema: the spline passes through its keys");
    // Uneven collinear keys: a uniform Catmull-Rom overshoots the short segment; the centripetal one stays inside
    // it and moves one way.
    bool inside = true;
    float previous = b.x;
    for (int i = 0; i <= 100; ++i) {
        const V3 p = catmullRom(a, b, c, e, static_cast<float>(i) / 100.0f);
        inside = inside && p.x >= b.x - 1e-5f && p.x <= c.x + 1e-5f && p.x >= previous - 1e-6f && std::fabs(p.y) < 1e-6f;
        previous = p.x;
    }
    expect(inside, "cinema: centripetal Catmull-Rom does not overshoot a short segment between long ones");
    expect(length(catmullRom(b, b, b, b, 0.5f) - b) < 1e-6f && length(catmullRom(a, a, b, b, 0.5f) - V3{0.5f, 0.0f, 0.0f}) < 0.2f,
           "cinema: coincident keys stay finite");

    std::vector<Key> keys(3);
    keys[0] = {0.0f, {0.0f, 0.0f, 1.0f}, {0.0f, 5.0f, 1.0f}, 40.0f, 0.0f};
    keys[1] = {1.0f, {2.0f, 0.0f, 1.0f}, {2.0f, 5.0f, 1.0f}, 50.0f, 10.0f};
    keys[2] = {3.0f, {2.0f, 4.0f, 1.0f}, {2.0f, 9.0f, 1.0f}, 30.0f, 0.0f};
    const Pose atKey = samplePath(keys, 1.0f);
    const Pose before = samplePath(keys, -1.0f);
    const Pose after = samplePath(keys, 9.0f);
    const Pose mid = samplePath(keys, 0.5f);
    expect(length(atKey.eye - keys[1].eye) < 1e-5f && std::fabs(atKey.fovy - 50.0f) < 1e-4f
               && std::fabs(atKey.roll - 10.0f) < 1e-4f,
           "cinema: the path is at its key at the key's time");
    expect(length(before.eye - keys[0].eye) < 1e-6f && length(after.eye - keys[2].eye) < 1e-6f,
           "cinema: the path holds its first and last keys outside its span");
    expect(std::fabs(mid.fovy - 45.0f) < 1e-4f && std::fabs(mid.roll - 5.0f) < 1e-4f,
           "cinema: field of view and roll are linear between keys");

    // The spring settles on a step without overshoot, for any frame rate.
    for (float dt : {1.0f / 30.0f, 1.0f / 60.0f, 0.5f}) {
        Spring spring;
        spring.reset({0.0f, 0.0f, 0.0f});
        bool under = true;
        float x = 0.0f;
        for (int i = 0; i < static_cast<int>(3.0f / dt); ++i) {
            x = spring.step({1.0f, 0.0f, 0.0f}, 8.0f, dt).x;
            under = under && x <= 1.0f + 1e-6f;
        }
        expect(under && x > 0.995f, "cinema: the critically damped spring settles without overshoot");
    }

    Director director;
    std::string message;
    bool ok = director.command("campath begin push", message) && director.command("key 2 0 4 1.6  0 0 1.5  30", message)
        && director.command("key 0 0 8 1.6  0 0 1.5  40 0", message) && director.command("campath end", message);
    expect(ok && director.hasPath("push") && message.find("2 keys") != std::string::npos,
           "cinema: a path is defined from begin / key / end (keys sorted by time)");
    expect(!director.command("key 0 1 2", message) && !director.command("campath play nothing", message)
               && !director.command("dof near 2.8", message),
           "cinema: bad lines are refused");
    expect(director.command("campath play push ease inout", message) && director.active(), "cinema: play starts the path");
    Pose pose;
    const Director::Resolve none;
    std::vector<float> ys;
    for (int frame = 0; frame <= 60; ++frame) {
        director.evaluate(1.0f / 30.0f, 55.0f, none, pose);
        ys.push_back(pose.eye.y);
    }
    expect(std::fabs(ys.front() - 8.0f) < 1e-5f && std::fabs(ys[30] - 6.0f) < 1e-3f && std::fabs(ys.back() - 4.0f) < 1e-5f
               && std::fabs(pose.fovy - 30.0f) < 1e-4f,
           "cinema: the path follows the game clock (frame 0 = key 0, frame 60 at 30 fps = 2 s = the last key)");
    expect(director.command("orbit player 3 1.5 0 90 2 35", message) && director.command("dof track 2.8", message)
               && director.dof().on && director.dof().track,
           "cinema: orbit and dof lines");
    const Director::Resolve atOrigin = [](const std::string& who, V3& at) {
        at = {10.0f, 20.0f, 0.0f};
        return who == "player";
    };
    director.evaluate(1.0f / 30.0f, 55.0f, atOrigin, pose);
    expect(length(pose.eye - V3{13.0f, 20.0f, 1.5f}) < 1e-4f && length(pose.target - V3{10.0f, 20.0f, 1.4f}) < 1e-4f
               && std::fabs(pose.fovy - 35.0f) < 1e-5f,
           "cinema: an orbit starts at its start angle around the creature, looking at its chest");
    director.stop();
    expect(!director.active(), "cinema: stop hands the view back");
}

} // namespace

// Lane materials: the surface classifier on shipped TXI text (quoted from the install's TPC tails) and the
// override file.
void testSurfaceClassifier()
{
    namespace kotor = ke::kotor;
    using kotor::SurfaceClass;
    const auto classify = [](const char* name, const char* txiText, std::map<std::uint32_t, float> walk = {},
                             bool room = true, SurfaceClass area = SurfaceClass::Unknown) {
        const kotor::TxiInfo txi = kotor::parseTxi(txiText);
        kotor::SurfaceEvidence e;
        e.name = name;
        e.txi = &txi;
        e.walkVotes = std::move(walk);
        e.roomGeometry = room;
        e.areaClass = area;
        return kotor::classifySurface(e);
    };
    // lhr_flr01 (Endar Spire floor): envmaptexture CM_Endar over a Metal (10) walkmesh.
    const kotor::SurfaceMaterial endarFloor = classify("lhr_flr01", "envmaptexture CM_Endar\r\n", {{10u, 12.0f}});
    expect(endarFloor.surface == SurfaceClass::Metal && endarFloor.reflectsEnv && endarFloor.metalness == 1.0f
               && endarFloor.source == kotor::SurfaceSource::Walkmesh,
           "surfaces: lhr_flr01 env-mapped over a metal walkmesh is metal");
    // lda_flr12 (Dantooine): envmaptexture CM_jedcom over Stone (4): a polished stone floor.
    const kotor::SurfaceMaterial jediFloor = classify("lda_flr12", "envmaptexture CM_jedcom\r\n", {{4u, 9.0f}, {1u, 1.0f}});
    expect(jediFloor.surface == SurfaceClass::Polished && jediFloor.reflectsEnv && jediFloor.roughness <= 0.15f,
           "surfaces: lda_flr12 env-mapped over stone is polished");
    // c_drdastro01: envmaptexture CM_baremetal names the metal.
    expect(classify("c_drdastro01", "envmaptexture CM_baremetal\r\n", {}, false).surface == SurfaceClass::Metal,
           "surfaces: CM_baremetal env map is metal");
    // lma_water03 (Manaan): wateralpha 0.3 with a bumpy shiny map.
    const kotor::SurfaceMaterial manaanWater =
        classify("lma_water03", "wateralpha 0.3\r\nbumpyshinytexture CM_MRPOOL\r\nbumpmaptexture LMA_Water01B\r\n");
    expect(manaanWater.surface == SurfaceClass::Water && manaanWater.reflectsEnv && manaanWater.envWeight == 0.3f
               && (manaanWater.flags & kotor::kSurfaceBump) != 0u,
           "surfaces: lma_water03 wateralpha is water");
    // lun_noiseb: a bump map with proceduretype water.
    expect(classify("lun_noiseb", "isbumpmap 1\r\nbumpmapscaling 5\r\n\r\nproceduretype water\r\n").surface
               == SurfaceClass::Water,
           "surfaces: proceduretype water is water");
    // lhr_dust01: blending additive.
    expect(classify("lhr_dust01", "blending additive\r\n").surface == SurfaceClass::Emissive,
           "surfaces: blending additive is emissive");
    // lts_win04: blending additive, envmaptexture window: glass first.
    expect(classify("lts_win04", "blending additive\r\n\r\nenvmaptexture window\r\n").surface == SurfaceClass::Glass,
           "surfaces: envmaptexture window is glass");
    // lma_floor03: bumpyshinytexture CM_UPMAN over a metal walkmesh.
    expect(classify("lma_floor03", "bumpyshinytexture CM_UPMAN\r\nbumpmaptexture LMA_floor03BMP\r\n", {{10u, 5.0f}}).surface
               == SurfaceClass::Metal,
           "surfaces: lma_floor03 bumpy shiny over metal is metal");
    // No TXI: the walkmesh (lda_rock06 over Dirt), the name (lda_leaf02), the area (lhr_wall01 on the Endar Spire).
    expect(classify("lda_rock06", "", {{1u, 30.0f}}).surface == SurfaceClass::Stone, "surfaces: dirt walkmesh is stone");
    expect(classify("lda_leaf02", "").surface == SurfaceClass::Foliage, "surfaces: leaf name is foliage");
    const kotor::SurfaceMaterial endarWall = classify("lhr_wall01", "", {}, true, SurfaceClass::Metal);
    expect(endarWall.surface == SurfaceClass::Metal && endarWall.source == kotor::SurfaceSource::Area,
           "surfaces: an unknown room texture takes the area's walkmesh class");
    expect(endarWall.metalness == 0.0f && endarWall.roughness >= 0.5f && endarWall.f0 == 0.04f,
           "surfaces: area-inferred metal without a retail env map is painted (dielectric)");
    {
        // lhr_trim01 / lhr_wall01 are metal by the walkmesh under a few upward faces (trim tops), most of their area
        // is wall: painted. A floor (most of its area over a metal walkmesh) stays a rough deck plate.
        const auto evidence = [](const char* name, float walked, float area) {
            kotor::SurfaceEvidence e;
            e.name = name;
            e.roomGeometry = true;
            e.walkVotes = {{10u, walked}};
            e.roomArea = area;
            return kotor::classifySurface(e);
        };
        const kotor::SurfaceMaterial trim = evidence("lhr_trim01", 2.0f, 20.0f);
        const kotor::SurfaceMaterial deck = evidence("lhr_flr02", 18.0f, 20.0f);
        expect(trim.surface == SurfaceClass::Metal && trim.metalness == 0.0f,
               "surfaces: walkmesh-voted wall texture without an env map is painted");
        expect(deck.surface == SurfaceClass::Metal && deck.metalness == 1.0f && deck.roughness >= 0.55f,
               "surfaces: metal floor without an env map is a rough deck plate");
        expect(classify("lhr_pipe01", "", {}, true).metalness == 0.0f && classify("plc_comppnl", "", {}, false).metalness == 0.0f,
               "surfaces: name-inferred metal without an env map is painted");
        expect(classify("c_drdprot02", "", {}, false).metalness == 1.0f, "surfaces: droids keep their metal");
        expect(classify("lhr_dor01", "", {}, false).metalness == 0.0f, "surfaces: a door metal by its name is painted");
        const kotor::SurfaceMaterial sand = classify("lun_sand04", "envmaptexture CM_unwbeach\r\n", {{1u, 10.0f}});
        expect(sand.surface == SurfaceClass::Stone && sand.roughness >= 0.8f, "surfaces: env-mapped sand stays rough");
        const kotor::SurfaceMaterial speeder = classify("plc_spdra01", "envmaptexture mycube\r\n", {}, false);
        expect(speeder.roughness >= 0.6f && speeder.metalness == 0.0f && speeder.reflectsEnv,
               "surfaces: an env map with no other evidence is rough, not polished");
        expect(classify("v_dshanty01", "bumpyshinytexture CM_tat\r\n").roughness >= 0.6f,
               "surfaces: Tatooine plaster under cm_tat is rough");
        expect(classify("plc_spdrwin01", "envmaptexture mycube\r\n", {}, false).surface == SurfaceClass::Glass,
               "surfaces: a speeder windscreen is glass");
    }
    expect(classify("lhr_wall01", "", {}, false, SurfaceClass::Metal).surface == SurfaceClass::Unknown,
           "surfaces: entities do not take the area class");
    // Entity textures by KotOR's model names; twilek_m01 keeps its cm_specmap sheen as skin.
    expect(classify("pmhc01", "", {}, false).surface == SurfaceClass::Skin
               && classify("pmbi01", "", {}, false).surface == SurfaceClass::Fabric
               && classify("n_dorakh", "", {}, false).surface == SurfaceClass::Skin
               && classify("n_commm02", "", {}, false).surface == SurfaceClass::Fabric
               && classify("c_drdprot02", "", {}, false).surface == SurfaceClass::Metal,
           "surfaces: creature heads skin, bodies fabric, droids metal");
    const kotor::SurfaceMaterial twilek = classify("twilek_m01", "envmaptexture CM_specmap\r\n", {}, false);
    expect(twilek.surface == SurfaceClass::Skin && twilek.reflectsEnv, "surfaces: cm_specmap head is skin");
    const kotor::SurfaceMaterial plank = classify("lka_wall01", "envmaptexture CM_kashyyyk\r\n", {{5u, 10.0f}});
    expect(plank.surface == SurfaceClass::Wood && plank.roughness >= 0.8f && plank.reflectsEnv,
           "surfaces: env-mapped wood walkway stays rough wood");
    expect(classify("pfhc01", "envmaptexture CM_specmap\r\n", {}, false).roughness >= 0.6f,
           "surfaces: env-mapped head (hair) stays matte skin");
    const kotor::SurfaceMaterial suit = classify("pfbd01", "envmaptexture cm_baremetal\t\r\n", {}, false);
    expect(suit.surface == SurfaceClass::Metal && suit.roughness >= 0.5f, "surfaces: a body under cm_baremetal has worn plates, not chrome");
    expect(classify("lda_grass01", "envmaptexture CM_dantne\r\n", {{3u, 10.0f}}).surface == SurfaceClass::Foliage,
           "surfaces: env-mapped grass over a grass walkmesh stays foliage");
    // lda_bark04 stands on grass: the name wins over the walkmesh under it.
    expect(classify("lda_bark04", "", {{3u, 20.0f}}).surface == SurfaceClass::Wood, "surfaces: bark over grass is wood");
    expect(kotor::surfacematClass(10u) == SurfaceClass::Metal && kotor::surfacematClass(7u) == SurfaceClass::Unknown
               && kotor::surfacematClass(6u) == SurfaceClass::Water,
           "surfaces: surfacemat.2da rows");

    kotor::SurfaceOverrides overrides;
    std::string error;
    expect(kotor::parseSurfaceOverrides(
               R"({"_comment": "x", "textures": {"LHR_Wall01": {"class": "metal", "roughness": 0.4, "reflects_env": true},
                   "lda_trim03": {"f0": 0.06}}})",
               overrides, error)
               && overrides.size() == 2u && overrides.count("lhr_wall01") == 1u,
           "surfaces: override JSON parses");
    kotor::SurfaceMaterial wall = classify("lhr_wall01", "");
    kotor::applySurfaceOverride(overrides["lhr_wall01"], wall);
    expect(wall.surface == SurfaceClass::Metal && wall.roughness == 0.4f && wall.metalness == 1.0f && wall.reflectsEnv
               && wall.source == kotor::SurfaceSource::Override,
           "surfaces: override sets class and fields");
    kotor::SurfaceOverrides bad;
    expect(!kotor::parseSurfaceOverrides(R"({"textures": {"x": {"class": "plastic"}}})", bad, error)
               && !kotor::parseSurfaceOverrides(R"({"textures": {"x": {"roughness": 1})", bad, error),
           "surfaces: bad override JSON is refused");
    expect(sizeof(kotor::GpuSurfaceMaterial) == 32u, "surfaces: GPU record is 32 bytes");

    // Remaster emission. end_m01aa's tube panels (lhr_lit01) are lightmapped: their vertices carry no
    // self-illumination (retail 00473af6), the MDL's colour (1, 1, 1) is still the evidence.
    const auto emitter = [](const char* name, float authored, bool noFog = false) {
        kotor::SurfaceEvidence e;
        e.name = name;
        e.roomGeometry = true;
        e.lightmapped = true;
        e.authoredSelfIllum = authored;
        e.noFog = noFog;
        e.areaClass = SurfaceClass::Metal;
        return kotor::classifySurface(e);
    };
    const kotor::SurfaceMaterial tubes = emitter("lhr_lit01", 1.0f);
    expect(tubes.surface == SurfaceClass::Emissive && tubes.emissiveStrength == kotor::kEmissiveLightStrength
               && tubes.emissiveThreshold > 0.6f && (tubes.flags & kotor::kSurfaceEmitChroma) == 0u,
           "surfaces: lightmapped tube panel with MDL self-illumination emits");
    const kotor::SurfaceMaterial monitor = emitter("lhr_panl02", 1.0f);
    expect(monitor.surface == SurfaceClass::Metal && monitor.emissiveStrength == kotor::kEmissiveScreenStrength
               && (monitor.flags & kotor::kSurfaceEmitChroma) != 0u,
           "surfaces: self-illuminated computer panel is a screen (saturated texels glow)");
    expect(emitter("lma_msign01", 1.0f).emissiveStrength == kotor::kEmissiveSignStrength, "surfaces: sign emits");
    expect(emitter("lhr_wall07", 1.0f).emissiveStrength == 0.0f && emitter("lhr_lit01", 0.2f).emissiveStrength == 0.0f,
           "surfaces: white self-illumination alone, or a dim light, does not emit");
    expect(emitter("lhr_lit01", 1.0f, true).emissiveStrength == 0.0f, "surfaces: the sky dome never emits");
    const kotor::GpuSurfaceMaterial tubeGpu = kotor::toGpu(tubes);
    const std::array<float, 2> unpacked = kotor::unpackEmission(tubeGpu.emission);
    expect(unpacked[0] == kotor::kEmissiveLightStrength && std::fabs(unpacked[1] - tubes.emissiveThreshold) < 1e-3f
               && kotor::toGpu(emitter("lhr_wall07", 1.0f)).emission == 0u,
           "surfaces: emission packs as two halves");
    kotor::SurfaceOverrides glow;
    expect(kotor::parseSurfaceOverrides(
               R"({"textures": {"lts_nums": {"class": "emissive", "emissive_strength": 5, "emissive_threshold": 0.4},
                   "lhr_panl01": {"emissive_strength": 0}}})",
               glow, error),
           "surfaces: emission override parses");
    kotor::SurfaceMaterial nums = classify("lts_nums", "");
    kotor::applySurfaceOverride(glow["lts_nums"], nums);
    kotor::SurfaceMaterial console = emitter("lhr_panl01", 1.0f);
    kotor::applySurfaceOverride(glow["lhr_panl01"], console);
    expect(nums.surface == SurfaceClass::Emissive && nums.emissiveStrength == 5.0f && nums.emissiveThreshold == 0.4f
               && console.emissiveStrength == 0.0f && kotor::toGpu(console).emission == 0u,
           "surfaces: override sets and clears emission");
}

// Remaster saber light (render/SaberLights.h): points spread along the blade's long axis, in its colour, none
// for a folded blade; the colour comes from the coloured texels, else from the texture's name.
void testSaberLights()
{
    std::vector<ke::kotor::Vec3> blade;
    for (int i = 0; i <= 10; ++i) {
        const float t = static_cast<float>(i) * 0.1f;
        blade.push_back({1.0f + 0.01f * static_cast<float>(i % 2), 2.0f, 1.0f + t});
        blade.push_back({1.02f, 2.01f, 1.0f + t});
    }
    std::vector<ke::SaberBladeLight> lights;
    ke::saberPointsAlong(blade, {0.2f, 0.5f, 1.0f}, 1.0f, 0.0f, 0.0f, lights);
    expect(lights.size() >= 3u && lights.size() <= static_cast<std::size_t>(ke::kSaberLightMaxPoints),
           "saber light: a 1 m blade gets several points");
    bool along = !lights.empty();
    float lowest = 10.0f;
    float highest = -10.0f;
    for (const ke::SaberBladeLight& light : lights) {
        along = along && std::fabs(light.position.x - 1.01f) < 0.05f && std::fabs(light.position.y - 2.0f) < 0.05f
            && light.colour.z > light.colour.x && light.radius == ke::kSaberLightRadius;
        lowest = std::min(lowest, light.position.z);
        highest = std::max(highest, light.position.z);
    }
    expect(along, "saber light: points on the blade's axis, in its colour");
    expect(lowest < 1.3f && highest > 1.7f, "saber light: points span the blade");
    std::vector<ke::SaberBladeLight> folded;
    ke::saberPointsAlong(std::vector<ke::kotor::Vec3>(6, ke::kotor::Vec3{1.0f, 1.0f, 1.0f}), {1.0f, 0.0f, 0.0f}, 1.0f, 0.0f,
                         0.0f, folded);
    expect(folded.empty(), "saber light: a folded blade gives no light");
    std::vector<ke::SaberBladeLight> off;
    ke::saberPointsAlong(blade, {1.0f, 0.0f, 0.0f}, 0.0f, 0.0f, 0.0f, off);
    expect(off.empty(), "saber light: a powered-down blade gives no light");

    ke::kotor::Texture green;
    green.name = "w_lsabregren01";
    green.image.width = 2;
    green.image.height = 1;
    green.image.rgba = {255, 255, 255, 255, 40, 220, 30, 255}; // a white core texel and a green rim texel
    const ke::kotor::Vec3 colour = ke::saberBladeColour(green);
    expect(colour.y == 1.0f && colour.x < 0.5f && colour.z < 0.5f, "saber light: colour from the coloured texels");
    ke::kotor::Texture named;
    named.name = "w_lsabrered01";
    const ke::kotor::Vec3 red = ke::saberBladeColour(named);
    expect(red.x == 1.0f && red.y < 0.5f, "saber light: colour by name without texels");
}

// Lane perf: view culling keeps everything that could reach the view, and the ray quality settings.
void testPerf()
{
    // A 60 degree view from the origin along +x (GL-style matrix, column major, y up = z world is not needed here).
    const float f = 1.0f / std::tan(30.0f * 3.14159265f / 180.0f);
    // View: x forward -> -z eye, y left -> -x eye... use eye axes: right = -y, up = z, back = -x.
    const float view[16] = {0.0f, 0.0f, -1.0f, 0.0f, -1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f};
    const float n = 0.1f;
    const float fa = 100.0f;
    const float proj[16] = {f, 0.0f, 0.0f, 0.0f, 0.0f, f, 0.0f, 0.0f, 0.0f, 0.0f, (fa + n) / (n - fa), -1.0f,
                            0.0f, 0.0f, 2.0f * fa * n / (n - fa), 0.0f};
    float vp[16];
    for (int c = 0; c < 4; ++c) {
        for (int r = 0; r < 4; ++r) {
            float sum = 0.0f;
            for (int k = 0; k < 4; ++k) {
                sum += proj[k * 4 + r] * view[c * 4 + k];
            }
            vp[c * 4 + r] = sum;
        }
    }
    const ke::CullFrustum frustum(vp);
    expect(frustum.active(), "culling: frustum from a view-projection");
    const auto box = [](float x, float y, float z, float h) {
        ke::CullBox b;
        b.add({x - h, y - h, z - h});
        b.add({x + h, y + h, z + h});
        return b;
    };
    expect(frustum.visible(box(10.0f, 0.0f, 0.0f, 0.5f), nullptr), "culling: a box ahead is kept");
    expect(!frustum.visible(box(-10.0f, 0.0f, 0.0f, 0.5f), nullptr), "culling: a box behind the eye is dropped");
    expect(!frustum.visible(box(10.0f, 30.0f, 0.0f, 0.5f), nullptr), "culling: a box far to the side is dropped");
    expect(frustum.visible(box(10.0f, 6.0f, 0.0f, 0.5f), nullptr), "culling: a box across the edge is kept");
    expect(frustum.visible(box(500.0f, 0.0f, 0.0f, 0.5f), nullptr), "culling: past the far plane is kept (no depth test)");
    expect(frustum.visible(box(0.0f, 0.0f, 0.0f, 0.05f), nullptr), "culling: a box around the eye is kept");
    const float turned[16] = {-1.0f, 0.0f, 0.0f, 0.0f, 0.0f, -1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f};
    expect(frustum.visible(box(-10.0f, 0.0f, 0.0f, 0.5f), turned), "culling: the model matrix places the box");
    expect(ke::CullFrustum{}.visible(box(-10.0f, 0.0f, 0.0f, 0.5f), nullptr), "culling: no frustum culls nothing");
    expect(frustum.visible(ke::CullBox{}, nullptr), "culling: an invalid box is never culled");

    ke::RemasterSettings settings;
    expect(settings.culling && settings.rayTracing.quality == -1, "perf: culling on and ray quality auto by default");
    expect(ke::applyRemasterArg("--remaster-no-culling", "", settings) && !settings.culling, "--remaster-no-culling");
    expect(ke::applyRemasterArg("--rt-quality", "high", settings) && settings.rayTracing.quality == 2, "--rt-quality high");
    expect(!ke::applyRemasterArg("--rt-quality", "max", settings), "--rt-quality refuses an unknown level");
    expect(settings.rayTracing.giPool == -1, "GI pooling defaults to auto");
    expect(ke::applyRemasterArg("--rt-gi-pool", "off", settings) && settings.rayTracing.giPool == 0, "--rt-gi-pool off");
    expect(ke::applyRemasterArg("--rt-gi-pool", "on", settings) && settings.rayTracing.giPool == 1, "--rt-gi-pool on");
    expect(!ke::applyRemasterArg("--rt-gi-pool", "maybe", settings), "--rt-gi-pool refuses an unknown mode");
    expect(ke::applyRemasterArg("--rt-budget-ms", "8.3", settings) && std::abs(settings.rayTracing.budgetMs - 8.3f) < 1e-4f,
           "--rt-budget-ms");
}

void testParticleVfx()
{
    using ke::kotor::BlendMode;
    using ke::kotor::ParticleKind;
    expect(ke::kotor::particleLook("fxpa_smoke01", BlendMode::Alpha).kind == ParticleKind::Smoke
               && ke::kotor::particleLook("fxpa_smoke01", BlendMode::Alpha).lit,
           "vfx: blended smoke is lit smoke");
    expect(ke::kotor::particleLook("FX_Fire01", BlendMode::Additive).kind == ParticleKind::Fire
               && ke::kotor::particleLook("FX_Fire01", BlendMode::Additive).emissive,
           "vfx: additive fire is emissive fire, any case");
    expect(ke::kotor::particleLook("fxpa_spark", BlendMode::Additive).kind == ParticleKind::Spark,
           "vfx: sparks");
    expect(ke::kotor::particleLook("fx_forcepush", BlendMode::Additive).kind == ParticleKind::Glow,
           "vfx: other additive sprites glow");
    expect(ke::kotor::emitterBlend("Normal") == BlendMode::Alpha && ke::kotor::emitterBlend("Lighten") == BlendMode::Additive,
           "vfx: emitter blend names as the batch takes them");

    std::string error;
    ke::kotor::SceneLight file;
    expect(ke::kotor::parseSceneLight(R"({"heat_haze": {"strength": 1.5, "height": 3, "distance": 80, "speed": 0.8,
        "sources": [{"position": [1, 2, 3], "radius": 2}]},
        "particles": {"soft": 0.5, "lit": 0.8, "emissive": 2, "light_radius": 5,
        "ambient": [{"type": "embers"}, {"type": "fireflies", "density": 2, "colour": [0.7, 1, 0.3], "height": [0.2, 2],
                     "night": 0.6}]}})", file, error),
           "vfx: heat_haze and particles parse");
    expect(file.heatHaze && file.heatHaze->strength == 1.5f && file.heatHaze->height == 3.0f
               && file.heatHaze->distance == 80.0f && file.heatHaze->sources.size() == 1u
               && file.heatHaze->sources[0].radius == 2.0f && file.heatHaze->enabled,
           "vfx: heat_haze values");
    expect(file.particles && file.particles->soft == 0.5f && file.particles->emissive == 2.0f
               && file.particles->ambient.size() == 2u && file.particles->ambient[1].heightMax == 2.0f
               && file.particles->ambient[1].night == 0.6f && file.particles->lights,
           "vfx: particles values");
    ke::kotor::SceneLight refused;
    expect(!ke::kotor::parseSceneLight(R"({"heat_haze": {"strenght": 1}})", refused, error), "vfx: unknown key refused");
    expect(!ke::kotor::parseSceneLight(R"({"heat_haze": {"sources": [{"radius": 1}]}})", refused, error),
           "vfx: a source needs a position");
    ke::kotor::SceneLight none;
    expect(ke::kotor::parseSceneLight(R"({"exposure": 0.5})", none, error) && !none.heatHaze && !none.particles,
           "vfx: off without the blocks");

    ke::kotor::Scene scene;
    ke::kotor::Texture fire;
    fire.name = "fx_fire01";
    ke::kotor::Texture smoke;
    smoke.name = "fxpa_smoke01";
    scene.textures = {fire, smoke};
    ke::kotor::EmitterInstance flames;
    flames.header.blend = "Lighten";
    flames.texture = 0;
    ke::kotor::EmitterInstance cloud;
    cloud.header.blend = "Normal";
    cloud.texture = 1;
    for (int i = 0; i < 12; ++i) {
        ke::kotor::Particle p;
        p.position = {10.0f + 0.05f * static_cast<float>(i), 5.0f, 1.0f + 0.1f * static_cast<float>(i)};
        flames.particles.push_back(p);
        p.position = {20.0f + 0.3f * static_cast<float>(i), 5.0f, 2.0f + 0.2f * static_cast<float>(i)};
        cloud.particles.push_back(p);
    }
    scene.emitters = {flames, cloud};
    expect(ke::kotor::gatherParticleVfx(scene, {}).lights.empty(), "vfx: nothing without a scene file");
    auto light = std::make_shared<ke::kotor::SceneLight>(file);
    scene.sceneLight = light;
    const ke::kotor::ParticleVfxFrame frame = ke::kotor::gatherParticleVfx(scene, {});
    expect(frame.lights.size() == 1u && frame.lights[0].colour.x > frame.lights[0].colour.z
               && std::fabs(frame.lights[0].position.x - 10.3f) < 0.2f,
           "vfx: the fire gives one warm light at its flames");
    expect(frame.heat.size() == 2u, "vfx: the file's heat source and the fire's");
    expect(frame.volumes.size() == 1u && std::fabs(frame.volumes[0].centre.x - 21.65f) < 0.2f
               && frame.volumes[0].density > 0.0f,
           "vfx: the smoke cloud adds density to the haze");

    // Spark streaks: a camera-facing spark quad moving across the view becomes a streak trailing behind it.
    ke::kotor::Texture spark;
    spark.name = "fxpa_spark";
    scene.textures.push_back(spark);
    scene.particleMesh = {};
    ke::kotor::TextureBatch sparks;
    sparks.texture = 2;
    sparks.blend = BlendMode::Additive;
    sparks.writeDepth = false;
    const ke::kotor::Vec3 at{0.0f, 10.0f, 0.0f}; // eye at the origin looking +Y, sprite 0.1 m across (x right, z up)
    const ke::kotor::Vec3 square[4] = {{-0.05f, 10.0f, -0.05f}, {0.05f, 10.0f, -0.05f}, {0.05f, 10.0f, 0.05f},
                                       {-0.05f, 10.0f, 0.05f}};
    const float sign[4][2] = {{-1.0f, -1.0f}, {1.0f, -1.0f}, {1.0f, 1.0f}, {-1.0f, 1.0f}};
    for (const int index : {0, 1, 2, 0, 2, 3}) {
        ke::kotor::SceneVertex vertex;
        vertex.position = square[index];
        vertex.normal = {sign[index][0], sign[index][1], 1.0f};
        vertex.alpha = 1.0f;
        scene.particleMesh.vertices.push_back(vertex);
        scene.particleMesh.velocities.push_back({6.0f, 0.0f, 0.0f}); // 6 m/s to the right
    }
    sparks.indexCount = 6;
    scene.particleMesh.batches.push_back(sparks);
    ke::kotor::stretchSparks(scene, {});
    float minX = 1e9f;
    float maxX = -1e9f;
    for (const ke::kotor::SceneVertex& vertex : scene.particleMesh.vertices) {
        minX = std::min(minX, vertex.position.x);
        maxX = std::max(maxX, vertex.position.x);
    }
    expect(std::fabs(maxX - at.x - 0.05f) < 1e-3f && std::fabs(minX - (0.05f - 6.0f / 30.0f)) < 1e-3f
               && scene.particleMesh.vertices[0].alpha < 1.0f && scene.particleMesh.vertices[0].alpha >= 0.35f,
           "vfx: a spark quad along its motion grows to the path of 1/30 s, back from the particle, dimmer per pixel");
    // Spores parse; lamp flicker: steady without the key, a gentle deterministic waver around full with it.
    ke::kotor::SceneLight spores;
    expect(ke::kotor::parseSceneLight(R"({"particles": {"ambient": [{"type": "spores", "density": 0.5}]},
        "lights": [{"position": [0, 0, 2], "on_at_night": true, "flicker": 0.3, "flicker_speed": 1.5}]})", spores, error)
               && spores.particles && spores.particles->ambient.size() == 1u
               && spores.particles->ambient[0].type == ke::kotor::AmbientEffect::Type::Spores
               && spores.lights.size() == 1u && spores.lights[0].flicker == 0.3f && spores.lights[0].flickerSpeed == 1.5f,
           "vfx: spores and lamp flicker parse");
    ke::kotor::SceneLight::Light lamp = spores.lights[0];
    expect(ke::kotor::lampSwitches(lamp), "vfx: a flickering lamp counts as switching");
    float low = 9.0f;
    float high = 0.0f;
    float sum = 0.0f;
    for (int i = 0; i < 600; ++i) {
        const float f = ke::kotor::lampFlicker(lamp, 0, static_cast<float>(i) / 60.0f);
        low = std::min(low, f);
        high = std::max(high, f);
        sum += f;
    }
    expect(low > 0.75f && high < 1.25f && high - low > 0.08f && std::fabs(sum / 600.0f - 1.0f) < 0.06f
               && ke::kotor::lampFlicker(lamp, 0, 1.25f) == ke::kotor::lampFlicker(lamp, 0, 1.25f),
           "vfx: flicker wavers within +-flicker/2 around full, the same every run");
    lamp.flicker = 0.0f;
    expect(ke::kotor::lampFlicker(lamp, 0, 3.0f) == 1.0f, "vfx: no flicker key, a steady lamp");
    // The flicker reaches the scene's light list (the haze, the binder, the ray tracer) once a frame.
    ke::kotor::SceneLight night;
    expect(ke::kotor::parseSceneLight(R"({"time_of_day": {"hours": 23, "latitude": 20},
        "lights": [{"position": [0, 0, 2], "colour": [1, 0.7, 0.4], "on_at_night": true, "flicker": 0.5}]})", night,
                                      error),
           "vfx: night lamp file parses");
    ke::kotor::Scene lit;
    ke::kotor::applySceneLight(std::make_shared<ke::kotor::SceneLight>(night), lit);
    float lo = 9.0f;
    float hi = 0.0f;
    for (int i = 0; i < 30; ++i) {
        lit.clock = static_cast<float>(i) * 0.13f;
        ke::kotor::updateLampFlicker(lit);
        const float x = lit.lights.empty() ? 0.0f : lit.lights.back().colour.x;
        lo = std::min(lo, x);
        hi = std::max(hi, x);
    }
    expect(!lit.lights.empty() && hi > 0.0f && hi - lo > 0.05f * hi, "vfx: a flickering lamp's scene light wavers");
    // Retail bugs: tagged as fireflies; a scene with them gets firefly-only particle defaults without a file block.
    ke::kotor::Scene bugs;
    ke::kotor::EmitterInstance bug;
    bug.node = "Bugs09";
    ke::kotor::EmitterInstance smoke16;
    smoke16.node = "smoke16";
    expect(ke::kotor::isRetailFireflyEmitter(bug) && !ke::kotor::isRetailFireflyEmitter(smoke16),
           "vfx: bug emitters are fireflies, others are not");
    expect(ke::kotor::particleVfxForDraw(bugs) == nullptr, "vfx: nothing to restyle without fireflies or a block");
    bugs.emitters = {smoke16, bug};
    const ke::kotor::ParticleVfxSettings* defaults = ke::kotor::particleVfxForDraw(bugs);
    expect(defaults != nullptr && defaults->firefliesOnly && ke::kotor::sceneParticleVfx(bugs) == nullptr,
           "vfx: retail fireflies alone get firefly-only defaults");
    expect(ke::kotor::isWaterSprayTexture("LMA_Waves02") && ke::kotor::isWaterSprayTexture("fx_splash01")
               && !ke::kotor::isWaterSprayTexture("fx_smoke01") && !ke::kotor::isWaterSprayTexture("fx_flare03"),
           "vfx: water spray textures by name");
    ke::kotor::Scene sprayScene;
    ke::kotor::Texture sprayTexture;
    sprayTexture.name = "lma_waves02";
    sprayScene.textures.push_back(sprayTexture);
    ke::kotor::EmitterInstance spray;
    spray.node = "waterfall01";
    spray.texture = 0;
    sprayScene.emitters.push_back(spray);
    expect(ke::kotor::particleVfxForDraw(sprayScene) != nullptr && ke::kotor::particleVfxForDraw(sprayScene)->firefliesOnly,
           "vfx: retail water spray gets the restyle-only defaults");

    // Retail's bug sprites are not drawn; each bug emitter anchors a swarm of birthrate x lifeExp x firefly_density
    // fireflies of ours, slow (well under a metre a second), near it, flashing with long dark gaps.
    ke::kotor::SceneLight thick;
    expect(ke::kotor::parseSceneLight(R"({"particles": {"enabled": false, "firefly_density": 2, "moths": 3}})", thick,
                                      error)
               && ke::kotor::sceneParticleVfx(bugs) == nullptr,
           "vfx: firefly_density and moths parse with the block off");
    bugs.sceneLight = std::make_shared<ke::kotor::SceneLight>(thick);
    expect(ke::kotor::fireflyDensity(bugs) == 2.0f && ke::kotor::mothsPerLamp(bugs) == 3.0f
               && ke::kotor::particleVfxForDraw(bugs)->firefliesOnly,
           "vfx: firefly_density read, still only the fireflies restyled");
    bugs.emitters[1].previousValid = true;
    bugs.emitters[1].previousPosition = {10.0f, 0.0f, 1.0f};
    const auto swarmAt = [&](float clock) {
        bugs.clock = clock;
        bugs.particleMesh = {};
        ke::kotor::ParticleMesh& mesh = bugs.particleMesh;
        for (int i = 0; i < 6; ++i) {
            ke::kotor::SceneVertex vertex;
            vertex.position = {10.0f, 0.0f, 1.0f};
            mesh.vertices.push_back(vertex);
        }
        ke::kotor::TextureBatch retail;
        retail.vfxKind = ke::kotor::kVfxRetailFirefly;
        retail.indexCount = 6;
        mesh.batches.push_back(retail);
        ke::kotor::shapeRetailFireflies(bugs, {0.0f, 0.0f, 1.0f}, {1.0f, 0.0f, 0.0f}, {0.0f, 0.0f, 1.0f}, 60.0f);
        return mesh;
    };
    std::size_t most = 0;
    std::size_t least = 1000;
    float fastest = 0.0f;
    float farthest = 0.0f;
    bool retailHidden = true;
    for (int step = 0; step < 300; ++step) {
        const ke::kotor::ParticleMesh mesh = swarmAt(static_cast<float>(step) * 0.1f);
        retailHidden = retailHidden && mesh.batches[0].indexCount == 0u;
        const std::size_t live = mesh.batches.size() > 1 ? mesh.batches[1].indexCount / 6u : 0u;
        most = std::max(most, live);
        least = std::min(least, live);
        for (std::size_t v = 6; v < mesh.vertices.size(); v += 6) {
            fastest = std::max(fastest, ke::kotor::length(mesh.velocities[v]));
            const ke::kotor::Vec3 centre = (mesh.vertices[v].position + mesh.vertices[v + 2].position) * 0.5f;
            farthest = std::max(farthest, ke::kotor::length(centre - bugs.emitters[1].previousPosition));
        }
    }
    // 2 x 3 x 2 = 12 in the swarm (the test emitter has no controllers: retail's defaults); never all lit at once.
    expect(retailHidden && most >= 3u && most < 12u && least < most, "vfx: retail bugs hidden, the swarm flashes in turn");
    expect(fastest > 0.1f && fastest < 1.2f, "vfx: fireflies wander slowly");
    expect(farthest > 1.0f && farthest < 6.5f, "vfx: fireflies stay near their emitter");
    const ke::kotor::ParticleMesh a = swarmAt(12.3f);
    const ke::kotor::ParticleMesh b = swarmAt(12.3f);
    expect(a.vertices.size() == b.vertices.size()
               && (a.vertices.size() <= 6u || a.vertices[6].position.x == b.vertices[6].position.x),
           "vfx: the swarm is a function of scene time");
}

// Lane holo (kotor/SciFi.h): the "scifi" block of a scene light file and which texture is which energy surface.
void testSciFi()
{
    using ke::kotor::EnergyKind;
    std::string error;
    ke::kotor::SceneLight none;
    expect(ke::kotor::parseSceneLight("{}", none, error) && !none.scifi.enabled, "scifi: off without a block");
    ke::kotor::SceneLight light;
    const char* json = R"({"scifi": {"sabers": {"core": 1.5, "trail": 0}, "holograms": {"jitter": 0.5},
        "force_fields": false, "screens": {"grid": 0.8}, "textures": {"LHR_Map01": "hologram", "lts_screen": "none"}}})";
    expect(ke::kotor::parseSceneLight(json, light, error), "scifi: a full block parses");
    const ke::kotor::SciFiSettings& sf = light.scifi;
    expect(sf.enabled && sf.saber.on && sf.saber.core == 1.5f && sf.saber.trail == 0.0f && sf.hologram.jitter == 0.5f
               && !sf.forceField.on && sf.screen.grid == 0.8f && sf.textures.size() == 2u
               && sf.textures[0].first == "lhr_map01" && sf.textures[0].second == EnergyKind::Hologram,
           "scifi: the block's values");
    ke::kotor::SceneLight bad;
    expect(!ke::kotor::parseSceneLight(R"({"scifi": {"textures": {"x": "plasma"}}})", bad, error),
           "scifi: an unknown kind is refused");
    expect(!ke::kotor::parseSceneLight(R"({"scifi": {"sabers": {"core": 20}}})", bad, error),
           "scifi: an out-of-range knob is refused");
    ke::kotor::SceneLight off;
    expect(ke::kotor::parseSceneLight(R"({"scifi": {"enabled": false}})", off, error) && !off.scifi.enabled,
           "scifi: enabled false turns the block off");

    // The retail rules.
    expect(ke::kotor::energyKindOf("w_lsabreblue01", "w_lghtsbr_001", true, false) == EnergyKind::Saber, "scifi: blade");
    expect(ke::kotor::energyKindOf("c_holovandar", "c_holovandar", true, false) == EnergyKind::Hologram, "scifi: hologram");
    expect(ke::kotor::energyKindOf("plc_starmap14", "plc_starmap", true, false) == EnergyKind::Hologram,
           "scifi: the Star Map's projection");
    expect(ke::kotor::energyKindOf("door_field", "dor_lsi06", true, false) == EnergyKind::ForceField, "scifi: field door");
    expect(ke::kotor::energyKindOf("plc_frcdist02", "plc_fccage", true, false) == EnergyKind::ForceField,
           "scifi: force cage");
    expect(ke::kotor::energyKindOf("fx_flare08", "", true, false) == EnergyKind::None, "scifi: a flare is no energy surface");
    expect(ke::kotor::energyKindOf("w_lsabreblue01", "", false, false) == EnergyKind::None,
           "scifi: an opaque blade texture is not a blade");
    expect(ke::kotor::energyKindOf("lts_screen01", "", false, false) == EnergyKind::Screen, "scifi: screen by name");
    expect(ke::kotor::energyKindOf("lhr_panl02", "", false, true) == EnergyKind::Screen,
           "scifi: screen by lane/emissive's flag");

    ke::kotor::Scene scene;
    for (const char* name : {"w_lsabrered01", "lts_screen01", "lhr_map01", "door_field", "lhr_wall01"}) {
        ke::kotor::Texture texture;
        texture.name = name;
        scene.textures.push_back(texture);
    }
    for (std::uint32_t t = 0; t < 5u; ++t) {
        ke::kotor::TextureBatch batch;
        batch.texture = t;
        batch.blend = t == 1u || t == 4u ? ke::kotor::BlendMode::Opaque : ke::kotor::BlendMode::Additive;
        scene.batches.push_back(batch);
    }
    const std::vector<EnergyKind> kinds = ke::kotor::classifySceneEnergy(scene, sf, {});
    expect(kinds.size() == 5u && kinds[0] == EnergyKind::Saber && kinds[1] == EnergyKind::Screen
               && kinds[2] == EnergyKind::Hologram && kinds[3] == EnergyKind::None && kinds[4] == EnergyKind::None,
           "scifi: scene kinds (listed hologram, force fields off)");
    const std::vector<EnergyKind> offKinds = ke::kotor::classifySceneEnergy(scene, none.scifi, {});
    expect(std::all_of(offKinds.begin(), offKinds.end(), [](EnergyKind k) { return k == EnergyKind::None; }),
           "scifi: nothing without the block");

    // The blade's core and its light share one flicker.
    expect(ke::saberFlicker(1.25f, 3.0f, 1.0f) != 1.0f && ke::saberFlicker(1.25f, 3.0f, 0.0f) == 1.0f
               && std::fabs(ke::saberFlicker(1.25f, 3.0f, 2.0f) - 1.0f - 2.0f * (ke::saberFlicker(1.25f, 3.0f) - 1.0f)) < 1e-5f,
           "scifi: saber flicker depth");
}

// Lane water (kotor/Water.h): the file's block, the hidden textures and the bodies built from the hidden water.
void testWater()
{
    ke::kotor::SceneLight file;
    std::string error;
    const char* json = R"({
        "water": {"hide": ["lun_waves", "fx_surf*"], "wave_height": 0.2, "wind_direction": 90,
                  "bodies": [{"height": 3, "infinite": true, "waves": 0.5}], "shallow_colour": [0.2, 0.9, 0.8],
                  "turbidity": 1.2, "swash": 0.1, "wet_sand": 0.3, "keep": ["lma_waterfall"], "calm_area": 800,
                  "shore_jitter": 0.04}
    })";
    expect(ke::kotor::parseSceneLight(json, file, error), "water: a file with a water block parses");
    expect(file.water && file.water->hide.size() == 2 && std::fabs(file.water->waveHeight - 0.2f) < 1e-6f
               && file.water->bodies.size() == 1 && file.water->bodies[0].infinite && file.water->bodies[0].height == 3.0f
               && file.water->turbidity == 1.2f && file.water->swash == 0.1f && file.water->keep.size() == 1
               && file.water->bodies[0].waves == 0.5f && file.water->calmArea == 800.0f && file.water->shoreJitter == 0.04f,
           "water: keys read");
    ke::kotor::SceneLight refused;
    expect(!ke::kotor::parseSceneLight(R"({"water": {"bodies": [{"height": 1, "min": [0, 0], "max": [0, 5]}]}})", refused,
                                       error),
           "water: an empty rectangle is refused");
    expect(!ke::kotor::parseSceneLight(R"({"water": {"waves": 3}})", refused, error), "water: an unknown key is refused");
    expect(ke::kotor::waterNameMatches("FX_SURF02", "fx_surf*") && !ke::kotor::waterNameMatches("fx_sur", "fx_surf*")
               && ke::kotor::waterNameMatches("lun_waves", "LUN_WAVES") && !ke::kotor::waterNameMatches("lun_waves2", "lun_waves"),
           "water: hide patterns (case, prefix)");

    // A scene: a flat water square at z 2 (Water class), a surf texture, and sand.
    ke::kotor::Scene scene;
    for (const char* name : {"lun_water01", "lun_waves", "lun_sand01"}) {
        ke::kotor::Texture texture;
        texture.name = name;
        scene.textures.push_back(texture);
    }
    const auto quad = [&](float x0, float y0, float x1, float y1, float z, std::uint32_t texture) {
        const std::uint32_t base = static_cast<std::uint32_t>(scene.vertices.size());
        for (const auto& [x, y] : {std::pair{x0, y0}, std::pair{x1, y0}, std::pair{x1, y1}, std::pair{x0, y1}}) {
            ke::kotor::SceneVertex v;
            v.position = {x, y, z};
            scene.vertices.push_back(v);
        }
        ke::kotor::TextureBatch batch;
        batch.texture = texture;
        batch.firstIndex = static_cast<std::uint32_t>(scene.indices.size());
        batch.indexCount = 6;
        for (std::uint32_t i : {0u, 1u, 2u, 0u, 2u, 3u}) {
            scene.indices.push_back(base + i);
        }
        scene.batches.push_back(batch);
    };
    quad(0.0f, 0.0f, 20.0f, 20.0f, 2.0f, 0);
    quad(5.0f, 5.0f, 6.0f, 6.0f, 2.5f, 1);
    quad(-10.0f, -10.0f, 0.0f, 0.0f, 3.0f, 2);
    std::vector<ke::kotor::SurfaceMaterial> materials(3);
    materials[0].surface = ke::kotor::SurfaceClass::Water;
    materials[2].surface = ke::kotor::SurfaceClass::Stone;
    ke::kotor::WaterSettings settings;
    settings.hide = {"lun_waves"};
    settings.margin = 2.0f;
    const ke::kotor::WaterLayout layout = ke::kotor::buildWaterLayout(scene, settings, materials);
    expect(layout.hiddenTextures == std::vector<std::uint8_t>{1u, 1u, 0u}, "water: the Water class and the named surf hidden");
    expect(layout.materialTexture == 0u, "water: the material record is the hidden Water-class texture");
    expect(layout.bodies.size() == 1 && std::fabs(layout.bodies[0].height - 2.0f) < 1e-4f && layout.bodies[0].mask == 0
               && std::fabs(layout.bodies[0].minX + 2.0f) < 1e-4f && std::fabs(layout.bodies[0].maxY - 22.0f) < 1e-4f,
           "water: one body at the water's height, its rectangle grown by the margin");
    // 20 x 20 m of water: a small sheltered body keeps area / calm_area of the waves (5000 m2 by default).
    expect(std::fabs(layout.bodies[0].waves - 400.0f / 5000.0f) < 1e-4f, "water: a small body is nearly still");
    const std::size_t n = ke::kotor::kWaterMaskSize;
    expect(layout.masks.size() == n * n && layout.masks[(n / 2) * n + n / 2] == 255u && layout.masks[0] == 255u,
           "water: the mask covers the water and grows into the margin");
    settings.hideWaterClass = false;
    settings.autoBodies = false;
    const ke::kotor::WaterLayout named = ke::kotor::buildWaterLayout(scene, settings, materials);
    expect(named.hiddenTextures == std::vector<std::uint8_t>{0u, 1u, 0u} && named.bodies.empty(),
           "water: without the class only the names hide, and no automatic bodies");

    // A Water-class fall standing at the pool's edge (manm26ac lma_waterfall): drawn, not replaced.
    ke::kotor::Texture fall;
    fall.name = "lma_waterfall";
    scene.textures.push_back(fall);
    const std::uint32_t base = static_cast<std::uint32_t>(scene.vertices.size());
    for (const ke::kotor::Vec3 p : {ke::kotor::Vec3{0.0f, 0.0f, 2.0f}, ke::kotor::Vec3{4.0f, 0.0f, 2.0f},
                                    ke::kotor::Vec3{4.0f, 0.3f, 4.0f}, ke::kotor::Vec3{0.0f, 0.3f, 4.0f}}) {
        ke::kotor::SceneVertex v;
        v.position = p;
        scene.vertices.push_back(v);
    }
    ke::kotor::TextureBatch fallBatch;
    fallBatch.texture = 3;
    fallBatch.firstIndex = static_cast<std::uint32_t>(scene.indices.size());
    fallBatch.indexCount = 6;
    for (std::uint32_t i : {0u, 1u, 2u, 0u, 2u, 3u}) {
        scene.indices.push_back(base + i);
    }
    scene.batches.push_back(fallBatch);
    materials.resize(4);
    materials[3].surface = ke::kotor::SurfaceClass::Water;
    settings.hideWaterClass = true;
    settings.autoBodies = true;
    const ke::kotor::WaterLayout falls = ke::kotor::buildWaterLayout(scene, settings, materials);
    expect(falls.hiddenTextures == std::vector<std::uint8_t>{1u, 1u, 0u, 0u} && falls.bodies.size() == 1,
           "water: a standing Water-class fall stays drawn, the flat water is still replaced");

    // Translucent washes: a flat alpha-blended layer showing what is behind it (unk_m41aa lun_sand02) is one; the
    // standing fall, an opaque floor and a cutout are not.
    for (ke::kotor::TextureBatch& batch : scene.batches) {
        batch.blend = ke::kotor::BlendMode::Alpha;
        batch.showsBehind = batch.texture == 0u || batch.texture == 2u || batch.texture == 3u;
        batch.alphaRef = batch.texture == 2u ? 0.0f : -1.0f;
    }
    // Opaque ground 20 cm under the sand layer; nothing under the water square.
    ke::kotor::Texture ground;
    ground.name = "lun_ground";
    scene.textures.push_back(ground);
    quad(-10.0f, -10.0f, 0.0f, 0.0f, 2.8f, 4);
    expect(ke::kotor::translucentWashTextures(scene) == std::vector<std::uint8_t>{0u, 0u, 1u, 0u, 0u},
           "water: a flat translucent layer on the ground is a wash; one over nothing, a fall and opaque layers are not");
    scene.batches[2].alphaRef = 0.6f;
    expect(ke::kotor::translucentWashTextures(scene)[2] == 0u, "water: a cutout layer is matter, not a wash");
    scene.batches[2].alphaRef = 0.0f;
    scene.batches.back().indexCount = 0;
    expect(ke::kotor::translucentWashTextures(scene)[2] == 0u, "water: a translucent layer high over nothing is matter");
}

int main()
{
    testFramePacing();
    testPerf();
    testCinema();
    testSha();
    testResref();
    testDialogueShots();
    testSaveTransaction();
    testCreatureDrawBearing();
    testTagLookupIgnoresCase();
    testLyt();
    testWok();
    testTwoDa();
    testTlk();
    testActionTable();
    testNcsVm();
    testPythonRandom();
    testTextureCache();
    testRemasterPostSettings();
    testSceneLight();
    testWater();
    testRemasterMipLodBias();
    testMatterAlphaRef();
    testRelight();
    testGpuSafety();
    testSpirvCapabilities();
    testSurfaceClassifier();
    testSaberLights();
    testParticleVfx();
    testSciFi();
    if (failures != 0) {
        std::cerr << failures << " test(s) failed\n";
        return 1;
    }
    std::cout << "all kotor format tests passed\n";
    return 0;
}
