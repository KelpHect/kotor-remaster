#include "kotor/Formats.h"

#include <algorithm>
#include <cstring>

namespace ke::kotor {

void Tlk::attachFemale(Tlk female)
{
    female_ = std::make_shared<const Tlk>(std::move(female));
}

std::string Tlk::text(std::uint32_t strref, int gender) const
{
    // retail CExoLocString::GetString: table index = language * 2 + gender, with
    // gender forced to 0 for English; a missing feminine entry reads masculine.
    if (gender == 1 && female_ != nullptr && language_ != 0) {
        std::string value = female_->text(strref);
        if (!value.empty()) {
            return value;
        }
    }
    return text(strref);
}

std::string Tlk::text(std::uint32_t strref) const
{
    if (strref >= entries_.size()) {
        return {};
    }
    const Entry& entry = entries_[strref];
    if (entry.offset > text_.size() || entry.length > text_.size() - entry.offset) {
        return {};
    }
    std::string out(reinterpret_cast<const char*>(text_.data() + entry.offset), entry.length);
    while (!out.empty() && out.back() == '\0') {
        out.pop_back();
    }
    return out;
}

std::string Tlk::sound(std::uint32_t strref) const
{
    return strref < entries_.size() ? entries_[strref].sound : std::string{};
}

std::vector<std::uint8_t> Tlk::toBytes() const
{
    const auto appendU32 = [](std::vector<std::uint8_t>& out, std::uint32_t value) {
        out.push_back(static_cast<std::uint8_t>(value & 0xFFu));
        out.push_back(static_cast<std::uint8_t>((value >> 8) & 0xFFu));
        out.push_back(static_cast<std::uint8_t>((value >> 16) & 0xFFu));
        out.push_back(static_cast<std::uint8_t>((value >> 24) & 0xFFu));
    };
    const std::uint32_t count = static_cast<std::uint32_t>(entries_.size());
    const std::uint32_t textOffset = 20u + count * 40u;
    std::vector<std::uint8_t> out;
    out.insert(out.end(), {'T', 'L', 'K', ' '});
    out.insert(out.end(), {'V', '3', '.', '0'});
    appendU32(out, language_);
    appendU32(out, count);
    appendU32(out, textOffset);
    std::vector<std::uint8_t> textTable;
    std::uint32_t index = 0;
    for (const Entry& entry : entries_) {
        const std::string value = Tlk::text(index++);
        std::array<char, 16> sound{};
        for (std::size_t i = 0; i < entry.sound.size() && i < sound.size(); ++i) {
            sound[i] = entry.sound[i];
        }
        out.insert(out.end(), 4u, 0u); // flags
        out.insert(out.end(), sound.begin(), sound.end());
        appendU32(out, 0u); // volume variance
        appendU32(out, 0u); // pitch variance
        appendU32(out, static_cast<std::uint32_t>(textTable.size()));
        appendU32(out, static_cast<std::uint32_t>(value.size()));
        appendU32(out, 0u); // sound length
        textTable.insert(textTable.end(), value.begin(), value.end());
        textTable.push_back(0);
    }
    out.insert(out.end(), textTable.begin(), textTable.end());
    return out;
}

Tlk Tlk::fromEntries(std::uint32_t language,
    const std::vector<std::pair<std::string, std::string>>& entries,
    std::string name)
{
    Tlk tlk;
    tlk.name_ = std::move(name);
    tlk.language_ = language;
    tlk.entries_.resize(entries.size());
    for (std::size_t i = 0; i < entries.size(); ++i) {
        tlk.entries_[i].sound = entries[i].second;
        tlk.entries_[i].offset = static_cast<std::uint32_t>(tlk.text_.size());
        tlk.entries_[i].length = static_cast<std::uint32_t>(entries[i].first.size());
        tlk.text_.insert(tlk.text_.end(), entries[i].first.begin(), entries[i].first.end());
        tlk.text_.push_back(0);
    }
    return tlk;
}

Tlk Tlk::merge(const Tlk& base, const Tlk& patch, std::string name,
               std::size_t replaceCount)
{
    const std::size_t replaces = replaceCount == static_cast<std::size_t>(-1)
        ? patch.size() : std::min(replaceCount, patch.size());
    const std::size_t count = base.size() + (patch.size() - replaces);
    std::vector<std::pair<std::string, std::string>> entries;
    entries.reserve(count);
    for (std::size_t i = 0; i < count; ++i) {
        const bool fromPatch = i < replaces || i >= base.size();
        const std::size_t patchIndex = i < replaces ? i : replaces + (i - base.size());
        std::string text = fromPatch && patchIndex < patch.size()
            ? patch.text(static_cast<std::uint32_t>(patchIndex)) : std::string{};
        std::string sound = fromPatch && patchIndex < patch.size()
            ? patch.sound(static_cast<std::uint32_t>(patchIndex)) : std::string{};
        if (i < base.size()) {
            if (text.empty()) {
                text = base.text(static_cast<std::uint32_t>(i));
            }
            if (sound.empty()) {
                sound = base.sound(static_cast<std::uint32_t>(i));
            }
        }
        entries.emplace_back(std::move(text), std::move(sound));
    }
    return fromEntries(base.language(), entries, std::move(name));
}

Tlk Tlk::parse(std::vector<std::uint8_t> bytes, std::string name)
{
    Tlk tlk;
    tlk.name_ = std::move(name);
    if (bytes.size() < 20 || std::memcmp(bytes.data(), "TLK ", 4) != 0
        || std::memcmp(bytes.data() + 4, "V3.0", 4) != 0) {
        throw FormatError(tlk.name_ + ": not a TLK V3.0 file");
    }
    const std::uint32_t count = readU32(bytes.data(), bytes.size(), 12, "TLK entry count");
    const std::uint32_t textOffset = readU32(bytes.data(), bytes.size(), 16, "TLK text offset");
    tlk.language_ = readU32(bytes.data(), bytes.size(), 8, "TLK language");
    requireRange(bytes.size(), 20, static_cast<std::size_t>(count) * 40u, "TLK entry table");
    if (count > 1'000'000u) {
        throw FormatError(tlk.name_ + ": implausible TLK entry count");
    }
    tlk.entries_.resize(count);
    for (std::uint32_t i = 0; i < count; ++i) {
        const std::size_t o = 20u + static_cast<std::size_t>(i) * 40u;
        tlk.entries_[i].sound = readCString(bytes.data(), bytes.size(), o + 4u, 16,
                                            "TLK sound resref");
        tlk.entries_[i].offset = readU32(bytes.data(), bytes.size(), o + 28u, "TLK string offset");
        tlk.entries_[i].length = readU32(bytes.data(), bytes.size(), o + 32u, "TLK string length");
    }
    if (textOffset > bytes.size()) {
        throw FormatError(tlk.name_ + ": TLK text offset outside file");
    }
    requireRange(bytes.size(), textOffset, bytes.size() - textOffset, "TLK text blob");
    tlk.text_.assign(bytes.begin() + textOffset, bytes.end());
    return tlk;
}

Ssf Ssf::parse(std::vector<std::uint8_t> bytes, std::string name)
{
    Ssf ssf;
    ssf.name_ = std::move(name);
    if (bytes.size() < 12 || std::memcmp(bytes.data(), "SSF V1.1", 8) != 0) {
        throw FormatError(ssf.name_ + ": not an SSF V1.1 resource");
    }
    if (readU32(bytes.data(), bytes.size(), 8, "SSF lead") != 12u
        || (bytes.size() - 12u) % 4u != 0u) {
        throw FormatError(ssf.name_ + ": invalid SSF table");
    }
    const std::size_t slots = (bytes.size() - 12u) / 4u;
    if (slots < 28u || slots > 128u) {
        throw FormatError(ssf.name_ + ": implausible SSF slot count "
                          + std::to_string(slots));
    }
    ssf.strrefs_.reserve(slots);
    for (std::size_t i = 0; i < slots; ++i) {
        const std::int32_t value = static_cast<std::int32_t>(
            readU32(bytes.data(), bytes.size(), 12u + i * 4u, "SSF strref"));
        ssf.strrefs_.push_back(value);
    }
    return ssf;
}

std::int32_t Ssf::strref(std::size_t slot) const
{
    return slot < strrefs_.size() ? strrefs_[slot] : -1;
}

std::size_t Ssf::filledSlots() const
{
    return static_cast<std::size_t>(std::count_if(
        strrefs_.begin(), strrefs_.end(),
        [](std::int32_t value) { return value >= 0; }));
}

Dlg Dlg::parse(const Gff& gff, const Tlk* tlk, std::string name, int entryGender,
               int replyGender)
{
    Dlg dlg;
    int gender = entryGender; // switched to replyGender while the reply list is read
    const std::uint32_t root = gff.rootIndex();
    dlg.endConversation = [&]() {
        const GffField* f = gff.field(root, "EndConversation");
        return f != nullptr ? gff.text(*f) : std::string{};
    }();
    dlg.endConversationAbort = [&]() {
        const GffField* f = gff.field(root, "EndConverAbort");
        return f != nullptr ? gff.text(*f) : std::string{};
    }();
    if (const GffField* f = gff.field(root, "Skippable"); f != nullptr) {
        dlg.skippable = gff.number(*f) != 0.0f;
    }
    if (const GffField* f = gff.field(root, "CameraModel"); f != nullptr) {
        dlg.cameraModel = gff.text(*f);
    }
    const auto resolve = [&](const GffField& field) -> std::string {
        const std::string value = gff.text(field);
        if (tlk == nullptr || value.empty()) {
            return value;
        }
        try {
            const std::uint32_t strref = static_cast<std::uint32_t>(std::stoul(value));
            const std::string resolved = tlk->text(strref, gender);
            return resolved.empty() ? value : resolved;
        } catch (const std::exception&) {
            return value;
        }
    };
    const auto replaceStrref = [&](const std::string& raw) -> std::string {
        if (tlk == nullptr || raw.empty()) {
            return raw;
        }
        try {
            const std::uint32_t strref = static_cast<std::uint32_t>(std::stoul(raw));
            return tlk->text(strref, gender);
        } catch (const std::exception&) {
            return raw;
        }
    };
    const auto resolveLocString = [&](const GffField& field) -> std::string {
        if (field.type != GffType::LocString) {
            return resolve(field);
        }
        const std::uint32_t strref = gff.locStringStrref(field);
        if (tlk != nullptr && strref != UINT32_MAX) {
            const std::string resolved = tlk->text(strref, gender);
            if (!resolved.empty()) {
                return resolved;
            }
        }
        return replaceStrref(gff.locString(field));
    };
    const auto action = [&](const GffField& field, std::int32_t* out) {
        if (field.type == GffType::Int32 || field.type == GffType::UInt32) {
            // Gff::integer converts through float, which can lose bits of a script argument.
            *out = static_cast<std::int32_t>(field.data);
        } else if (field.type == GffType::Int16 || field.type == GffType::UInt16
                   || field.type == GffType::Int8 || field.type == GffType::UInt8) {
            *out = gff.integer(field);
        }
    };
    const auto readParams = [&](std::uint32_t s, const std::string& prefix,
                                DlgScriptParams& first, DlgScriptParams& second) {
        for (std::size_t i = 0; i < first.integers.size(); ++i) {
            const std::string label = prefix + std::to_string(i + 1);
            if (const GffField* v = gff.field(s, label)) {
                action(*v, &first.integers[i]);
            }
            if (const GffField* v = gff.field(s, label + "b")) {
                action(*v, &second.integers[i]);
            }
        }
        if (const GffField* v = gff.field(s, prefix + "StrA")) {
            first.text = gff.text(*v);
        }
        if (const GffField* v = gff.field(s, prefix + "StrB")) {
            second.text = gff.text(*v);
        }
    };
    const auto camera = [&](std::uint32_t structure, std::int32_t& cameraId,
                            std::int32_t& cameraAnimation, std::int32_t& cameraAngle,
                            std::int32_t& camVidEffect, float& camHeightOffset,
                            float& tarHeightOffset) {
        if (const GffField* f = gff.field(structure, "CameraID")) {
            cameraId = gff.integer(*f);
        }
        if (const GffField* f = gff.field(structure, "CameraAnimation")) {
            cameraAnimation = gff.integer(*f);
        }
        if (const GffField* f = gff.field(structure, "CameraAngle")) {
            cameraAngle = gff.integer(*f);
        }
        if (const GffField* f = gff.field(structure, "CamVidEffect")) {
            camVidEffect = gff.integer(*f);
        }
        if (const GffField* f = gff.field(structure, "CamHeightOffset")) {
            camHeightOffset = gff.number(*f);
        }
        if (const GffField* f = gff.field(structure, "TarHeightOffset")) {
            tarHeightOffset = gff.number(*f);
        }
    };
    // QuestEntry, PlotIndex, PlotXPPercentage, Delay, WaitFlags, Listener and
    // Speaker are per-node fields; replies carry the same set in shipped data.
    const auto nodeFields = [&](std::uint32_t s, auto& node) {
        if (const GffField* v = gff.field(s, "Script2")) {
            node.script2 = gff.text(*v);
        }
        readParams(s, "ActionParam", node.scriptParams, node.scriptParams2);
        std::copy_n(node.scriptParams.integers.begin(), 4, node.action);
        if (const GffField* v = gff.field(s, "CamFieldOfView"); v != nullptr && gff.number(*v) > 0.0f) {
            node.camFieldOfView = gff.number(*v);
        }
        if (const GffField* v = gff.field(s, "Speaker"); v != nullptr) {
            node.speaker = gff.text(*v);
        }
        if (const GffField* v = gff.field(s, "Listener"); v != nullptr) {
            node.listener = gff.text(*v);
        }
        if (const GffField* v = gff.field(s, "QuestEntry"); v != nullptr) {
            node.questEntry = gff.integer(*v);
            node.hasQuestEntry = true;
        }
        if (const GffField* v = gff.field(s, "PlotIndex"); v != nullptr) {
            node.plotIndex = gff.integer(*v);
        }
        if (const GffField* v = gff.field(s, "PlotXPPercentage"); v != nullptr) {
            node.plotXpPercentage = gff.number(*v);
        }
        if (const GffField* v = gff.field(s, "Delay"); v != nullptr) {
            // A DWORD held in the field. Its 0xFFFFFFFF (no Delay) doesn't survive Gff::integer,
            // which goes through a float.
            node.delay = v->data;
        }
        if (const GffField* v = gff.field(s, "WaitFlags"); v != nullptr) {
            node.waitFlags = static_cast<std::uint32_t>(gff.integer(*v));
        }
        if (const GffField* v = gff.field(s, "VO_ResRef"); v != nullptr) {
            node.voResRef = gff.text(*v);
        }
        if (const GffField* v = gff.field(s, "SoundExists"); v != nullptr) {
            node.soundExists = static_cast<std::uint32_t>(gff.integer(*v));
        }
        if (const GffField* v = gff.field(s, "FadeType"); v != nullptr) {
            node.fadeType = gff.integer(*v);
        }
        if (const GffField* v = gff.field(s, "FadeColor"); v != nullptr) {
            const Vec3 color = gff.vector3(*v);
            node.fadeColor[0] = color.x;
            node.fadeColor[1] = color.y;
            node.fadeColor[2] = color.z;
        }
        if (const GffField* v = gff.field(s, "FadeDelay"); v != nullptr) {
            node.fadeDelay = gff.number(*v);
        }
        if (const GffField* v = gff.field(s, "FadeLength"); v != nullptr) {
            node.fadeLength = gff.number(*v);
        }
        if (const GffField* v = gff.field(s, "AnimList"); v != nullptr) {
            for (const std::uint32_t item : gff.list(*v)) {
                DlgAnim anim;
                if (const GffField* who = gff.field(item, "Participant"); who != nullptr) {
                    anim.participant = gff.text(*who);
                }
                if (const GffField* which = gff.field(item, "Animation"); which != nullptr) {
                    anim.animation = gff.integer(*which);
                }
                node.animList.push_back(std::move(anim));
            }
        }
    };
    const auto linkActive = [&](std::uint32_t link) -> std::string {
        const GffField* active = gff.field(link, "Active");
        return active != nullptr ? gff.text(*active) : std::string{};
    };
    const auto linkParams = [&](std::uint32_t link) {
        DlgLinkParams params;
        readParams(link, "Param", params.first, params.second);
        if (const GffField* v = gff.field(link, "Active2")) {
            params.active2 = gff.text(*v);
        }
        const auto flag = [&](const char* label) {
            const GffField* v = gff.field(link, label);
            return v != nullptr && gff.integer(*v) != 0;
        };
        params.negate = flag("Not");
        params.negate2 = flag("Not2");
        params.useOr = flag("Logic");
        return params;
    };
    if (const GffField* f = gff.field(root, "EntryList"); f != nullptr) {
        for (const std::uint32_t s : gff.list(*f)) {
            DlgEntry entry;
            nodeFields(s, entry);
            if (const GffField* v = gff.field(s, "Text"); v != nullptr) {
                entry.text = resolveLocString(*v);
            }
            if (const GffField* v = gff.field(s, "Script"); v != nullptr) {
                entry.script = gff.text(*v);
            }
            if (const GffField* v = gff.field(s, "Active"); v != nullptr) {
                entry.active = gff.text(*v);
            }
            if (const GffField* v = gff.field(s, "Quest"); v != nullptr) {
                entry.quest = gff.text(*v);
            }
            camera(s, entry.cameraId, entry.cameraAnimation, entry.cameraAngle,
                   entry.camVidEffect, entry.camHeightOffset, entry.tarHeightOffset);
            if (const GffField* v = gff.field(s, "Comment"); v != nullptr) {
                entry.comment = gff.text(*v);
            }
            if (const GffField* v = gff.field(s, "Sound"); v != nullptr) {
                entry.sound = gff.text(*v);
            }
            if (const GffField* v = gff.field(s, "RepliesList"); v != nullptr) {
                for (const std::uint32_t link : gff.list(*v)) {
                    if (const GffField* idx = gff.field(link, "Index"); idx != nullptr) {
                        entry.replies.push_back(static_cast<std::uint32_t>(gff.integer(*idx)));
                        entry.repliesActive.push_back(linkActive(link));
                        entry.repliesParams.push_back(linkParams(link));
                    }
                }
            }
            dlg.entries.push_back(std::move(entry));
        }
    }
    gender = replyGender;
    if (const GffField* f = gff.field(root, "ReplyList"); f != nullptr) {
        for (const std::uint32_t s : gff.list(*f)) {
            DlgReply reply;
            nodeFields(s, reply);
            if (const GffField* v = gff.field(s, "Text"); v != nullptr) {
                reply.text = resolveLocString(*v);
            }
            if (const GffField* v = gff.field(s, "Script"); v != nullptr) {
                reply.script = gff.text(*v);
            }
            if (const GffField* v = gff.field(s, "Active"); v != nullptr) {
                reply.active = gff.text(*v);
            }
            if (const GffField* v = gff.field(s, "Quest"); v != nullptr) {
                reply.quest = gff.text(*v);
            }
            camera(s, reply.cameraId, reply.cameraAnimation, reply.cameraAngle,
                   reply.camVidEffect, reply.camHeightOffset, reply.tarHeightOffset);
            if (const GffField* v = gff.field(s, "Comment"); v != nullptr) {
                reply.comment = gff.text(*v);
            }
            if (const GffField* v = gff.field(s, "Sound"); v != nullptr) {
                reply.sound = gff.text(*v);
            }
            if (const GffField* v = gff.field(s, "EntriesList"); v != nullptr) {
                for (const std::uint32_t link : gff.list(*v)) {
                    if (const GffField* idx = gff.field(link, "Index"); idx != nullptr) {
                        reply.entries.push_back(static_cast<std::uint32_t>(gff.integer(*idx)));
                        reply.entriesActive.push_back(linkActive(link));
                        reply.entriesParams.push_back(linkParams(link));
                    }
                }
            }
            dlg.replies.push_back(std::move(reply));
        }
    }
    if (const GffField* v = gff.field(root, "AmbientTrack"); v != nullptr) {
        dlg.ambientTrack = gff.text(*v);
    }
    if (const GffField* v = gff.field(root, "ConversationType"); v != nullptr) {
        dlg.conversationType = gff.integer(*v);
    }
    if (const GffField* v = gff.field(root, "AnimatedCut"); v != nullptr) {
        dlg.animatedCut = gff.integer(*v) != 0;
    }
    if (const GffField* f = gff.field(root, "StuntList"); f != nullptr) {
        for (const std::uint32_t s : gff.list(*f)) {
            Dlg::Stunt stunt;
            if (const GffField* v = gff.field(s, "Participant"); v != nullptr) {
                stunt.participant = gff.text(*v);
            }
            if (const GffField* v = gff.field(s, "StuntModel"); v != nullptr) {
                stunt.model = gff.text(*v);
            }
            dlg.stunts.push_back(std::move(stunt));
        }
    }
    if (const GffField* f = gff.field(root, "StartingList"); f != nullptr) {
        for (const std::uint32_t s : gff.list(*f)) {
            if (const GffField* idx = gff.field(s, "Index"); idx != nullptr) {
                dlg.starting.push_back(static_cast<std::uint32_t>(gff.integer(*idx)));
                dlg.startingActive.push_back(linkActive(s));
                dlg.startingParams.push_back(linkParams(s));
            }
        }
    }
    (void)name;
    return dlg;
}

} // namespace ke::kotor
