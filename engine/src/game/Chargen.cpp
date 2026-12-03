#include "game/Chargen.h"

#include <algorithm>
#include <cctype>

namespace ke {

namespace {

constexpr std::int32_t kMinAttribute = 8;
constexpr std::int32_t kMaxAttribute = 18;
constexpr std::int32_t kAttributePool = 30;

} // namespace

Chargen::Chargen(const Rules& rules)
    : rules_(rules)
{
    reset();
}

void Chargen::reset()
{
    step_ = Step::Class;
    classId_ = 0;
    attributes_ = {8, 8, 8, 8, 8, 8};
    gender_ = 0;
    slot_ = 2;
    portraitIndex_ = 0;
    name_ = "Player";
    refreshPortraits();
    shuffleSlotPortraits(0, {});
    refreshDerived(true);
}

void Chargen::resetBuild()
{
    attributes_ = {8, 8, 8, 8, 8, 8};
    refreshDerived(true);
}

void Chargen::refreshPortraits()
{
    portraitRows_ = rules_.pcPortraitRows(gender_);
    if (portraitIndex_ >= static_cast<std::int32_t>(portraitRows_.size())) {
        portraitIndex_ = 0;
    }
}

std::int32_t Chargen::slotClass(int slot)
{
    static constexpr std::int32_t classes[kSlotCount] = {2, 1, 0, 0, 1, 2};
    return slot >= 0 && slot < kSlotCount ? classes[slot] : 0;
}

std::int32_t Chargen::slotGender(int slot)
{
    return slot >= 3 ? 1 : 0;
}

std::int32_t Chargen::slotPortraitRow(int slot) const
{
    return slot >= 0 && slot < kSlotCount ? slotPortrait_[static_cast<std::size_t>(slot)] : -1;
}

void Chargen::shuffleSlotPortraits(std::uint32_t seed, const std::vector<std::int32_t>& forced)
{
    // Retail 006dc3c0: the rows are listed per Sex (forpc != 0), then each slot takes list[rand() % left] and
    // removes it from the list. The default (seed 0 with nothing forced) is the first row of the gender.
    std::array<std::vector<std::int32_t>, 2> lists{rules_.pcPortraitRows(0), rules_.pcPortraitRows(1)};
    std::uint32_t state = seed;
    const bool random = seed != 0;
    for (int slot = 0; slot < kSlotCount; ++slot) {
        std::vector<std::int32_t>& list = lists[static_cast<std::size_t>(slotGender(slot))];
        std::int32_t row = -1;
        if (forced.size() == static_cast<std::size_t>(kSlotCount)) {
            row = forced[static_cast<std::size_t>(slot)];
        } else if (!list.empty()) {
            std::size_t pick = 0;
            if (random) {
                state = state * 214013u + 2531011u; // the CRT rand (as Material.cpp's CrtRand)
                pick = ((state >> 16) & 0x7FFFu) % list.size();
            }
            row = list[pick];
            if (random) {
                list.erase(list.begin() + static_cast<std::ptrdiff_t>(pick));
            }
        }
        slotPortrait_[static_cast<std::size_t>(slot)] = row;
    }
    if (slot_ >= 0 && slot_ < kSlotCount) {
        portraitIndex_ = portraitIndexOfRow(slotPortrait_[static_cast<std::size_t>(slot_)]);
    }
}

std::int32_t Chargen::portraitIndexOfRow(std::int32_t row) const
{
    const auto it = std::find(portraitRows_.begin(), portraitRows_.end(), row);
    return it == portraitRows_.end() ? 0 : static_cast<std::int32_t>(it - portraitRows_.begin());
}

bool Chargen::selectSlot(int slot)
{
    if (slot < 0 || slot >= kSlotCount) {
        return false;
    }
    slot_ = slot;
    if (!setGender(slotGender(slot))) {
        return false;
    }
    // portcust opens on the portrait the slot's creature carries (006f90f0).
    portraitIndex_ = portraitIndexOfRow(slotPortrait_[static_cast<std::size_t>(slot)]);
    return selectClass(slotClass(slot));
}

bool Chargen::setGender(std::int32_t gender)
{
    if (gender != 0 && gender != 1) {
        return false;
    }
    if (gender != gender_) {
        gender_ = gender;
        portraitIndex_ = 0;
        refreshPortraits();
    }
    return true;
}

void Chargen::refreshDerived(bool resetSelections)
{
    base_ = rules_.createCharacter(classId_, 1);
    applyAttributes(base_);
    base_.maxHp = rules_.maxHitPoints(classId_, 1, attributes_[2]);
    base_.hp = base_.maxHp;
    base_.maxFp = rules_.maxForcePoints(classId_, 1, attributes_[4], attributes_[5], base_.feats.contains(116));
    base_.fp = base_.maxFp;
    skillPool_ = rules_.chargenSkillPoints(classId_, attributes_[3]);
    featPool_ = rules_.featsForLevel(classId_, 1);
    if (resetSelections) {
        skills_.assign(static_cast<std::size_t>(rules_.skillCount()), 0);
        feats_.clear();
    } else {
        skills_.resize(static_cast<std::size_t>(rules_.skillCount()), 0);
        for (auto it = feats_.begin(); it != feats_.end();) {
            if (!rules_.canTakeFeat(base_, *it)) {
                it = feats_.erase(it);
            } else {
                ++it;
            }
        }
    }
}

void Chargen::applyAttributes(CharacterSheet& sheet) const
{
    sheet.str = attributes_[0];
    sheet.dex = attributes_[1];
    sheet.con = attributes_[2];
    sheet.intel = attributes_[3];
    sheet.wis = attributes_[4];
    sheet.cha = attributes_[5];
}

std::int32_t Chargen::attributeCost(std::int32_t score)
{
    if (score <= 14) {
        return score - kMinAttribute;
    }
    if (score <= 16) {
        return 6 + (score - 14) * 2;
    }
    return 10 + (score - 16) * 3;
}

std::int32_t Chargen::pointsRemaining() const
{
    std::int32_t spent = 0;
    for (const std::int32_t value : attributes_) {
        spent += attributeCost(value);
    }
    return kAttributePool - spent;
}

std::int32_t Chargen::attribute(std::int32_t index) const
{
    if (index < 0 || index >= static_cast<std::int32_t>(attributes_.size())) {
        return kMinAttribute;
    }
    return attributes_[static_cast<std::size_t>(index)];
}

bool Chargen::adjustAttribute(std::int32_t index, std::int32_t delta)
{
    if (index < 0 || index >= static_cast<std::int32_t>(attributes_.size())
        || (delta != 1 && delta != -1)) {
        return false;
    }
    const std::int32_t current = attributes_[static_cast<std::size_t>(index)];
    const std::int32_t next = current + delta;
    if (next < kMinAttribute || next > kMaxAttribute) {
        return false;
    }
    const std::int32_t cost = attributeCost(next) - attributeCost(current);
    if (cost > 0 && cost > pointsRemaining()) {
        return false;
    }
    attributes_[static_cast<std::size_t>(index)] = next;
    refreshDerived(false);
    return true;
}

bool Chargen::selectClass(std::int32_t classId)
{
    if (classId < 0 || classId >= rules_.playableClassCount()) {
        return false;
    }
    classId_ = classId;
    if (slotClass(slot_) != classId || slotGender(slot_) != gender_) {
        slot_ = gender_ == 0 ? 2 - classId : 3 + classId;
    }
    attributes_ = {8, 8, 8, 8, 8, 8};
    refreshDerived(true);
    return true;
}

std::int32_t Chargen::skillPointsRemaining() const
{
    std::int32_t spent = 0;
    for (std::size_t i = 0; i < skills_.size(); ++i) {
        spent += skills_[i] * rules_.skillRankCost(classId_, static_cast<std::int32_t>(i));
    }
    return skillPool_ - spent;
}

std::int32_t Chargen::skillRank(std::int32_t index) const
{
    if (index < 0 || index >= static_cast<std::int32_t>(skills_.size())) {
        return 0;
    }
    return skills_[static_cast<std::size_t>(index)];
}

bool Chargen::adjustSkill(std::int32_t index, std::int32_t delta)
{
    if (index < 0 || index >= static_cast<std::int32_t>(skills_.size())
        || (delta != 1 && delta != -1)) {
        return false;
    }
    const std::int32_t cost = rules_.skillRankCost(classId_, index);
    std::int32_t& rank = skills_[static_cast<std::size_t>(index)];
    if (delta > 0) {
        if (rank >= skillRankCap(index) || skillPointsRemaining() < cost) {
            return false;
        }
        ++rank;
    } else {
        if (rank <= 0) {
            return false;
        }
        --rank;
    }
    return true;
}

std::vector<std::int32_t> Chargen::availableFeats() const
{
    std::vector<std::int32_t> result;
    for (std::int32_t id = 0; id < rules_.featCount(); ++id) {
        if (base_.feats.contains(id) || feats_.contains(id)) {
            continue;
        }
        if (!rules_.featIsAvailable(classId_, id)) {
            continue;
        }
        if (!rules_.canTakeFeat(base_, id)) {
            continue;
        }
        result.push_back(id);
    }
    return result;
}

bool Chargen::toggleFeat(std::int32_t featId)
{
    if (feats_.contains(featId)) {
        feats_.erase(featId);
        return true;
    }
    if (featPointsRemaining() <= 0 || base_.feats.contains(featId)) {
        return false;
    }
    const std::vector<std::int32_t> available = availableFeats();
    if (std::find(available.begin(), available.end(), featId) == available.end()) {
        return false;
    }
    feats_.insert(featId);
    return true;
}

bool Chargen::applyRecommended(Step step)
{
    if (step == Step::Abilities) {
        attributes_ = rules_.recommendedAbilities(classId_);
        refreshDerived(false);
        return true;
    }
    if (step == Step::Skills) {
        // Retail 006f4e20 then 006491a0: rank 1 upward, as many ranks as each row takes.
        std::fill(skills_.begin(), skills_.end(), 0);
        for (std::int32_t rank = 1; rank <= static_cast<std::int32_t>(skills_.size()); ++rank) {
            const std::int32_t index = rules_.skillForRecommendRank(classId_, rank);
            while (index >= 0 && adjustSkill(index, 1)) {
            }
        }
        return true;
    }
    if (step == Step::Feats) {
        // Retail 006f3a80 then 0064a770: rank 1 upward until the pool is gone, each row checked like a
        // pick by hand. The picks are what 006cdfc0's popup lists.
        feats_.clear();
        const std::vector<std::int32_t> offered = availableFeats();
        for (std::int32_t rank = 1; rank <= rules_.featCount() && featPointsRemaining() > 0; ++rank) {
            const std::int32_t id = rules_.featForRecommendRank(classId_, rank);
            if (id >= 0 && std::find(offered.begin(), offered.end(), id) != offered.end()) {
                toggleFeat(id);
            }
        }
        return true;
    }
    return false;
}

std::int32_t Chargen::skillRankCap(std::int32_t index) const
{
    return rules_.maxSkillRank(classId_, index, 1);
}

PortraitInfo Chargen::portrait() const
{
    if (portraitIndex_ < 0 || portraitIndex_ >= static_cast<std::int32_t>(portraitRows_.size())) {
        return {};
    }
    return rules_.portraitRow(portraitRows_[static_cast<std::size_t>(portraitIndex_)]);
}

std::int32_t Chargen::appearanceId() const
{
    const PortraitInfo info = portrait();
    return info.row < 0 ? -1 : rules_.portraitAppearance(info.row, classId_);
}

void Chargen::cyclePortrait(std::int32_t delta)
{
    const std::int32_t count = static_cast<std::int32_t>(portraitRows_.size());
    if (count <= 0) {
        portraitIndex_ = 0;
        return;
    }
    portraitIndex_ = (portraitIndex_ + delta) % count;
    if (portraitIndex_ < 0) {
        portraitIndex_ += count;
    }
}

void Chargen::setName(std::string name)
{
    for (char& ch : name) {
        ch = static_cast<char>(std::toupper(static_cast<unsigned char>(ch)));
    }
    if (name.size() > 16) {
        name.resize(16);
    }
    name_ = name.empty() ? "Player" : std::move(name);
}

CharacterSheet Chargen::build() const
{
    CharacterSheet sheet = base_;
    applyAttributes(sheet);
    sheet.name = name_;
    sheet.maxHp = rules_.maxHitPoints(classId_, 1, attributes_[2]);
    sheet.hp = sheet.maxHp;
    sheet.maxFp = rules_.maxForcePoints(classId_, 1, attributes_[4], attributes_[5], sheet.feats.contains(116));
    sheet.fp = sheet.maxFp;
    sheet.skillPoints = 0;
    sheet.featPoints = 0;
    sheet.gold = 0;
    sheet.alignment = 50;
    sheet.gender = gender_;
    sheet.portraitRow = portrait().row;
    sheet.skills.clear();
    for (std::int32_t i = 0; i < rules_.skillCount(); ++i) {
        sheet.skills[rules_.skillName(i)] = skills_[static_cast<std::size_t>(i)];
    }
    sheet.feats.insert(feats_.begin(), feats_.end());
    return sheet;
}

bool Chargen::next()
{
    switch (step_) {
    case Step::Class: step_ = Step::Abilities; break;
    case Step::Abilities: step_ = Step::Skills; break;
    case Step::Skills: step_ = Step::Feats; break;
    case Step::Feats: step_ = Step::Portrait; break;
    case Step::Portrait: step_ = Step::Name; break;
    case Step::Name: step_ = Step::Done; break;
    case Step::Done: return false;
    }
    return true;
}

bool Chargen::back()
{
    switch (step_) {
    case Step::Class: return false;
    case Step::Abilities: step_ = Step::Class; break;
    case Step::Skills: step_ = Step::Abilities; break;
    case Step::Feats: step_ = Step::Skills; break;
    case Step::Portrait: step_ = Step::Feats; break;
    case Step::Name: step_ = Step::Portrait; break;
    case Step::Done: step_ = Step::Name; break;
    }
    return true;
}

} // namespace ke
