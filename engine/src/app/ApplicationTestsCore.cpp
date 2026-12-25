#include "kotor/CaseFs.h"
#include "app/ApplicationInternal.h"

namespace ke {
namespace app_detail {

std::size_t firstHostile(const GameSession& game)
{
    for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
        const kotor::Entity& entity = game.scene().entities[i];
        if (entity.hostile && !entity.dead) {
            return i;
        }
    }
    return static_cast<std::size_t>(-1);
}

bool hasEvent(const GameSession& game, const std::string& needle)
{
    for (const std::string& line : game.combatLog()) {
        if (line.find(needle) != std::string::npos) {
            return true;
        }
    }
    return false;
}

// Shipped timers and triggers open real conversations during a long run, and a
// conversation holds the player until it is answered. Abort rather than answer,
// so the journal and globals a later assertion reads are not advanced.
bool dismissDialogue(GameSession& game)
{
    if (!game.dialogue().active) {
        return false;
    }
    game.endDialogue();
    return true;
}

namespace {

// One combat frame. A conversation interrupts the attack, so it is reissued.
void updateFighting(GameSession& game)
{
    if (dismissDialogue(game)) {
        game.attackNearestHostile();
    }
    game.update(1.0f / 60.0f, InputState{});
}

// Dialogue camera check (--dialogue-test). Three measures on shipped data through the real
// camera paths; each reports a number and fails below a stated bound.
//  1. GIT cameras: the fraction of the module's cameras with a creature, placeable or door
//     within 20 degrees of the forward axis (25 m range). Measured over all 1,120 shipped
//     cameras of the install with the W-first quaternion: 42% (median best angle 17.5), against
//     3% when the quaternion is read X-first; in end_m01aa 33 of 40 against 3 of 40.
//  2. Static-camera dialogue lines (CameraAngle 6) of the module whose speaker stands within
//     25 m of the camera: the speaker lies inside the view frustum (16:9). Over the whole
//     install 1,443 of 1,744 resolvable lines are in view (median 8.9 degrees off axis), 8
//     when the quaternion is read X-first. Lines whose speaker is staged elsewhere by the
//     cutscene script (camera and speaker 80+ m apart in the GIT) cannot be judged and are
//     counted apart.
//  3. Camera-model hooks (CameraAngle 4): every CUTnnnW clip of every shipped *_cam model
//     (236 clips). The hook looks along local -Z with local +Y up: forward is level
//     (|z| < 0.5) in 91% and up is within 26 degrees of world up in 90%; local +Y as forward
//     would be level in only 5%.
std::string lowerCopy(std::string text)
{
    std::transform(text.begin(), text.end(), text.begin(),
                   [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
    return text;
}

int dialogueCameraGate(GameSession& game)
{
    int failures = 0;
    const auto verdict = [&](bool ok, const std::string& what) {
        logInfo(concat("dialogue camera: ", what, ok ? " PASS" : " FAIL"));
        failures += ok ? 0 : 1;
    };
    constexpr float kRadiansToDegrees = 57.29578f;
    const auto angleDegrees = [&](kotor::Vec3 a, kotor::Vec3 b) {
        const float n = kotor::length(a) * kotor::length(b);
        return n <= 1e-8f ? 180.0f
                          : std::acos(std::clamp(kotor::dot(a, b) / n, -1.0f, 1.0f)) * kRadiansToDegrees;
    };
    const auto headOf = [](const kotor::Entity& entity) {
        kotor::Vec3 head = entity.position;
        head.z += entity.kind == kotor::EntityKind::Creature ? 1.5f : 1.0f;
        return head;
    };
    const auto isActor = [](const kotor::Entity& entity) {
        return entity.kind == kotor::EntityKind::Creature || entity.kind == kotor::EntityKind::Placeable
            || entity.kind == kotor::EntityKind::Door;
    };

    // 1. Static cameras aim at someone.
    std::vector<float> offAxis;
    for (const kotor::CameraDef& definition : game.scene().cameras) {
        const SceneCamera camera = game.cinematicCamera(static_cast<std::int32_t>(definition.id));
        float best = 180.0f;
        for (const kotor::Entity& entity : game.scene().entities) {
            if (!isActor(entity)) {
                continue;
            }
            const kotor::Vec3 toward = headOf(entity) - camera.eye;
            const float range = kotor::length(toward);
            if (range >= 0.8f && range <= 25.0f) {
                best = std::min(best, angleDegrees(camera.forward, toward));
            }
        }
        offAxis.push_back(best);
    }
    std::size_t aimed = 0;
    for (const float angle : offAxis) {
        aimed += angle <= 20.0f ? 1u : 0u;
    }
    std::vector<float> sortedAngles = offAxis;
    std::sort(sortedAngles.begin(), sortedAngles.end());
    const float median = sortedAngles.empty() ? 180.0f : sortedAngles[sortedAngles.size() / 2];
    logInfo(concat("dialogue camera: git cameras=", offAxis.size(), " aimed_within_20deg=", aimed,
                   " median_best_angle=", median));
    verdict(offAxis.size() >= 20 && aimed * 10 >= offAxis.size() * 7, "git_cameras_aim_at_actors");

    // 2. Static-camera lines frame their speaker.
    std::size_t measured = 0;
    std::size_t inView = 0;
    std::size_t staged = 0;
    std::size_t framed = 0;
    std::size_t turnedAroundFramed = 0;
    float worstAngle = 0.0f;
    const std::string moduleLower = lowerCopy(game.module());
    for (const std::string& name : game.install().resourceNames(2029)) {
        std::string source;
        const auto data = game.install().find(name, 2029, &source);
        // Only this module's own dialogues: their CameraIDs index this module's cameras.
        if (!data.has_value() || lowerCopy(source).find(moduleLower) == std::string::npos) {
            continue;
        }
        kotor::Dlg dlg;
        try {
            kotor::Gff gff = kotor::Gff::parse(*data, name + ".dlg");
            dlg = kotor::Dlg::parse(gff, nullptr, name);
        } catch (const kotor::FormatError&) {
            continue;
        }
        const std::string conversation = lowerCopy(name);
        // Replies are the player, whose position is not in the GIT, so only entries count.
        for (const kotor::DlgEntry& entry : dlg.entries) {
            if (entry.cameraAngle != 6 || entry.cameraId < 0) {
                continue;
            }
            const std::string speakerTag = lowerCopy(entry.speaker);
            const kotor::Entity* speaker = nullptr;
            for (const kotor::Entity& entity : game.scene().entities) {
                if (isActor(entity)
                    && (!speakerTag.empty() ? lowerCopy(entity.tag) == speakerTag
                                            : lowerCopy(entity.conversation) == conversation)) {
                    speaker = &entity;
                    break;
                }
            }
            const SceneCamera camera = game.cinematicCamera(entry.cameraId);
            if (speaker == nullptr || camera.fovYDegrees <= 0.0f) {
                continue;
            }
            const kotor::Vec3 toward = headOf(*speaker) - camera.eye;
            if (kotor::length(toward) > 25.0f) {
                ++staged;
                continue;
            }
            ++measured;
            const kotor::Vec3 right = kotor::normalize(kotor::cross(camera.forward, camera.up));
            const float depth = kotor::dot(toward, camera.forward);
            const float tanV = std::tan(camera.fovYDegrees * 0.5f / kRadiansToDegrees);
            const float tanH = tanV * (16.0f / 9.0f);
            const bool visible = depth > 0.05f
                && std::fabs(kotor::dot(toward, right) / depth) <= tanH
                && std::fabs(kotor::dot(toward, camera.up) / depth) <= tanV;
            inView += visible ? 1u : 0u;
            worstAngle = std::max(worstAngle, angleDegrees(camera.forward, toward));
            // Shipped static shots may show someone other than the speaker (voice-over from a
            // scene object or an off-screen character), so the shot is judged by whether it
            // frames any subject. The same camera turned around is the negative check.
            const auto nearestSubject = [&](kotor::Vec3 forward, std::string* tag) {
                float nearest = 180.0f;
                for (const kotor::Entity& entity : game.scene().entities) {
                    const kotor::Vec3 other = headOf(entity) - camera.eye;
                    const float range = kotor::length(other);
                    if (isActor(entity) && range >= 0.8f && range <= 25.0f
                        && angleDegrees(forward, other) < nearest) {
                        nearest = angleDegrees(forward, other);
                        if (tag != nullptr) {
                            *tag = entity.tag;
                        }
                    }
                }
                return nearest;
            };
            std::string subject;
            const float subjectAngle = nearestSubject(camera.forward, &subject);
            const bool subjectFramed = visible || subjectAngle <= 20.0f;
            framed += subjectFramed ? 1u : 0u;
            turnedAroundFramed += nearestSubject(camera.forward * -1.0f, nullptr) <= 20.0f ? 1u : 0u;
            if (!visible) {
                logInfo(concat("dialogue camera: off-screen speaker dlg=", conversation, " camera=",
                               entry.cameraId, " speaker=", speaker->tag, " range=", kotor::length(toward),
                               " angle=", angleDegrees(camera.forward, toward), " frames=", subject,
                               " at_angle=", subjectAngle));
            }
        }
    }
    logInfo(concat("dialogue camera: static lines judged=", measured, " speaker_in_view=", inView,
                   " staged_elsewhere=", staged, " worst_angle=", worstAngle, " subject_framed=", framed,
                   " turned_around_framed=", turnedAroundFramed));
    verdict(measured >= 2 && framed == measured && inView * 2 >= measured && turnedAroundFramed < measured,
            "static_camera_frames_a_subject");

    // 3. Camera-model hooks look along -Z with +Y up.
    std::size_t clips = 0;
    std::size_t level = 0;
    std::size_t upright = 0;
    std::size_t models = 0;
    for (const std::string& name : game.install().resourceNames(2002)) {
        const std::string lowerName = lowerCopy(name);
        if (lowerName.size() < 5 || lowerName.compare(lowerName.size() - 4, 4, "_cam") != 0) {
            continue;
        }
        std::size_t modelClips = 0;
        int misses = 0;
        for (int number = 1; number <= 60 && misses < 8; ++number) {
            char clip[16]{};
            std::snprintf(clip, sizeof(clip), "CUT%03dW", number);
            if (!game.setDialogueCameraAnimationForTest(lowerName, clip)) {
                ++misses;
                continue;
            }
            misses = 0;
            const SceneCamera camera = game.camera();
            ++modelClips;
            level += std::fabs(camera.forward.z) < 0.5f ? 1u : 0u;
            upright += camera.up.z > 0.9f ? 1u : 0u;
        }
        clips += modelClips;
        models += modelClips > 0 ? 1u : 0u;
    }
    game.endDialogue();
    logInfo(concat("dialogue camera: hook models=", models, " clips=", clips, " level=", level,
                   " upright=", upright));
    verdict(models >= 20 && clips >= 200 && level * 100 >= clips * 85 && upright * 100 >= clips * 85,
            "camera_hooks_level_and_upright");
    return failures;
}

} // namespace

int runDialogueTest(GameSession& game)
{
    std::size_t index = static_cast<std::size_t>(-1);
    if (game.findEntity("end_trask") != static_cast<std::size_t>(-1)) {
        index = game.findEntity("end_trask");
    } else {
        for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
            if (!game.scene().entities[i].conversation.empty()) {
                index = i;
                break;
            }
        }
    }
    if (index == static_cast<std::size_t>(-1)) {
        logError("dialogue test: no conversational entity");
        return 9;
    }
    const kotor::Entity& entity = game.scene().entities[index];
    logInfo(concat("dialogue test: ", entity.tag, " conversation ", entity.conversation));
    if (!game.startDialogue(index)) {
        logError("dialogue test: conversation did not start");
        return 10;
    }
    int lines = 0;
    while (game.dialogue().active && lines < 40) {
        logInfo(concat("  ", game.dialogue().speaker, ": ", game.dialogue().text));
        for (std::size_t i = 0; i < game.dialogue().options.size() && i < 5; ++i) {
            logInfo(concat("    ", i + 1, ". ", game.dialogue().options[i].text));
        }
        game.chooseDialogueOption(0);
        ++lines;
    }
    logInfo(concat("dialogue test: lines=", lines));
    for (const std::string& line : game.scriptLog()) {
        logInfo(concat("  script: ", line));
    }
    if (game.dialogue().active) {
        game.endDialogue();
    }
    if (dialogueCameraGate(game) != 0) {
        return 12;
    }
    return lines > 0 ? 0 : 11;
}

int runCombatTest(GameSession& game)
{
    const std::size_t hostile = firstHostile(game);
    if (hostile == static_cast<std::size_t>(-1)) {
        logError("combat test: no hostile creature");
        return 9;
    }
    kotor::Vec3 spawn = game.scene().entities[hostile].position;
    spawn.x += 1.0f;
    game.setPositionForTest(spawn);
    game.attackNearestHostile();
    int steps = 0;
    while (steps < 3600 && !game.playerDead() && !game.scene().entities[hostile].dead) {
        updateFighting(game);
        ++steps;
    }
    const kotor::Entity& target = game.scene().entities[hostile];
    const bool roundSeen = hasEvent(game, "round ");
    logInfo(concat("combat test: ", target.tag, " dead=", target.dead ? 1 : 0,
                   " hp=", target.hitPoints, "/", target.maxHitPoints,
                   " player=", game.playerHp(), "/", game.playerMaxHp(),
                   " steps=", steps, " rounds=", roundSeen ? 1 : 0));
    return target.dead && roundSeen ? 0 : 10;
}

namespace {

constexpr std::size_t kNoEntityIndex = static_cast<std::size_t>(-1);

} // namespace

int runPlaythrough(GameSession& game)
{
    bool ok = true;
    int spokenLines = 0;
    // Click through whatever is being said, first reply each time.
    const auto talk = [&]() {
        for (int guard = 0; game.dialogue().active && !game.dialoguePaused()
             && !game.dialogue().options.empty() && guard < 64; ++guard) {
            logInfo(concat("  dialogue: ", game.dialogue().speaker, ": ", game.dialogue().text));
            game.chooseDialogueOption(0);
            ++spokenLines;
        }
        // A party screen a script opened: take what it offers.
        if (game.partySelection().active) {
            logInfo(concat("playthrough: party selection, chosen=", game.partySelection().chosen.size()));
            game.acceptPartySelection();
        }
    };
    // Let the world run, talking as it comes, until done() or the time is up.
    const auto play = [&](float seconds, const auto& done) {
        for (float t = 0.0f; t < seconds && !done(); t += 0.05f) {
            talk();
            game.update(0.05f, InputState{});
        }
        talk();
        return done();
    };
    const auto walkOrFail = [&](kotor::Vec3 target, float seconds) {
        for (int attempt = 0; attempt < 8; ++attempt) {
            talk();
            if (game.walkTo(target, seconds)) {
                return;
            }
            if (!game.dialogue().active) {
                break;
            }
        }
        talk();
        const std::size_t door = game.moveBlockingDoor();
        logError(concat("playthrough: walk blocked at ", game.controlledPosition().x, ", ",
                        game.controlledPosition().y,
                        " going to ", target.x, ", ", target.y, " outcome=",
                        static_cast<int>(game.moveOutcome()), " door=",
                        door < game.scene().entities.size() ? game.scene().entities[door].tag : "-",
                        " locked=", door < game.scene().entities.size()
                            && game.scene().entities[door].locked ? 1 : 0));
        ok = false;
    };
    // The shipped tutorial's own state variable: the conversation it selects next.
    const auto trainingStage = [&]() -> std::int64_t {
        const std::vector<std::vector<script::Value>> args{{script::Value::makeString("END_TRASK_DLG")}};
        const auto value = game.actionAsForTest(game.scriptWorld().pc, 580, args);
        return value.has_value() && !value->empty() ? value->front().asInt() : -999;
    };

    // The shipped opening of end_m01aa, as a player meets it. Trask locks himself and the
    // player in; he only moves on once the player has taken gear from the footlocker and
    // put it on, and then joins the party. The bulkhead end_door01 refuses the player:
    // its OnFailToOpen (k_pend_door01) opens only with Trask in the lead, so the party
    // leader is switched to him and he opens it.
    const std::size_t trask = game.findEntity("end_trask");
    const std::size_t locker = game.findEntity("end_locker01");
    const std::size_t bulkhead = game.findEntity("end_door01");
    const std::size_t triggerEntity = game.findEntity("end_trig02");
    constexpr std::size_t kAbsent = static_cast<std::size_t>(-1);
    if (trask == kAbsent || locker == kAbsent || bulkhead == kAbsent || triggerEntity == kAbsent) {
        logError("playthrough: end_trask, end_locker01, end_door01 or end_trig02 missing");
        ok = false;
    } else {
        play(30.0f, [] { return false; });
        logInfo(concat("playthrough: opening lines=", spokenLines, " stage=", trainingStage()));
        ok = ok && spokenLines > 0;

        walkOrFail(game.scene().entities[locker].position, 20.0f);
        talk();
        // Clicks wait out whatever still holds the controls.
        UseOutcome lockerOutcome = UseOutcome::Refused;
        const bool used = play(15.0f, [&] {
            lockerOutcome = game.useObject(locker);
            return lockerOutcome == UseOutcome::Looted || lockerOutcome == UseOutcome::Used;
        });
        const bool logged = hasEvent(game, "use end_locker01");
        logInfo(concat("playthrough: placeable end_locker01 used=", used ? 1 : 0, " outcome=",
                       static_cast<int>(lockerOutcome), " logged=", logged ? 1 : 0,
                       " pos=", game.controlledPosition().x, ", ", game.controlledPosition().y));
        ok = ok && used && logged;
        game.takeAllLoot();
        game.closeLoot();
        // Put on what the locker held, as the conversation asks.
        std::vector<std::string> gear;
        for (const InventoryItem& item : game.inventory()) {
            if (!item.equipped) {
                gear.push_back(item.resref);
            }
        }
        for (const std::string& resref : gear) {
            const bool worn = game.equipItem(resref);
            logInfo(concat("playthrough: equip ", resref, " ok=", worn ? 1 : 0));
        }

        const bool trained = play(240.0f, [&] { return trainingStage() == 9 && !game.dialogue().active; });
        logInfo(concat("playthrough: training stage=", trainingStage(), " reached=", trained ? 1 : 0));
        ok = ok && trained;

        const bool switched = play(10.0f, [&] { return game.selectLeaderNpc(0); });
        logInfo(concat("playthrough: leader switched to Trask=", switched ? 1 : 0,
                       " choices=", game.selectableLeaders().size(),
                       " member=", game.isNpcPartyMember(0) ? 1 : 0,
                       " solo=", game.soloMode() ? 1 : 0,
                       " control_locked=", game.controlLocked() ? 1 : 0,
                       " dialogue=", game.dialogue().active ? 1 : 0));
        ok = ok && switched;

        const auto bulkheadOpen = [&] { return game.scene().entities[bulkhead].open; };
        if (game.useObject(bulkhead) == UseOutcome::OutOfRange) {
            // A closed door's centre is inside its collision mesh. Walk to the
            // interaction range and require the actual click and opening below.
            if (game.moveTo(game.scene().entities[bulkhead].position, 1.5f)) {
                play(20.0f, [&] { return game.inReach(bulkhead, 3.0f) || !game.movePending(); });
            }
            const auto click = game.useObject(bulkhead);
            ok = ok && click != UseOutcome::OutOfRange && click != UseOutcome::Refused;
        }
        const bool opened = play(30.0f, [&] { return bulkheadOpen() && !game.dialogue().active; });
        logInfo(concat("playthrough: end_door01 opened=", opened ? 1 : 0, " stage=", trainingStage()));
        ok = ok && opened;
        kotor::Vec3 centre{};
        float count = 0.0f;
        for (const kotor::TriggerVolume& volume : game.scene().triggers) {
            if (volume.entity != triggerEntity) {
                continue;
            }
            for (const kotor::Vec3& vertex : volume.vertices) {
                centre = centre + vertex;
                count += 1.0f;
            }
        }
        centre = count > 0.0f ? centre * (1.0f / count) : game.scene().entities[triggerEntity].position;
        // A player clicks past the bulkhead once its leaves have finished opening: the walkmesh opens with the
        // clip, a moment after the door's flag turns.
        play(5.0f, [&] { return game.pathExists(game.controlledPosition(), centre); });
        walkOrFail(centre, 20.0f);
        const bool fired = play(2.0f, [&] { return hasEvent(game, "trigger end_trig02: enter"); });
        logInfo(concat("playthrough: trigger end_trig02 fired=", fired ? 1 : 0));
        ok = ok && fired;
        play(2.0f, [] { return false; });
        // k_pend_trig02 hands the lead back; the rest is the player's own walk.
        game.selectLeaderNpc(kNpcPlayer);
    }

    // From here the ship is walked to its exit as a player does it: stop for what is said,
    // fight what comes in range, click a door that stops the walk, pick a lock that holds.
    int kills = 0;
    std::set<std::size_t> gaveUpOn;
    const auto fightNearby = [&] {
        // The player takes a level the experience has earned from the sheet's Level Up (005af480: XP alone never does).
        if (game.levelUpPending() && !game.dialogue().active) {
            game.autoLevelUp();
        }
        for (;;) {
            std::size_t nearest = static_cast<std::size_t>(-1);
            float nearestGap = 12.0f;
            const kotor::Vec3 at = game.position();
            for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
                const kotor::Entity& entity = game.scene().entities[i];
                const float gap = std::hypot(entity.position.x - at.x, entity.position.y - at.y);
                if (entity.kind == kotor::EntityKind::Creature && entity.hostile && !entity.dead
                    && gap < nearestGap && !gaveUpOn.contains(i) && game.pathExists(at, entity.position)) {
                    nearest = i;
                    nearestGap = gap;
                }
            }
            if (nearest == static_cast<std::size_t>(-1) || game.playerDead()) {
                return;
            }
            logInfo(concat("playthrough: targeting ", nearest, " ", game.scene().entities[nearest].tag,
                           " at ", game.scene().entities[nearest].position.x, ", ", game.scene().entities[nearest].position.y));
            game.attackEntity(nearest);
            int steps = 0;
            while (steps < 1800 && !game.playerDead() && !game.scene().entities[nearest].dead) {
                talk();
                updateFighting(game);
                ++steps;
            }
            const bool dead = game.scene().entities[nearest].dead;
            logInfo(concat("playthrough: fought ", game.scene().entities[nearest].tag, " dead=", dead ? 1 : 0,
                           " playerHp=", game.playerHp(), "/", game.playerMaxHp(), " steps=", steps));
            if (dead) {
                ++kills;
            } else {
                gaveUpOn.insert(nearest);
            }
        }
    };
    const std::size_t exitDoor = game.findEntity("end_door10");
    const auto advanceTo = [&](kotor::Vec3 target) {
        for (int attempt = 0; attempt < 60; ++attempt) {
            talk();
            fightNearby();
            // The route may end at the edge of the solid door. Require a
            // reachable click and a real transition below, including its hooks.
            if ((game.walkTo(target, 30.0f) || game.moveOutcome() == GameSession::MoveOutcome::Arrived)
                && game.inReach(exitDoor, 3.0f) && !game.dialogue().active && !game.controlLocked()) {
                return true;
            }
            const std::size_t door = game.moveOutcome() == GameSession::MoveOutcome::DoorBlocked
                ? game.moveBlockingDoor() : static_cast<std::size_t>(-1);
            if (door < game.scene().entities.size() && game.scene().entities[door].locked
                && !game.dialogue().active && !game.controlLocked()) {
                // The bridge seal runs a delayed sequence on failed interaction.
                // Wait for that script as in opening_full.walk before retrying.
                if (game.scene().entities[door].tag == "end_door08") {
                    play(20.0f, [&] { return !game.scene().entities[door].locked; });
                    continue;
                }
                // end_trask01: put Trask in the lead and use his security skill.
                const bool trasked = game.selectLeaderNpc(0);
                const bool picked = game.unlockDoor(door);
                logInfo(concat("playthrough: door ", game.scene().entities[door].tag, " locked, as Trask=",
                               trasked ? 1 : 0, " picked=", picked ? 1 : 0, " stage=", trainingStage()));
                game.selectLeaderNpc(kNpcPlayer);
                // A door no skill opens is opened by clearing the room: the shipped death
                // scripts count the kills (k_pend_room5_01 and its like). Go find the fight.
                if (!picked) {
                    std::size_t nearest = static_cast<std::size_t>(-1);
                    float nearestGap = 1.0e9f;
                    const kotor::Vec3 at = game.position();
                    for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
                        const kotor::Entity& entity = game.scene().entities[i];
                        const float gap = std::hypot(entity.position.x - at.x, entity.position.y - at.y);
                        if (entity.hostile && !entity.dead && gap < nearestGap && !gaveUpOn.contains(i)) {
                            nearest = i;
                            nearestGap = gap;
                        }
                    }
                    if (nearest != static_cast<std::size_t>(-1)) {
                        logInfo(concat("playthrough: hunting ", game.scene().entities[nearest].tag, " at ",
                                       game.scene().entities[nearest].position.x, ", ",
                                       game.scene().entities[nearest].position.y));
                        if (!game.walkTo(game.scene().entities[nearest].position, 30.0f)
                            && !game.dialogue().active && nearestGap > 12.0f
                            && game.moveOutcome() != GameSession::MoveOutcome::Moving) {
                            gaveUpOn.insert(nearest);
                        }
                        talk();
                        fightNearby();
                    }
                }
            }
            play(2.0f, [] { return false; });
        }
        talk();
        const std::size_t door = game.moveBlockingDoor();
        logError(concat("playthrough: stopped at ", game.position().x, ", ", game.position().y, " going to ",
                        target.x, ", ", target.y, " outcome=", static_cast<int>(game.moveOutcome()), " door=",
                        door < game.scene().entities.size() ? game.scene().entities[door].tag : "-",
                        " stage=", trainingStage()));
        const auto& lines = game.scriptLog();
        for (std::size_t i = lines.size() > 30 ? lines.size() - 30 : 0; i < lines.size(); ++i) {
            logInfo(concat("playthrough: recent ", lines[i]));
        }
        return false;
    };

    if (exitDoor == kNoEntityIndex) {
        logError("playthrough: end_door10 missing");
        ok = false;
    } else {
        const bool atExit = advanceTo(game.scene().entities[exitDoor].position);
        logInfo(concat("playthrough: reached exit door=", atExit ? 1 : 0, " pos=", game.position().x, ", ",
                       game.position().y, " kills=", kills, " playerDead=", game.playerDead() ? 1 : 0));
        const std::string from = game.module();
        const auto click = atExit ? game.useObject(exitDoor) : UseOutcome::OutOfRange;
        const bool transitioned = click == UseOutcome::Transition && game.module() == "end_m01ab";
        logInfo(concat("playthrough: transition ", from, " -> ", game.module(), " click=",
                       static_cast<int>(click), " ok=", transitioned ? 1 : 0));
        ok = ok && atExit && transitioned;
    }
    ok = ok && kills > 0;

    const std::filesystem::path savePath =
        std::filesystem::temp_directory_path() / "kotor_engine_playthrough.save";
    if (!game.save(savePath)) {
        logError("playthrough: save failed");
        ok = false;
    } else {
        GameSession restored(game.installPath(), "end_m01aa");
        if (!restored.load(savePath)) {
            logError("playthrough: load failed");
            ok = false;
        } else {
            const float dx = restored.position().x - game.position().x;
            const float dy = restored.position().y - game.position().y;
            const bool same = std::fabs(dx) < 0.001f && std::fabs(dy) < 0.001f
                && restored.module() == game.module();
            logInfo(concat("playthrough: save/load module=", restored.module(),
                           " same=", same ? 1 : 0));
            ok = ok && same;
        }
    }

    while (game.elapsedSeconds() < 1800.0f) {
        game.update(0.05f, InputState{});
    }
    logInfo(concat("playthrough: simulated ", game.elapsedSeconds(), " s, events=",
                   game.combatLog().size()));
    logInfo(ok ? "playthrough: PASS" : "playthrough: FAIL");
    return ok ? 0 : 12;
}

int runLandmarkTest(GameSession& game)
{
    bool ok = true;
    const auto close = [](float a, float b, float eps = 0.01f) {
        return std::fabs(a - b) <= eps;
    };
    const auto closeAngle = [](float a, float b, float eps = 0.001f) {
        const float twoPi = 6.28318530717958647692f;
        float delta = a - b;
        while (delta > 3.14159265358979323846f) {
            delta -= twoPi;
        }
        while (delta < -3.14159265358979323846f) {
            delta += twoPi;
        }
        return std::fabs(delta) <= eps;
    };
    const auto check = [&](const char* tag, kotor::Vec3 expected, float expectedBearing, bool checkBearing) {
        const std::size_t index = game.findEntity(tag);
        if (index == static_cast<std::size_t>(-1)) {
            logError(concat("landmark ", tag, ": missing"));
            ok = false;
            return;
        }
        const kotor::Entity& entity = game.scene().entities[index];
        const bool posOk = close(entity.position.x, expected.x) && close(entity.position.y, expected.y)
            && close(entity.position.z, expected.z);
        const bool bearingOk = !checkBearing || closeAngle(entity.bearing, expectedBearing);
        logInfo(concat("landmark ", tag, " pos=(", entity.position.x, ", ", entity.position.y, ", ",
                       entity.position.z, ") bearing=", entity.bearing, " pos_ok=", posOk ? 1 : 0,
                       " bearing_ok=", bearingOk ? 1 : 0));
        ok = ok && posOk && bearingOk;
    };

    check("end_trask", {22.883694f, 20.610802f, -1.2750006f}, -2.7488658f, true);
    check("end_door05", {46.574902f, 50.813400f, -1.3157600f}, 0.0f, true);
    check("end_locker01", {10.795940f, 21.870289f, -1.1049995f}, 3.1414495f, true);

    const std::size_t door = game.findEntity("end_door10");
    if (door == static_cast<std::size_t>(-1)) {
        logError("landmark end_door10: missing");
        ok = false;
    } else {
        const kotor::Entity& entity = game.scene().entities[door];
        const bool linkOk = entity.linkedModule == "end_m01ab" && entity.linkedTo == "from_01a";
        logInfo(concat("landmark end_door10 link=", entity.linkedModule, "/", entity.linkedTo,
                       " ok=", linkOk ? 1 : 0));
        ok = ok && linkOk;
    }

    const kotor::Vec3 entry = game.scene().entry;
    const bool entryOk = close(entry.x, 15.4248f) && close(entry.y, 20.1215f) && close(entry.z, -1.275f);
    logInfo(concat("landmark entry pos=(", entry.x, ", ", entry.y, ", ", entry.z,
                   ") ok=", entryOk ? 1 : 0));
    ok = ok && entryOk;

    logInfo(ok ? "landmark test: PASS" : "landmark test: FAIL");
    return ok ? 0 : 9;
}

bool scriptLogHas(const GameSession& game, const std::string& needle)
{
    for (const std::string& line : game.scriptLog()) {
        if (line.find(needle) != std::string::npos) {
            return true;
        }
    }
    return false;
}

int runScriptTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("script test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };

    std::size_t hookCount = 0;
    std::size_t entitiesWithHooks = 0;
    for (const kotor::Entity& entity : game.scene().entities) {
        if (!entity.scripts.empty()) {
            ++entitiesWithHooks;
            hookCount += entity.scripts.size();
        }
    }
    logInfo(concat("script test: hooks=", hookCount, " entities=", entitiesWithHooks,
                   " scene_hooks=", game.scene().scripts.size(),
                   " runs=", game.scriptLog().size()));
    check(hookCount > 0 && !game.scene().scripts.empty(), "hooks_loaded");
    check(scriptLogHas(game, "script k_pdan_trask_9"), "trask_spawn_ran");
    check(scriptLogHas(game, "script k_pend_area01"), "area_enter_ran");
    check(scriptLogHas(game, "script k_def_spawn01") || scriptLogHas(game, "script k_hen_spawn01"),
          "creature_spawn_ran");

    // Trigger enter: teleport into the shipped end_trig02 polygon.
    const std::size_t triggerEntity = game.findEntity("end_trig02");
    if (triggerEntity == static_cast<std::size_t>(-1)) {
        logError("script test: end_trig02 missing");
        return 9;
    }
    kotor::Vec3 centre{};
    float count = 0.0f;
    for (const kotor::TriggerVolume& volume : game.scene().triggers) {
        if (volume.entity != triggerEntity) {
            continue;
        }
        for (const kotor::Vec3& vertex : volume.vertices) {
            centre = centre + vertex;
            count += 1.0f;
        }
    }
    if (count > 0.0f) {
        centre = centre * (1.0f / count);
    } else {
        centre = game.scene().entities[triggerEntity].position;
    }
    game.setPositionForTest(centre);
    game.update(1.0f / 60.0f, InputState{});
    check(scriptLogHas(game, "script k_pend_trig02"), "trigger_script_ran");

    // Heartbeat: the module advances one 6 s beat.
    for (int tick = 0; tick < 130; ++tick) {
        game.update(0.05f, InputState{});
    }
    check(scriptLogHas(game, "hook ScriptHeartbeat"), "heartbeat_hook_ran");
    // A creature beats every 3.0 to 4.199 s (004eb6e0: 3000 + rand() % 1200 ms), not every 6 s:
    // over 30 s the busiest creature with a tag of its own beats 7 to 11 times (6 s would allow 6).
    {
        std::map<std::string, int> beats;
        for (int tick = 0; tick < 600; ++tick) {
            const std::size_t before = game.scriptLog().size();
            game.update(0.05f, InputState{});
            const std::vector<std::string>& log = game.scriptLog();
            for (std::size_t i = before < log.size() ? before : log.size(); i < log.size(); ++i) {
                const std::string prefix = "hook ScriptHeartbeat ";
                if (log[i].rfind(prefix, 0) == 0) {
                    ++beats[log[i].substr(prefix.size(), log[i].find(" -> ") - prefix.size())];
                }
            }
        }
        int busiest = 0;
        for (const auto& entry : beats) {
            int sharing = 0;
            for (const kotor::Entity& entity : game.scene().entities) {
                sharing += entity.tag == entry.first ? 1 : 0;
            }
            logInfo(concat("script test: heartbeats ", entry.first, " ", entry.second, " over ", sharing));
            if (sharing == 1) {
                busiest = std::max(busiest, entry.second);
            }
        }
        logInfo(concat("script test: busiest creature heartbeat count over 30 s = ", busiest));
        check(busiest >= 7 && busiest <= 11, "creature_heartbeat_interval");
    }

    // Door interaction hook: end_door16 carries a shipped OnOpen script.
    check(game.runHookForTest("OnOpen", "end_door16"), "door_hook_ran");
    check(scriptLogHas(game, "hook OnOpen end_door16"), "door_hook_logged");
    check(scriptLogHas(game, "script k_pend_door16 status=returned"), "door_script_ran");
    game.endDialogue();

    // Area enter with a real entering object. GetIsPC must be 1 for the script
    // to take its player branch.
    game.runScript("k_pend_area01", game.scriptWorld().pc, game.scriptWorld().pc,
                   game.scriptWorld().pc, game.scriptWorld().pc);
    check(scriptLogHas(game, "script k_pend_area01 status=returned"), "pc_branch_ran");

    // Death hook: run the shipped hostile to death and confirm ScriptDeath.
    const std::size_t hostile = firstHostile(game);
    if (hostile != static_cast<std::size_t>(-1)) {
        kotor::Vec3 spawn = game.scene().entities[hostile].position;
        spawn.x += 1.0f;
        game.setPositionForTest(spawn);
        dismissDialogue(game);
        game.attackNearestHostile();
        int steps = 0;
        bool interrupted = false;
        while (steps < 3600 && !game.playerDead() && !game.scene().entities[hostile].dead) {
            // end_cut04 interrupts the fight. Let its dialogue scripts run before clicking the soldier again.
            if (game.dialogue().active) {
                interrupted = true;
                if (!game.dialoguePaused() && !game.dialogueLineSpeaking() && !game.dialogue().options.empty()) {
                    game.chooseDialogueOption(0);
                }
            } else if (interrupted && !game.controlLocked() && !game.scriptPauseActive() && !game.moviePlaying()
                       && game.controlledQueueSize() == 0 && game.scene().entities[hostile].hostile) {
                game.attackEntity(hostile);
                interrupted = false;
            }
            game.update(1.0f / 60.0f, InputState{});
            ++steps;
        }
        logInfo(concat("script test: fight steps=", steps, " player_dead=", game.playerDead() ? 1 : 0,
                       " hostile=", game.scene().entities[hostile].tag,
                       " hostile_hp=", game.scene().entities[hostile].hitPoints,
                       " still_hostile=", game.scene().entities[hostile].hostile ? 1 : 0));
        check(game.scene().entities[hostile].dead, "hostile_died");
        check(scriptLogHas(game, "hook ScriptDeath"), "death_hook_ran");
        // GetFirst/NextObjectInShape never returns an object GetIsObjectValid rejects: the shipped loops end on the
        // first invalid object, so a dead creature returned mid-list would end a nested iteration early (k_ai_master
        // then hits the VM step budget).
        {
            const std::uint32_t pc = game.scriptWorld().pc;
            const std::uint32_t corpse = game.objectForEntityIndex(hostile);
            const auto where = game.actionAsForTest(pc, 213, {{script::Value::makeObject(pc)}});
            bool sawCorpse = false;
            bool sawInvalid = false;
            int visited = 0;
            if (where.has_value() && !where->empty()) {
                const auto shape = [&](std::uint16_t id) {
                    return game.actionAsForTest(
                        pc, id,
                        {{script::Value::makeInt(4)},
                         {script::Value::makeFloat(200.0)},
                         {where->front()},
                         {script::Value::makeInt(0)},
                         {script::Value::makeInt(1)},
                         {script::Value::makeFloat(0.0), script::Value::makeFloat(0.0), script::Value::makeFloat(0.0)}});
                };
                auto found = shape(128);
                while (found.has_value() && !found->empty() && found->front().integer != script::kObjectInvalid
                       && visited < 1000) {
                    const std::uint32_t id = static_cast<std::uint32_t>(found->front().integer);
                    sawCorpse = sawCorpse || id == corpse;
                    sawInvalid = sawInvalid || !game.scriptWorld().valid(id);
                    ++visited;
                    found = shape(129);
                }
            }
            logInfo(concat("script test: shape visited=", visited));
            check(visited > 0 && visited < 1000, "shape_loop_ends");
            check(!sawCorpse && !sawInvalid, "shape_skips_invalid");
        }
    }

    // Dialogue conditions: the shipped DLG has 19 StartingList.Active entries.
    dismissDialogue(game);
    if (!game.startDialogue("end_trask")) {
        logError("script test: Trask dialogue did not start");
        return 10;
    }
    bool conditionSeen = false;
    std::string selected;
    for (const std::string& line : game.scriptLog()) {
        if (line.find("dialogue condition k_pend_trask00") != std::string::npos) {
            conditionSeen = true;
        }
        // The first start is the one k_pend_trask00 decides: End_TraskTalk is still
        // 0. A shipped script may have opened this conversation before this point,
        // and k_pend_traskinc on entry 54 then moves later starts to other links.
        if (line.rfind("dialogue start end_trask01", 0) == 0) {
            logInfo(concat("script test: ", line));
            if (selected.empty()) {
                selected = line;
            }
        }
    }
    check(conditionSeen, "dialogue_condition_ran");
    check(selected.find("entry=54") != std::string::npos, "dialogue_selected_54");
    logInfo(concat("script test: ", selected));
    game.endDialogue();

    logInfo(ok ? "script test: PASS" : "script test: FAIL");
    return ok ? 0 : 11;
}

int runRulesTest(GameSession& game)
{
    const Rules& rules = game.rules();
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("rules test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    if (!rules.loaded()) {
        logError(concat("rules test: ", rules.error()));
        return 9;
    }
    const CharacterSheet soldier = rules.createCharacter(0, 1);
    logInfo(concat("rules test: level(999)=", rules.levelForXp(999), " level(1000)=",
                   rules.levelForXp(1000), " xp(2)=", rules.xpForLevel(2)));
    logInfo(concat("rules test: soldier hp=", soldier.maxHp, " bab=",
                   rules.baseAttackBonus(0, 1), " fort=", rules.savingThrow(0, 1, 0),
                   " skills=", soldier.skillPoints, " feats=", soldier.featPoints,
                   " ac=", rules.armorClass(soldier), " attack=", rules.attackBonus(soldier)));
    check(rules.className(0) == "Soldier", "class_soldier");
    check(rules.classHitDie(0) == 10, "hit_die_10");
    check(rules.baseAttackBonus(0, 1) == 1, "bab_1");
    check(rules.savingThrow(0, 1, 0) == 2, "fort_2");
    check(soldier.maxHp == 12, "hp_12");
    // Level 1 awards four times (SkillPointBase/2 + INT mod), at least 4.
    check(soldier.skillPoints == 4, "skill_points_4");
    check(soldier.featPoints == 1, "feat_points_1");
    check(rules.levelForXp(0) == 1, "level_0");
    check(rules.levelForXp(999) == 1, "level_999");
    check(rules.levelForXp(1000) == 2, "level_1000");
    check(rules.xpForLevel(2) == 1000, "xp_level_2");
    check(rules.equipSlotFor(2) == 4, "long_sword_slot_4");
    check(rules.armorClass(soldier) == 12, "ac_12");
    check(rules.attackBonus(soldier) == 4, "attack_4");
    check(!rules.canTakeFeat(soldier, 1), "feat_prereq_refused");
    check(game.learnFeat(3), "learn_feat");
    check(game.character().feats.contains(3), "feat_added");
    check(!game.learnFeat(3), "duplicate_feat_refused");
    check(game.learnPower(6), "learn_power");
    check(game.character().powers.contains(6), "power_added");

    logInfo(ok ? "rules test: PASS" : "rules test: FAIL");
    return ok ? 0 : 10;
}

int runSystemsTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("systems test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    const std::size_t inventoryBefore = game.inventory().size();
    check(game.addJournalEntry("s6_test", 1), "journal_added");
    check(game.journalState("s6_test") == 1, "journal_state");
    check(game.removeJournalEntry("s6_test"), "journal_removed");
    check(game.journalState("s6_test") == 0, "journal_removed_state");

    const std::size_t journalBefore = game.journalSize();
    script::Vm dummy({});
    std::vector<std::vector<script::Value>> journalArgs = {
        {script::Value::makeString("s6_script_journal")}, {script::Value::makeInt(1)}};
    game.action(367, journalArgs, game.scriptWorld(), dummy);
    logInfo(concat("systems test: journal ", journalBefore, " -> ", game.journalSize()));
    check(game.journalSize() > journalBefore, "script_journal");
    check(game.journalState("s6_script_journal") == 1, "script_journal_state");

    const std::int32_t xpBeforeScript = game.character().xp;
    game.runScript("k_act_com31", game.scriptWorld().pc, game.scriptWorld().pc,
                   game.scriptWorld().pc, game.scriptWorld().pc);
    check(game.character().xp > xpBeforeScript, "script_xp");

    const std::int32_t goldBefore = game.gold();
    std::vector<std::vector<script::Value>> goldArgs = {
        {script::Value::makeObject(game.scriptWorld().pc)}, {script::Value::makeInt(200)}};
    game.action(322, goldArgs, game.scriptWorld(), dummy);
    logInfo(concat("systems test: gold ", goldBefore, " -> ", game.gold()));
    check(game.gold() > goldBefore, "script_gold");

    const std::int32_t levelBefore = game.character().level;
    game.giveXp(1000);
    check(game.character().xp >= 1000, "xp_granted");
    check(game.character().level == levelBefore && game.levelUpPending(), "level_waits_for_the_screen"); // 005af480
    game.applyLevelUp();
    check(game.character().level > levelBefore, "level_up");
    logInfo(concat("systems test: xp=", game.character().xp, " level=",
                   game.character().level, " hp=", game.playerHp(), "/", game.playerMaxHp()));

    check(game.addInventoryItem("w_lngswrd_001", 2, 1), "item_added");
    check(game.inventory().size() == inventoryBefore + 1, "inventory_count");
    check(game.equipItem("w_lngswrd_001"), "item_equipped");
    bool equipped = false;
    for (const InventoryItem& item : game.inventory()) {
        if (item.resref == "w_lngswrd_001" && item.equipped) {
            equipped = true;
        }
    }
    check(equipped, "equipped_state");
    check(game.removeInventoryItem("w_lngswrd_001"), "item_removed");
    check(game.inventory().size() == inventoryBefore, "inventory_after_remove");
    check(game.addInventoryItem("w_lngswrd_001", 2, 1), "item_readded");

    check(game.addPartyMember("Carth"), "party_joined");
    bool partyFound = false;
    for (const std::string& tag : game.partyTags()) {
        if (tag == "Carth") {
            partyFound = true;
        }
    }
    check(partyFound, "party_roster");
    check(game.removePartyMember("Carth"), "party_left");
    check(game.addPartyMember("Carth"), "party_rejoined");

    // A shipped action script that creates items and writes a global.
    game.runScript("k_pend_traskdl50", game.scriptWorld().pc, game.scriptWorld().pc,
                   game.scriptWorld().pc, game.scriptWorld().pc);
    check(scriptLogHas(game, "script k_pend_traskdl50 status=returned"), "action_script_ran");
    const bool globalWritten = !game.scriptWorld().globals.empty();
    check(globalWritten, "script_global_written");
    check(game.learnFeat(3), "learn_feat");
    check(game.learnPower(6), "learn_power");

    // Body armour: retail re-makes the body when the Body slot changes (00697610 reads the armour's
    // BodyVariation and TextureVar), so the avatar's model follows the equip at once, in the same mesh slot.
    game.setThirdPerson(true);
    const kotor::BodyVariant armour = kotor::armorBodyVariant(game.install(), "g_a_class5001");
    const std::size_t avatar = game.playerEntity();
    const auto bodySlot = [](const kotor::Scene& scene, std::size_t entity) {
        for (std::size_t i = 0; i < scene.entityMeshes.size(); ++i) {
            if (scene.entityMeshes[i].entity == entity && !scene.entityMeshes[i].attachModel) {
                return i;
            }
        }
        return scene.entityMeshes.size();
    };
    check(armour.variation >= 1 && avatar < game.scene().entities.size(), "armour_variant_and_avatar");
    if (armour.variation >= 1 && avatar < game.scene().entities.size()) {
        const std::string bareModel = game.scene().entities[avatar].model;
        const std::size_t meshCount = game.scene().entityMeshes.size();
        const std::size_t slot = bodySlot(game.scene(), avatar);
        const std::uint64_t bareUid = slot < meshCount ? game.scene().entityMeshes[slot].uid : 0u;
        const std::shared_ptr<kotor::Mdl> bareMesh = slot < meshCount ? game.scene().entityMeshes[slot].model : nullptr;
        const std::uint32_t revision = game.scene().meshRevision;
        check(game.giveItem("g_a_class5001", game.scriptWorld().pc) != script::kObjectInvalid, "armour_given");
        check(game.equipItem("g_a_class5001"), "armour_equipped");
        const kotor::Entity& dressed = game.scene().entities[avatar];
        logInfo(concat("systems test: body ", bareModel, " -> ", dressed.model, " variation ",
                       dressed.bodyVariant.variation, " texture ", dressed.bodyVariant.texture));
        check(dressed.bodyVariant == armour && game.wornBodyVariant() == armour, "armour_body_variant");
        check(dressed.model != bareModel && !dressed.model.empty(), "armour_body_model");
        check(game.scene().entityMeshes.size() == meshCount && bodySlot(game.scene(), avatar) == slot,
              "armour_keeps_mesh_slots");
        // A new uid: the renderers upload the new body (and the ray tracer builds its BLAS) instead of keeping the old.
        check(slot < meshCount && game.scene().entityMeshes[slot].uid != bareUid
                  && game.scene().entityMeshes[slot].model != nullptr
                  && game.scene().entityMeshes[slot].model != bareMesh && game.scene().entityMeshes[slot].visible,
              "armour_body_mesh_rebuilt");
        check(game.scene().meshRevision != revision, "armour_bumps_mesh_revision");
    }

    const std::filesystem::path savePath =
        std::filesystem::temp_directory_path() / "kotor_engine_s6_systems.save";
    game.scriptWorld().setLocal(game.scriptWorld().pc, "s6_local",
                                script::Value::makeInt(7));
    check(game.save(savePath), "save_written");
    GameSession restored(game.installPath(), game.module());
    check(restored.load(savePath), "save_loaded");
    check(restored.character().xp == game.character().xp, "xp_roundtrip");
    check(restored.character().level == game.character().level, "level_roundtrip");
    check(restored.character().feats.contains(3), "feat_roundtrip");
    check(restored.character().powers.contains(6), "power_roundtrip");
    check(restored.inventory().size() == game.inventory().size(), "inventory_roundtrip");
    check(restored.partyTags().size() == game.partyTags().size(), "party_roundtrip");
    check(restored.module() == game.module(), "module_roundtrip");
    const script::Value local = restored.scriptWorld().getLocal(
        restored.scriptWorld().pc, "s6_local", script::ValueType::Int);
    check(local.integer == 7, "local_roundtrip");
    // --save/--load: the avatar exists (default body) before the saved inventory comes back; it wears the armour.
    {
        GameSession dressed(game.installPath(), game.module());
        dressed.setThirdPerson(true);
        const bool loaded = dressed.load(savePath);
        const std::size_t body = dressed.playerEntity();
        check(loaded && body < dressed.scene().entities.size()
                  && dressed.scene().entities[body].bodyVariant == armour
                  && dressed.scene().entities[body].model == game.scene().entities[game.playerEntity()].model,
              "armour_body_after_load");
    }

    logInfo(ok ? "systems test: PASS" : "systems test: FAIL");
    return ok ? 0 : 10;
}

int runMerchantTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("merchant test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    check(!game.merchants().empty(), "stores_loaded");
    check(game.merchants().size() == 7, "seven_stores");
    if (game.merchants().empty()) {
        return 9;
    }
    std::size_t merchantIndex = static_cast<std::size_t>(-1);
    for (std::size_t i = 0; i < game.merchants().size(); ++i) {
        if (game.merchants()[i].resref == "keblastore") {
            merchantIndex = i;
            break;
        }
    }
    if (merchantIndex == static_cast<std::size_t>(-1)) {
        merchantIndex = 0;
    }
    const MerchantState merchant = game.merchants()[merchantIndex];
    logInfo(concat("merchant test: store ", merchant.resref, " stock=", merchant.stock.size(),
                   " markup=", merchant.markUp, " markdown=", merchant.markDown,
                   " flag=", merchant.buySellFlag));
    check(merchant.stock.size() >= 40, "stock_41");
    check(merchant.buySellFlag == 3, "buy_and_sell");
    if (!game.openStore(merchant.entity)) {
        logError("merchant test: open failed");
        return 10;
    }
    check(game.activeMerchant() >= 0, "store_open");

    std::size_t stockIndex = static_cast<std::size_t>(-1);
    for (std::size_t i = 0; i < merchant.stock.size(); ++i) {
        if (!merchant.stock[i].infinite && merchant.stock[i].item.cost > 0) {
            stockIndex = i;
            break;
        }
    }
    if (stockIndex == static_cast<std::size_t>(-1)) {
        stockIndex = 0;
    }
    const MerchantStockItem stock = game.merchants()[merchantIndex].stock[stockIndex];
    const std::int32_t buyPrice = game.buyPrice(stockIndex);
    logInfo(concat("merchant test: stock ", stock.item.resref, " cost=", stock.item.cost,
                   " buy=", buyPrice, " remaining=", stock.remaining));
    check(stock.item.cost > 0, "item_cost");
    check(buyPrice == std::max<std::int32_t>(1, stock.item.cost * merchant.markUp / 100),
          "buy_price_math");

    script::Vm dummy({});
    std::vector<std::vector<script::Value>> goldArgs = {
        {script::Value::makeObject(game.scriptWorld().pc)}, {script::Value::makeInt(5000)}};
    game.action(322, goldArgs, game.scriptWorld(), dummy);
    const std::int32_t goldBefore = game.gold();
    const std::size_t inventoryBefore = game.inventory().size();
    check(game.buyMerchantItem(stockIndex), "buy_item");
    check(game.gold() == goldBefore - buyPrice, "buy_gold");
    // A store has no purse (UTM has no gold field and K1 has no store-gold call).
    check(game.merchants()[merchantIndex].gold == 0, "store_has_no_gold");
    check(game.inventory().size() == inventoryBefore + 1, "buy_inventory");
    game.character().inventory.back().identified = false;
    const std::int32_t goldBeforeIdentify = game.gold();
    check(game.identifyInventoryItem(game.inventory().size() - 1), "identify_item");
    check(game.character().inventory.back().identified, "identified");
    check(game.gold() == goldBeforeIdentify, "identify_is_free");
    if (!stock.infinite) {
        check(game.merchants()[merchantIndex].stock[stockIndex].remaining == stock.remaining - 1,
              "buy_stock_decrement");
    }

    const std::filesystem::path savePath =
        std::filesystem::temp_directory_path() / "kotor_engine_s7_merchant.save";
    check(game.save(savePath), "save_written");
    {
        GameSession restored(game.installPath(), game.module());
        check(restored.load(savePath), "save_loaded");
        std::int32_t restoredRemaining = -1;
        for (const MerchantState& restoredMerchant : restored.merchants()) {
            if (restoredMerchant.resref == merchant.resref
                && stockIndex < restoredMerchant.stock.size()) {
                restoredRemaining = restoredMerchant.stock[stockIndex].remaining;
            }
        }
        check(restoredRemaining == game.merchants()[merchantIndex].stock[stockIndex].remaining,
              "stock_roundtrip");
        check(restored.gold() == game.gold(), "gold_roundtrip");
        check(restored.inventory().size() == game.inventory().size(), "inventory_roundtrip");
        check(!restored.inventory().empty() && restored.inventory().back().identified,
              "identified_roundtrip");
    }

    const std::int32_t goldAfterBuy = game.gold();
    const std::int32_t sellExpected = std::max<std::int32_t>(
        1, stock.item.cost * merchant.markDown / 100);
    check(game.sellPrice(game.inventory().size() - 1) == sellExpected, "sell_price_math");
    check(game.sellInventoryItem(game.inventory().size() - 1), "sell_item");
    check(game.gold() > goldAfterBuy, "sell_gold");
    check(game.inventory().size() == inventoryBefore, "sell_inventory");
    game.closeStore();
    logInfo(ok ? "merchant test: PASS" : "merchant test: FAIL");
    return ok ? 0 : 11;
}

namespace {

// Encounters spawn when the player enters their volume. Puts the player at the
// volume's centroid (else its first spawn point) and ticks until it has noticed.
bool enterEncounterVolume(GameSession& game, std::size_t volumeIndex)
{
    const kotor::EncounterVolume& volume = game.scene().encounters[volumeIndex];
    kotor::Vec3 centre{};
    for (const kotor::Vec3& vertex : volume.vertices) {
        centre = centre + vertex;
    }
    if (!volume.vertices.empty()) {
        centre = centre * (1.0f / static_cast<float>(volume.vertices.size()));
    }
    for (int attempt = 0; attempt < 2; ++attempt) {
        game.setPositionForTest(attempt == 0 || volume.spawnPoints.empty()
                                    ? centre
                                    : volume.spawnPoints.front().position);
        for (int tick = 0; tick < 4; ++tick) {
            game.update(0.05f, InputState{});
            if (game.encounters()[volumeIndex].triggered) {
                return true;
            }
        }
    }
    return false;
}

// AIUpdate 00593fb0 spawns one creature of the spawn list per update (00591ca0): tick until the list is empty.
void finishEncounterWave(GameSession& game, std::size_t volumeIndex)
{
    for (int tick = 0; tick < 64 && !game.encounters()[volumeIndex].pending.empty(); ++tick) {
        game.update(0.05f, InputState{});
    }
}

} // namespace

int runEncounterTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("encounter test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    logInfo(concat("encounter test: volumes=", game.scene().encounters.size(),
                   " states=", game.encounters().size()));
    check(game.scene().encounters.size() >= 4, "volume_count");
    std::int32_t atLoad = 0;
    for (const EncounterState& state : game.encounters()) {
        atLoad += state.spawnedCount;
    }
    // Retail spawns on entry: nothing may exist before the player walks in.
    check(atLoad == 0, "no_spawn_before_entry");
    std::size_t volumeIndex = static_cast<std::size_t>(-1);
    for (std::size_t i = 0; i < game.scene().encounters.size(); ++i) {
        const kotor::EncounterTemplate& data = game.scene().encounters[i].templateData;
        if (data.active && !data.creatures.empty() && !game.scene().encounters[i].spawnPoints.empty()) {
            volumeIndex = i;
            break;
        }
    }
    if (volumeIndex == static_cast<std::size_t>(-1)) {
        logError("encounter test: no usable volume");
        return 9;
    }
    const kotor::EncounterTemplate& data = game.scene().encounters[volumeIndex].templateData;
    // 005935d0: the budget picks up to MaxCreatures, PadOutCreatureCount (00590b10) tops up to RecCreatures.
    const std::int32_t expected = data.recCreatures;
    check(enterEncounterVolume(game, volumeIndex), "entry_triggers_spawn");
    // The update that saw the entry picked the wave and spawned its first creature only (00591ca0 per AI update).
    const std::size_t waiting = game.encounters()[volumeIndex].pending.size();
    logInfo(concat("encounter test: first update spawned=", game.encounters()[volumeIndex].spawnedCount,
                   " waiting=", waiting));
    check(game.encounters()[volumeIndex].spawnedCount == 1, "one_creature_per_update");
    if (waiting > 0) {
        game.update(0.05f, InputState{});
        check(game.encounters()[volumeIndex].spawnedCount == 2
                  && game.encounters()[volumeIndex].pending.size() == waiting - 1,
              "next_update_spawns_the_next");
    }
    finishEncounterWave(game, volumeIndex);
    std::int32_t total = 0;
    std::size_t firstEntity = static_cast<std::size_t>(-1);
    for (const EncounterState& state : game.encounters()) {
        total += state.spawnedCount;
        if (firstEntity == static_cast<std::size_t>(-1) && !state.entities.empty()) {
            firstEntity = state.entities.front();
        }
    }
    logInfo(concat("encounter test: spawned=", total, " expected=", expected));
    check(total > 0, "creatures_spawned");
    bool anySingle = false;
    for (const kotor::EncounterCreature& creature : data.creatures) {
        anySingle = anySingle || creature.singleSpawn;
    }
    check(game.encounters()[volumeIndex].spawnedCount >= 1, "retail_spawn_count");
    check(anySingle || game.encounters()[volumeIndex].spawnedCount >= expected, "retail_spawn_count_reaches_rec");
    check(data.maxCreatures <= 0
              || game.encounters()[volumeIndex].spawnedCount <= std::max(data.maxCreatures, data.recCreatures),
          "retail_spawn_count_within_max");
    if (firstEntity == static_cast<std::size_t>(-1)
        || firstEntity >= game.scene().entities.size()) {
        logError("encounter test: no spawned entity");
        return 10;
    }
    const kotor::Entity& entity = game.scene().entities[firstEntity];
    bool hasMesh = false;
    for (const kotor::EntityMesh& mesh : game.scene().entityMeshes) {
        if (mesh.entity == firstEntity) {
            hasMesh = true;
            break;
        }
    }
    logInfo(concat("encounter test: first ", entity.tag, " hp=", entity.hitPoints,
                   " hostile=", entity.hostile ? 1 : 0, " mesh=", hasMesh ? 1 : 0));
    check(entity.hostile, "spawned_hostile");
    check(hasMesh, "spawned_mesh");
    check(entity.hitPoints > 0, "spawned_hp");
    logInfo(ok ? "encounter test: PASS" : "encounter test: FAIL");
    return ok ? 0 : 11;
}

int runEncounterResetTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("encounter reset test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    std::size_t target = static_cast<std::size_t>(-1);
    for (std::size_t i = 0; i < game.encounters().size(); ++i) {
        const EncounterState& state = game.encounters()[i];
        const kotor::EncounterTemplate& data = game.scene().encounters[i].templateData;
        if (data.reset && data.active && !data.creatures.empty() && state.resetTime > 0.0f
            && state.respawnsRemaining != 0 && !game.scene().encounters[i].spawnPoints.empty()) {
            target = i;
            break;
        }
    }
    if (target == static_cast<std::size_t>(-1)) {
        logError("encounter reset test: no resettable encounter");
        return 9;
    }
    // Retail wakes a wiped encounter only for SpawnOption 1 with Reset (00593fb0 reads both); a Reset
    // encounter of the other option stays inactive for good. Run the timer rule on the real encounter
    // with that option, and check the other option's wipe on a copy of the state below.
    const std::int32_t realOption = game.scene().encounters[target].templateData.spawnOption;
    game.scene().encounters[target].templateData.spawnOption = 1;
    check(!game.encounters()[target].spawned, "idle_until_entry");
    check(enterEncounterVolume(game, target), "entry_spawns");
    finishEncounterWave(game, target);
    const EncounterState before = game.encounters()[target];
    logInfo(concat("encounter reset test: volume=", target, " spawned=", before.spawnedCount,
                   " reset_time=", before.resetTime, " respawns=", before.respawnsRemaining));
    for (const std::size_t entity : before.entities) {
        if (entity < game.scene().entities.size()) {
            game.scene().entities[entity].dead = true;
        }
    }
    for (int i = 0; i < 600; ++i) {
        game.update(0.08f, InputState{});
    }
    const EncounterState& after = game.encounters()[target];
    bool alive = false;
    for (const std::size_t entity : after.entities) {
        if (entity < game.scene().entities.size() && !game.scene().entities[entity].dead) {
            alive = true;
        }
    }
    logInfo(concat("encounter reset test: spawned ", before.spawnedCount, " -> ",
                   after.spawnedCount, " alive=", alive ? 1 : 0));
    check(after.spawnedCount > before.spawnedCount, "respawned");
    check(alive, "respawn_alive");
    logInfo(concat("encounter reset test: data SpawnOption was ", realOption));
    // The wipe of an encounter that is not SpawnOption 1: inactive afterwards and never woken.
    game.scene().encounters[target].templateData.spawnOption = 0;
    for (const std::size_t entity : after.entities) {
        if (entity < game.scene().entities.size()) {
            game.scene().entities[entity].dead = true;
        }
    }
    game.update(0.08f, InputState{});
    check(!game.scene().encounters[target].templateData.active, "wipe_makes_inactive");
    const std::int32_t countAtWipe = game.encounters()[target].spawnedCount;
    for (int i = 0; i < 600; ++i) {
        game.update(0.08f, InputState{});
    }
    check(game.encounters()[target].spawnedCount == countAtWipe, "no_respawn_without_option_1");
    logInfo(ok ? "encounter reset test: PASS" : "encounter reset test: FAIL");
    return ok ? 0 : 10;
}

int runPartyTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("party test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    const std::size_t carth = game.findEntity("Carth");
    if (carth == static_cast<std::size_t>(-1)) {
        logError("party test: Carth missing");
        return 9;
    }
    check(game.addPartyMember("Carth"), "join");
    // The Endar Spire has a second Carth, an actor of its cutscenes. These checks are about the one in the party.
    const auto partyCarth = [&] { return game.bodyOfObject(game.partyObjects().back()); };
    check(game.companions().size() == 1, "companion_sheet");
    if (!game.companions().empty()) {
        const CompanionState& companion = game.companions().front();
        logInfo(concat("party test: ", companion.tag, " name=", companion.sheet.name,
                       " hp=", companion.sheet.hp, "/", companion.sheet.maxHp,
                       " level=", companion.sheet.level));
        check(!companion.sheet.name.empty(), "companion_name");
        check(companion.sheet.maxHp > 0, "companion_hp");
    }
    const std::int32_t xpBefore = game.character().xp;
    // A companion starts from its template's level, not from the PC's XP.
    const std::int32_t companionXpBefore =
        game.companions().empty() ? 0 : game.companions().front().sheet.xp;
    game.giveXp(1000);
    check(game.character().xp == xpBefore + 1000, "pc_full_xp");
    if (!game.companions().empty()) {
        logInfo(concat("party test: companion xp=", game.companions().front().sheet.xp));
        check(game.companions().front().sheet.xp == companionXpBefore + 800,
              "companion_80_percent");
    }
    game.selectCompanion(0);
    check(game.selectedCompanion() == 0, "selected");
    check(game.partyLeaderTag() == "Carth", "leader_selected");
    game.setPartyLeader("PC");
    check(game.partyLeaderTag() == "PC", "leader_back_to_pc");
    {
        const std::size_t carthEntity = partyCarth();
        const kotor::Vec3 start = game.scene().entities[carthEntity].position;
        game.setPositionForTest({start.x + 8.0f, start.y, start.z});
        for (int i = 0; i < 120; ++i) {
            game.update(0.05f, InputState{});
        }
        const kotor::Vec3 end = game.scene().entities[carthEntity].position;
        const float before = std::sqrt((start.x - (start.x + 8.0f)) * (start.x - (start.x + 8.0f)));
        const float after = std::sqrt((end.x - (start.x + 8.0f)) * (end.x - (start.x + 8.0f))
                                      + (end.y - start.y) * (end.y - start.y));
        logInfo(concat("party test: follower distance ", before, " -> ", after));
        check(after < before, "formation_follow");
    }
    {
        const std::size_t hostile = firstHostile(game);
        if (hostile != static_cast<std::size_t>(-1)) {
            kotor::Entity& target = game.scene().entities[hostile];
            target.hitPoints = 100;
            target.maxHitPoints = 100;
            target.damageMin = 0;
            target.damageMax = 0;
            target.attackBonus = -100;
            const std::size_t carthEntity = partyCarth();
            if (carthEntity != static_cast<std::size_t>(-1)) {
                game.scene().entities[carthEntity].position = {
                    target.position.x + 1.0f, target.position.y, target.position.z};
            }
            game.setPositionForTest({target.position.x + 1.0f, target.position.y, target.position.z});
            game.attackNearestHostile();
            // Combat rounds do not advance under a conversation.
            const auto carthAttacked = [&] {
                return hasEvent(game, "Carth hits") || hasEvent(game, "Carth misses");
            };
            for (int i = 0; i < 600 && !carthAttacked(); ++i) {
                dismissDialogue(game);
                game.update(0.05f, InputState{});
            }
            if (!carthAttacked()) {
                for (const std::string& line : game.combatLog()) {
                    logInfo(concat("party test: event ", line));
                }
            }
            check(carthAttacked(), "companion_attacks");
        }
    }

    const std::filesystem::path savePath =
        std::filesystem::temp_directory_path() / "kotor_engine_s7_party.save";
    game.setPartyLeader("Carth");
    check(game.save(savePath), "save_written");
    GameSession restored(game.installPath(), game.module());
    check(restored.load(savePath), "save_loaded");
    check(restored.partyLeaderTag() == "Carth", "leader_roundtrip");
    check(restored.companions().size() == game.companions().size(), "companion_roundtrip");
    check(restored.partyTags().size() == game.partyTags().size(), "party_roundtrip");
    if (!restored.companions().empty()) {
        check(restored.companions().front().sheet.xp == game.companions().front().sheet.xp,
              "companion_xp_roundtrip");
    }

    check(game.removePartyMember("Carth"), "leave");
    check(game.companions().empty(), "companion_removed");
    logInfo(ok ? "party test: PASS" : "party test: FAIL");
    return ok ? 0 : 10;
}

int runLootTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("loot test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    std::size_t container = static_cast<std::size_t>(-1);
    for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
        // A container is a placeable with HasInventory set; danm13 ships two
        // FootLker templates with items and the flag clear (retail 00587420).
        if (game.scene().entities[i].kind == kotor::EntityKind::Placeable
            && game.scene().entities[i].hasInventory
            && !game.scene().entities[i].lootItems.empty()) {
            container = i;
            break;
        }
    }
    if (container == static_cast<std::size_t>(-1)) {
        logError("loot test: no container with items");
        return 9;
    }
    const kotor::Entity& entity = game.scene().entities[container];
    const std::size_t expected = entity.lootItems.size();
    const std::size_t inventoryBefore = game.inventory().size();
    logInfo(concat("loot test: container ", entity.tag, " items=", expected));
    game.setPositionForTest(entity.position);
    check(game.usePlaceable(container), "container_used");
    check(game.loot().size() == expected, "loot_opened");
    game.takeAllLoot();
    check(game.loot().empty(), "loot_taken");
    check(game.inventory().size() == inventoryBefore + expected, "inventory_gained");
    logInfo(ok ? "loot test: PASS" : "loot test: FAIL");
    return ok ? 0 : 10;
}

int runUiTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("ui test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    check(game.activePanel() == UiPanel::None, "starts_closed");
    game.toggleUiPanel(UiPanel::Character);
    check(game.activePanel() == UiPanel::Character, "character_open");
    game.toggleUiPanel(UiPanel::Inventory);
    check(game.activePanel() == UiPanel::Inventory, "inventory_open");
    game.toggleUiPanel(UiPanel::Inventory);
    check(game.activePanel() == UiPanel::None, "toggle_closes");
    game.setUiPanel(UiPanel::Party);
    check(std::string(uiPanelName(game.activePanel())) == "party", "party_name");
    game.setUiPanel(UiPanel::Journal);
    check(std::string(uiPanelName(game.activePanel())) == "journal", "journal_name");
    game.setUiPanel(UiPanel::Merchant);
    check(std::string(uiPanelName(game.activePanel())) == "merchant", "merchant_name");
    game.setUiPanel(UiPanel::None);
    check(std::string(uiPanelName(game.activePanel())) == "none", "none_name");
    logInfo(ok ? "ui test: PASS" : "ui test: FAIL");
    return ok ? 0 : 10;
}


int runVmCorpus(const Options& options)
{
    if (options.vmCorpus.empty()) {
        logError("vm corpus: no directory");
        return 92;
    }
    const std::filesystem::path directory = options.vmCorpus;
    if (!std::filesystem::is_directory(directory)) {
        logError(concat("vm corpus: not a directory: ", directory.string()));
        return 93;
    }
    bool trace = false;
    {
#if defined(_WIN32)
        char* value = nullptr;
        std::size_t length = 0;
        if (_dupenv_s(&value, &length, "KE_VM_TRACE") == 0 && value != nullptr) {
            trace = true;
            std::free(value);
        }
#else
        trace = std::getenv("KE_VM_TRACE") != nullptr;
#endif
    }
    try {
        const ke::script::CorpusRun run = ke::script::runNcsCorpus(
            directory, options.vmFunctional, static_cast<std::uint64_t>(options.vmBudget),
            static_cast<std::size_t>(options.vmLimit), trace, options.vmSelfAware,
            options.vmDrain);
        logInfo(concat("vm corpus: files=", run.files.size(), " returned=", run.returned,
                       " blocked=", run.blocked, " budget=", run.budget,
                       " decode_errors=", run.decodeErrors, " vm_errors=", run.vmErrors,
                       " retail_run_errors=", run.retailRunErrors,
                       " invalid_jumps=", run.invalidJumpTargets, " steps=", run.totalSteps,
                       " action_calls=", run.totalActionCalls, " max_sp=", run.maxStack,
                       " functional=", options.vmFunctional ? 1 : 0));
        if (!options.vmOut.empty()) {
            ke::script::writeCorpusJsonl(options.vmOut, run);
            logInfo(concat("vm corpus: wrote ", options.vmOut));
        }
        return (run.decodeErrors == 0 && run.vmErrors == 0 && run.invalidJumpTargets == 0) ? 0 : 94;
    } catch (const std::exception& error) {
        logError(concat("vm corpus: ", error.what()));
        return 95;
    }
}

std::string resolveInstallPath(const Options& options)
{
    if (!options.install.empty()) {
        return options.install;
    }
#if defined(_WIN32)
    char* value = nullptr;
    std::size_t length = 0;
    if (_dupenv_s(&value, &length, "KOTOR_INSTALL") == 0 && value != nullptr) {
        std::string result = value;
        std::free(value);
        return result;
    }
#else
    if (const char* value = std::getenv("KOTOR_INSTALL"); value != nullptr) {
        return value;
    }
#endif
    return "E:/SteamLibrary/steamapps/common/swkotor";
}

int runFactionTest(GameSession& game, const std::string& scriptPath)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("faction test: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };

    const FactionSystem& factions = game.factions();
    check(factions.loaded(), "loaded");
    check(factions.count() == 21, "count");
    check(factions.name(0) == "Player" && factions.name(1) == "Hostile_1"
              && factions.name(14) == "Endar_Spire" && factions.name(20) == "Sacrifice",
          "names");
    check(factions.parent(0) == -1, "parents");
    check(factions.relations() == 405, "relations");

    // repute.2da defaults: column 0 holds the name, row 0 holds player
    // relations, and the remaining cells are faction-to-faction standings.
    check(factions.reputation(0, 1) == 0, "player_hostile1");
    check(factions.reputation(0, 2) == 100, "player_friendly1");
    check(factions.reputation(0, 5) == 50, "player_neutral");
    check(factions.reputation(0, 14) == 0, "player_endar_spire");
    check(factions.reputation(0, 7) == factions.reputation(7, 0), "player_mirror");
    check(factions.reputation(1, 1) == 100, "self_friendly");
    check(factions.reputation(18, 20) == 0, "czerka_sacrifice");
    check(factions.reputation(19, 18) == 100, "zone_czerka");
    check(factions.hostile(0, 1) && !factions.hostile(0, 2)
              && !factions.hostile(0, 5) && factions.hostile(0, 14),
          "hostility");

    // GIT creatures are classified by faction rather than a hardcoded id.
    std::size_t sith = static_cast<std::size_t>(-1);
    std::size_t soldier = static_cast<std::size_t>(-1);
    for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
        const kotor::Entity& entity = game.scene().entities[i];
        if (entity.kind != kotor::EntityKind::Creature) {
            continue;
        }
        if (sith == static_cast<std::size_t>(-1) && entity.faction == 1) {
            sith = i;
        }
        if (soldier == static_cast<std::size_t>(-1) && entity.faction == 4) {
            soldier = i;
        }
    }
    check(sith != static_cast<std::size_t>(-1) && soldier != static_cast<std::size_t>(-1),
          "entity_targets");
    if (sith != static_cast<std::size_t>(-1) && soldier != static_cast<std::size_t>(-1)) {
        check(game.scene().entities[sith].hostile, "sith_hostile");
        check(!game.scene().entities[soldier].hostile, "soldier_friendly");
    }

    // Script bridge: GetReputation/AdjustReputation on OBJECT_SELF and a
    // shipped faction-1 creature.
    std::ifstream scriptFile(scriptPath, std::ios::binary | std::ios::ate);
    std::vector<std::uint8_t> scriptBytes;
    if (scriptFile) {
        const std::streamoff size = scriptFile.tellg();
        scriptFile.seekg(0, std::ios::beg);
        scriptBytes.resize(static_cast<std::size_t>(size));
        if (!scriptBytes.empty()) {
            scriptFile.read(reinterpret_cast<char*>(scriptBytes.data()), size);
        }
    }
    check(!scriptBytes.empty(), "script_loaded");
    const std::uint32_t pc = game.scriptWorld().pc;
    check(game.runScriptNcsForTest("faction_script_test", scriptBytes, pc),
          "script_ran");
    check(game.scriptWorld().localNumber(pc, 0) == 0, "script_before");
    check(game.scriptWorld().localNumber(pc, 1) == 25, "script_after");
    check(game.reputation(0, 1) == 25, "script_bridge");
    game.setReputation(0, 1, 0);

    // FAC round-trip through an original save.
    const int base = game.reputation(0, 7);
    check(game.adjustReputation(0, 7, 30), "adjust");
    const int expected = std::min(100, base + 30);
    check(game.reputation(0, 7) == expected, "adjust_value");
    const std::filesystem::path saveFolder =
        std::filesystem::temp_directory_path() / "kotor-faction-test-save";
    std::error_code error;
    std::filesystem::remove_all(saveFolder, error);
    // The PC's unspent skill points go out as the creature's SkillPoints and come back (LoadCreature 005afce0 reads
    // them into stats +0x28, 005b10e9).
    const std::int32_t heldSkillPoints = game.character().skillPoints;
    game.character().skillPoints = 3;
    const bool saved = game.saveOriginalSave(saveFolder, "Faction Test");
    game.character().skillPoints = heldSkillPoints;
    check(saved, "save");
    if (saved) {
        const kotor::OriginalSave written = kotor::readOriginalSave(saveFolder);
        check(written.skillPoints == 3, "save_skill_points_written");
        FactionSystem restored;
        std::string facError;
        check(restored.loadFac(written.repute, facError), "fac_parse");
        check(restored.count() == 21 && restored.name(0) == "Player", "fac_names");
        check(restored.reputation(0, 7) == expected, "fac_value");
        check(restored.reputation(0, 1) == 0, "fac_script_reset");
        GameSession reloaded(game.installPath(), game.module());
        check(reloaded.loadOriginalSave(saveFolder), "reload");
        check(reloaded.reputation(0, 7) == expected, "fac_reload");
        check(reloaded.reputation(0, 1) == 0, "fac_reload_hostility");
        check(reloaded.character().skillPoints == 3, "load_skill_points_read");
    }
    std::filesystem::remove_all(saveFolder, error);
    game.setReputation(0, 7, base);

    // Parent inheritance: a child faction with no explicit cell inherits its
    // parent's row (source and target fallback).
    kotor::GffNode parentRoot(0);
    const auto factionRow = [](const std::string& name, std::int32_t parentId) {
        auto node = std::make_shared<kotor::GffNode>(0);
        node->addString("FactionName", name);
        node->addInt32("FactionParentID", parentId);
        node->addInt32("FactionGlobal", 1);
        return node;
    };
    parentRoot.addList("FactionList", {
        factionRow("Player", -1), factionRow("Parent", -1),
        factionRow("Child", 1)});
    const auto repRow = [](std::int32_t a, std::int32_t b, std::int32_t value) {
        auto node = std::make_shared<kotor::GffNode>(0);
        node->addInt32("FactionID1", a);
        node->addInt32("FactionID2", b);
        node->addInt32("FactionRep", value);
        return node;
    };
    parentRoot.addList("RepList", {
        repRow(0, 0, 50), repRow(0, 1, 0), repRow(1, 0, 0),
        repRow(1, 1, 100), repRow(2, 2, 100)});
    const std::vector<std::uint8_t> parentBytes = kotor::writeGff("FAC ", parentRoot);
    FactionSystem parented;
    std::string parentError;
    check(parented.loadFac(parentBytes, parentError), "fac_parent_parse");
    check(parented.count() == 3 && parented.parent(2) == 1, "fac_parent_id");
    check(parented.reputation(2, 0) == 0, "fac_parent_source");
    check(parented.reputation(0, 2) == 0, "fac_parent_target");
    check(parented.reputation(2, 1) == 100, "fac_parent_friendly");
    check(parented.setParent(2, 0), "fac_parent_set");
    check(parented.reputation(2, 0) == 50, "fac_parent_set_value");
    FactionSystem parentRestored;
    check(parentRestored.loadFac(parented.saveFac(), parentError), "fac_parent_save");
    check(parentRestored.parent(2) == 0
              && parentRestored.reputation(2, 0) == 50,
          "fac_parent_roundtrip");

    logInfo(concat("faction test: count=", factions.count(),
                   " relations=", factions.relations(),
                   " player/hostile1=", factions.reputation(0, 1),
                   " player/friendly1=", factions.reputation(0, 2),
                   " player/endar=", factions.reputation(0, 14)));
    logInfo(ok ? "faction test: PASS" : "faction test: FAIL");
    return ok ? 0 : 67;
}

int runSaveMatrixTest(GameSession& base, const std::string& fixtureDirectory)
{
    bool ok = true;
    const auto check = [&](bool condition, const std::string& label) {
        logInfo(concat("save matrix: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    const auto near = [](kotor::Vec3 a, kotor::Vec3 b, float tolerance) {
        const float dx = a.x - b.x;
        const float dy = a.y - b.y;
        const float dz = a.z - b.z;
        return dx * dx + dy * dy + dz * dz <= tolerance * tolerance;
    };
    const auto sameJournal = [](const auto& a, const auto& b) {
        if (a.size() != b.size()) {
            return false;
        }
        for (const auto& [key, value] : a) {
            const auto it = b.find(key);
            if (it == b.end() || it->second != value) {
                return false;
            }
        }
        return true;
    };

    const std::filesystem::path root(fixtureDirectory);
    std::vector<std::filesystem::path> folders;
    std::error_code error;
    if (std::filesystem::is_directory(root, error)) {
        for (const std::filesystem::directory_entry& entry :
             std::filesystem::directory_iterator(root, error)) {
            if (entry.is_directory()
                && std::filesystem::is_regular_file(entry.path() / "SAVEGAME.sav")) {
                folders.push_back(entry.path());
            }
        }
    }
    std::sort(folders.begin(), folders.end());
    check(folders.size() >= 7, "fixture_count");
    if (folders.empty()) {
        logInfo(ok ? "save matrix: PASS" : "save matrix: FAIL");
        return ok ? 0 : 68;
    }

    // Unique per run: kotor_save_matrix and kotor_differential both run this, and a shared
    // folder lets one run delete or overwrite the other's files.
    const std::filesystem::path scratch =
        std::filesystem::temp_directory_path()
        / ("kotor-save-matrix-"
           + std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
    std::filesystem::remove_all(scratch, error);
    struct ScratchCleanup {
        std::filesystem::path path;
        ~ScratchCleanup()
        {
            std::error_code ignored;
            std::filesystem::remove_all(path, ignored);
        }
    } scratchCleanup{scratch};
    std::size_t loaded = 0;
    std::size_t roundTrips = 0;
    for (const std::filesystem::path& folder : folders) {
        const std::string name = folder.filename().string();
        try {
            const kotor::OriginalSave source = kotor::readOriginalSave(folder);
            GameSession game(base.installPath(), source.module);
            const bool loadOk = game.loadOriginalSave(folder);
            check(loadOk, "load_" + name);
            if (!loadOk) {
                continue;
            }
            ++loaded;
            check(game.module() == source.module, "module_" + name);
            check(game.gold() == source.gold, "gold_" + name);
            check(game.inventory().size() == source.inventory.size(),
                  "inventory_" + name);
            // The PC's Equip_ItemList: each worn item keeps its slot (the struct type is the slot mask,
            // 1 body, 4 right hand, 5 left hand ...), so the body armour drives the model and the weapons
            // sit in the hands. The retail Taris save wears a long sword, a short vibroblade and armour.
            for (const kotor::SavedInventoryItem& worn : source.inventory) {
                if (!worn.equipped) {
                    continue;
                }
                const bool found = std::any_of(game.inventory().begin(), game.inventory().end(),
                                               [&](const InventoryItem& item) {
                    return item.equipped && item.resref == worn.resref && item.slot == worn.slot;
                });
                check(worn.slot >= 0 && found, "equipped_" + worn.resref + "_" + name);
                if (worn.slot != 1) {
                    continue;
                }
                // The Body slot's item picks the body model and map (00697610: its UTI's BodyVariation
                // and TextureVar). Retail's PC loaded from the Taris save wears g_a_class4001 (variation
                // 3, texture 1: modelc / the c map "01"), not the bare modela, so the avatar carries it.
                kotor::Install armourInstall(base.installPath(), false);
                const kotor::BodyVariant want = kotor::armorBodyVariant(armourInstall, worn.resref);
                check(want.variation >= 1 && game.wornBodyVariant() == want,
                      "body_variant_" + worn.resref + "_" + name);
                game.setThirdPerson(true);
                const kotor::Entity* avatar = nullptr;
                for (const kotor::Entity& candidate : game.scene().entities) {
                    if (candidate.tag == "PC") {
                        avatar = &candidate;
                    }
                }
                check(avatar != nullptr && avatar->bodyVariant == want, "body_avatar_" + worn.resref + "_" + name);
            }
            check(sameJournal(game.journal(), source.journal), "journal_" + name);
            check(game.partyTags().size() == source.partyTags.size(),
                  "party_" + name);
            check(game.companions().size() == source.partyTags.size(),
                  "companions_" + name);
            check(near(game.position(), source.position, 1.0f), "position_" + name);

            std::vector<bool> matchedUsed(game.scene().entities.size(), false);
            const auto kindMatches = [](kotor::SavedObjectState::Kind saved,
                                        kotor::EntityKind actual) {
                switch (saved) {
                case kotor::SavedObjectState::Kind::Creature: return actual == kotor::EntityKind::Creature;
                case kotor::SavedObjectState::Kind::Door: return actual == kotor::EntityKind::Door;
                case kotor::SavedObjectState::Kind::Placeable: return actual == kotor::EntityKind::Placeable;
                case kotor::SavedObjectState::Kind::Trigger: return actual == kotor::EntityKind::Trigger;
                case kotor::SavedObjectState::Kind::Store: return actual == kotor::EntityKind::Store;
                case kotor::SavedObjectState::Kind::Encounter: return actual == kotor::EntityKind::Encounter;
                case kotor::SavedObjectState::Kind::Waypoint: return actual == kotor::EntityKind::Waypoint;
                case kotor::SavedObjectState::Kind::Sound: return actual == kotor::EntityKind::Sound;
                case kotor::SavedObjectState::Kind::Other: return true;
                }
                return true;
            };
            std::size_t matched = 0;
            std::size_t mismatched = 0;
            std::vector<std::string> mismatchDetails;
            for (const kotor::SavedObjectState& state : source.objects) {
                std::size_t index = static_cast<std::size_t>(-1);
                float bestDistance = 1.0e30f;
                for (std::size_t i = 0; i < game.scene().entities.size(); ++i) {
                    const kotor::Entity& candidate = game.scene().entities[i];
                    if (matchedUsed[i] || candidate.tag != state.tag
                        || !kindMatches(state.kind, candidate.kind)) {
                        continue;
                    }
                    const float dx = candidate.position.x - state.position.x;
                    const float dy = candidate.position.y - state.position.y;
                    const float dz = candidate.position.z - state.position.z;
                    const float distance = dx * dx + dy * dy + dz * dz;
                    if (distance < bestDistance) {
                        bestDistance = distance;
                        index = i;
                    }
                }
                if (index == static_cast<std::size_t>(-1)) {
                    continue;
                }
                matchedUsed[index] = true;
                ++matched;
                const kotor::Entity& entity = game.scene().entities[index];
                std::string why;
                if (!near(entity.position, state.position, 0.05f)) {
                    why += "position(" + std::to_string(entity.position.x) + ","
                        + std::to_string(entity.position.y) + ","
                        + std::to_string(entity.position.z) + " vs "
                        + std::to_string(state.position.x) + ","
                        + std::to_string(state.position.y) + ","
                        + std::to_string(state.position.z) + ") ";
                }
                if (entity.dead != state.dead) {
                    why += "dead ";
                }
                if (state.kind == kotor::SavedObjectState::Kind::Creature
                    && entity.hitPoints != state.hitPoints) {
                    why += "hp ";
                }
                if (state.kind == kotor::SavedObjectState::Kind::Door
                    && (entity.open != state.open || entity.locked != state.locked)) {
                    why += "door ";
                }
                if (state.kind == kotor::SavedObjectState::Kind::Placeable
                    && entity.lootItems != state.loot) {
                    why += "loot ";
                }
                if (!why.empty()) {
                    ++mismatched;
                    if (mismatchDetails.size() < 8) {
                        mismatchDetails.push_back(state.tag + " [" + why + "]");
                    }
                }
            }
            for (const std::string& detail : mismatchDetails) {
                logWarn(concat("save matrix: ", name, " object mismatch ", detail));
            }
            logInfo(concat("save matrix: ", name, " sourceObjects=", source.objects.size(),
                           " matched=", matched));
            const bool synthetic = name.find("SYNTH") != std::string::npos;
            check(synthetic || source.objects.empty() || matched > 0,
                  "objects_matched_" + name);
            check(mismatched == 0, "objects_state_" + name);

            const std::filesystem::path out = scratch / folder.filename();
            std::filesystem::remove_all(out, error);
            const bool saved = game.saveOriginalSave(out, source.saveName);
            if (!saved && !game.combatLog().empty()) {
                logWarn(concat("save matrix: ", name, " ", game.combatLog().back()));
            }
            check(saved, "save_" + name);
            if (!saved) {
                continue;
            }
            const kotor::OriginalSave written = kotor::readOriginalSave(out);
            check(written.module == source.module, "written_module_" + name);
            check(written.area == source.area, "written_area_" + name);
            check(written.gold == source.gold, "written_gold_" + name);
            check(written.inventory.size() == source.inventory.size(),
                  "written_inventory_" + name);
            check(sameJournal(written.journal, source.journal),
                  "written_journal_" + name);
            check(written.partyTags == source.partyTags, "written_party_" + name);
            check(!written.hasUseTemplates, "written_flattened_" + name);
            check(near(written.position, game.position(), 0.05f),
                  "written_position_" + name);
            GameSession reloaded(base.installPath(), source.module);
            const bool reloadOk = reloaded.loadOriginalSave(out);
            check(reloadOk, "reload_" + name);
            if (reloadOk) {
                check(reloaded.gold() == source.gold, "reload_gold_" + name);
                check(reloaded.inventory().size() == source.inventory.size(),
                      "reload_inventory_" + name);
                check(reloaded.journal().size() == source.journal.size(),
                      "reload_journal_" + name);
                check(reloaded.partyTags().size() == source.partyTags.size(),
                      "reload_party_" + name);
                ++roundTrips;
            }
        } catch (const std::exception& exception) {
            logWarn(concat("save matrix: ", name, ": ", exception.what()));
            check(false, "exception_" + name);
        }
    }
    // External <module>.rsv shadowing and a corrupt EventQueue in the cached
    // module IFO. Both use a temp copy so the retail fixtures stay untouched.
    const auto vanilla = std::find_if(folders.begin(), folders.end(), [](const auto& folder) {
        return folder.filename().string().find("VANILLA") != std::string::npos;
    });
    if (vanilla != folders.end()) {
        try {
            const kotor::OriginalSave source = kotor::readOriginalSave(*vanilla);
            const std::filesystem::path rsvRoot = scratch / "rsv";
            std::filesystem::create_directories(rsvRoot, error);
            const kotor::Archive outer =
                kotor::Archive::open(*vanilla / "SAVEGAME.sav");
            const kotor::ArchiveEntry* moduleEntry = nullptr;
            for (const kotor::ArchiveEntry& entry : outer.entries()) {
                if (entry.type == 2057) {
                    moduleEntry = &entry;
                    break;
                }
            }
            check(moduleEntry != nullptr, "rsv_module_entry");
            if (moduleEntry != nullptr) {
                const std::vector<std::uint8_t> nestedBytes = outer.read(*moduleEntry);
                const std::filesystem::path nestedPath = scratch / "nested.sav";
                {
                    std::ofstream nested(nestedPath, std::ios::binary | std::ios::trunc);
                    nested.write(reinterpret_cast<const char*>(nestedBytes.data()),
                                 static_cast<std::streamsize>(nestedBytes.size()));
                }
                const kotor::Archive nested = kotor::Archive::open(nestedPath);
                const auto writeRsv = [&](float x, bool corrupt, const std::filesystem::path& out) {
                    const kotor::ArchiveEntry* ifoEntry = nullptr;
                    for (const kotor::ArchiveEntry& entry : nested.entries()) {
                        if (entry.type == 2014) {
                            ifoEntry = &entry;
                            break;
                        }
                    }
                    if (ifoEntry == nullptr) {
                        return false;
                    }
                    const kotor::Gff ifo = kotor::Gff::parse(nested.read(*ifoEntry), "Module.ifo");
                    const kotor::GffNodePtr node = kotor::GffNode::fromGff(ifo);
                    node->remove("Mod_Entry_X");
                    node->addFloat("Mod_Entry_X", x);
                    // The player stands where its own struct says (retail Mod_PlayerList), so move that too.
                    if (kotor::GffNodeField* players = node->find("Mod_PlayerList");
                        players != nullptr && !players->list.empty() && players->list.front() != nullptr) {
                        players->list.front()->remove("XPosition");
                        players->list.front()->addFloat("XPosition", x);
                    }
                    if (corrupt) {
                        node->remove("EventQueue");
                        node->addList("EventQueue", {std::make_shared<kotor::GffNode>(0)});
                    }
                    const std::vector<std::uint8_t> ifoBytes =
                        kotor::writeGff("IFO ", *node);
                    std::vector<kotor::ErfWriteEntry> entries;
                    for (const kotor::ArchiveEntry& entry : nested.entries()) {
                        entries.push_back({entry.resref, entry.type,
                                           entry.type == 2014 ? ifoBytes : nested.read(entry)});
                    }
                    const std::vector<std::uint8_t> rsvBytes =
                        kotor::writeErf(entries, "MOD ", "V1.0");
                    std::ofstream file(out, std::ios::binary | std::ios::trunc);
                    file.write(reinterpret_cast<const char*>(rsvBytes.data()),
                               static_cast<std::streamsize>(rsvBytes.size()));
                    return static_cast<bool>(file);
                };
                const std::filesystem::path rsvPath =
                    rsvRoot / (source.module + ".rsv");
                check(writeRsv(321.0f, false, rsvPath), "rsv_write");
                GameSession rsvGame(base.installPath(), source.module);
                rsvGame.setRsvRootForTest(rsvRoot);
                const bool rsvLoaded = rsvGame.loadOriginalSave(*vanilla);
                check(rsvLoaded, "rsv_load");
                if (rsvLoaded) {
                    check(std::fabs(rsvGame.position().x - 321.0f) < 0.5f,
                          "rsv_shadow");
                }
                check(writeRsv(456.0f, true, rsvPath), "eventqueue_write");
                GameSession queued(base.installPath(), source.module);
                queued.setRsvRootForTest(rsvRoot);
                const bool queueLoaded = queued.loadOriginalSave(*vanilla);
                check(queueLoaded, "eventqueue_load");
                if (queueLoaded) {
                    check(std::fabs(queued.position().x - 456.0f) < 0.5f,
                          "eventqueue_shadow");
                }
            }
        } catch (const std::exception& exception) {
            logWarn(concat("save matrix: rsv/eventqueue: ", exception.what()));
            check(false, "rsv_exception");
        }
    } else {
        check(false, "rsv_fixture");
    }
    // EffectList reader (retail LoadEffectList 004d1be0 / LoadGameEffect 005043a0) on a synthetic saved struct.
    try {
        const auto makeEffect = [](std::uint32_t type, std::uint32_t subType, std::uint32_t skip, float duration,
                                   std::int32_t firstInt) {
            auto effect = std::make_shared<kotor::GffNode>(0);
            effect->addUInt64("Id", 77);
            effect->addUInt16("Type", type);
            effect->addUInt16("SubType", subType);
            effect->addFloat("Duration", duration);
            effect->addUInt8("SkipOnLoad", skip);
            effect->addUInt32("ExpireDay", 0);
            effect->addUInt32("ExpireTime", 0);
            effect->addUInt32("CreatorId", 5);
            effect->addUInt32("SpellId", 0xFFFFFFFFu);
            effect->addInt32("IsExposed", 1);
            effect->addInt32("NumIntegers", 2);
            std::vector<kotor::GffNodePtr> ints;
            for (const std::int32_t value : {firstInt, 3}) {
                auto item = std::make_shared<kotor::GffNode>(3);
                item->addInt32("Value", value);
                ints.push_back(item);
            }
            effect->addList("IntList", std::move(ints));
            return effect;
        };
        kotor::GffNode effectRoot(0);
        effectRoot.addList("EffectList", {makeEffect(22, 3, 0, 0.0f, 1),     // innate: dropped
                                    makeEffect(68, 4, 1, 0.0f, 5),     // SkipOnLoad: dropped
                                    makeEffect(101, 10, 0, 6.0f, 7),   // applied
                                    makeEffect(9999, 2, 0, 0.0f, 1)});  // applied, no script constant
        const kotor::Gff gff = kotor::Gff::parse(kotor::writeGff("GIT ", effectRoot), "effects.git");
        const std::vector<kotor::SavedEffect> effects = kotor::readSavedEffects(gff, gff.rootIndex());
        check(effects.size() == 4, "effectlist_count");
        check(effects.size() == 4 && !kotor::savedEffectApplies(effects[0]) && !kotor::savedEffectApplies(effects[1])
                  && kotor::savedEffectApplies(effects[2]) && kotor::savedEffectApplies(effects[3]),
              "effectlist_filter");
        check(effects.size() == 4 && effects[2].type == 101 && effects[2].subType == 10 && effects[2].ints.size() == 2
                  && effects[2].ints[0] == 7 && std::fabs(effects[2].duration - 6.0f) < 1.0e-4f
                  && effects[2].creatorId == 5 && effects[2].spellId == 0xFFFFFFFFu,
              "effectlist_fields");
        check(kotor::savedEffectScriptType(101) == 74 && kotor::savedEffectScriptType(9999) == -1,
              "effectlist_type_map");
    } catch (const std::exception& exception) {
        logWarn(concat("save matrix: effectlist: ", exception.what()));
        check(false, "effectlist_exception");
    }
    std::filesystem::remove_all(scratch, error);
    logInfo(concat("save matrix: fixtures=", folders.size(), " loaded=", loaded,
                   " roundTrips=", roundTrips));
    logInfo(ok ? "save matrix: PASS" : "save matrix: FAIL");
    return ok ? 0 : 68;
}

int runDialogueCorpusTest(GameSession& game)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("dialogue corpus: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    kotor::Install install(game.installPath());
    const auto lowerKey = [](std::string text) {
        for (char& ch : text) {
            ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
        }
        return text;
    };
    std::set<std::string> seen;
    std::size_t dlgs = 0;
    std::size_t entries = 0;
    std::size_t replies = 0;
    std::size_t scripts = 0;
    std::size_t sounds = 0;
    std::size_t cameraModels = 0;
    std::size_t camVidEffects = 0;
    std::size_t links = 0;
    std::size_t invalidLinks = 0;
    std::size_t parseFailures = 0;
    const auto parseOne = [&](const std::string& name, std::vector<std::uint8_t> data) {
        if (!seen.insert(lowerKey(name)).second) {
            return;
        }
        try {
            const kotor::Gff gff = kotor::Gff::parse(std::move(data), name + ".dlg");
            const kotor::Dlg dlg = kotor::Dlg::parse(gff, nullptr, name);
            ++dlgs;
            entries += dlg.entries.size();
            replies += dlg.replies.size();
            if (!dlg.cameraModel.empty()) {
                ++cameraModels;
            }
            for (const std::uint32_t start : dlg.starting) {
                ++links;
                invalidLinks += start >= dlg.entries.size() ? 1u : 0u;
            }
            for (const kotor::DlgEntry& entry : dlg.entries) {
                for (const std::uint32_t reply : entry.replies) {
                    ++links;
                    invalidLinks += reply >= dlg.replies.size() ? 1u : 0u;
                }
                scripts += entry.script.empty() ? 0u : 1u;
                sounds += entry.sound.empty() ? 0u : 1u;
                camVidEffects += entry.camVidEffect > 0 ? 1 : 0;
            }
            for (const kotor::DlgReply& reply : dlg.replies) {
                for (const std::uint32_t entry : reply.entries) {
                    ++links;
                    invalidLinks += entry >= dlg.entries.size() ? 1u : 0u;
                }
                scripts += reply.script.empty() ? 0u : 1u;
                sounds += reply.sound.empty() ? 0u : 1u;
                camVidEffects += reply.camVidEffect > 0 ? 1 : 0;
            }
        } catch (const kotor::FormatError& exception) {
            ++parseFailures;
            if (parseFailures <= 5) {
                logWarn(concat("dialogue corpus: ", name, ": ", exception.what()));
            }
        }
    };

    for (const std::string& name : install.resourceNames(2029)) {
        if (const auto data = install.find(name, 2029); data.has_value()) {
            parseOne(name, *data);
        }
    }
    std::error_code error;
    std::map<std::string, std::set<std::string>> moduleDialogues;
    std::map<std::string, std::set<std::string>> scriptModules;
    const std::filesystem::path modules =
        ke::kotor::caseResolve(std::filesystem::path(game.installPath()) / "modules");
    if (std::filesystem::is_directory(modules, error)) {
        for (const std::filesystem::directory_entry& item :
             std::filesystem::directory_iterator(modules, error)) {
            if (error || !item.is_regular_file()) {
                continue;
            }
            const std::string extension = lowerKey(item.path().extension().string());
            if (extension != ".rim" && extension != ".mod") {
                continue;
            }
            std::string stem = lowerKey(item.path().stem().string());
            if (extension == ".rim" && stem.ends_with("_s")) {
                stem.resize(stem.size() - 2);
            }
            try {
                const kotor::Archive archive = kotor::Archive::open(item.path());
                for (const kotor::ArchiveEntry& entry : archive.entries()) {
                    if (entry.type == 2029) {
                        moduleDialogues[stem].insert(lowerKey(entry.resref));
                        parseOne(entry.resref, archive.read(entry));
                    } else if (entry.type == 2010) {
                        scriptModules[lowerKey(entry.resref)].insert(stem);
                    }
                }
            } catch (const kotor::FormatError& exception) {
                ++parseFailures;
                logWarn(concat("dialogue corpus: ", item.path().filename().string(), ": ", exception.what()));
            }
        }
    }
    // A valid node index does not establish that the node's scripts resolve.
    // Inspect the mounted DLG in each module separately, including overrides.
    // A sibling module's NCS is diagnostic evidence only. Never execute it here.
    std::size_t lookups = 0;
    std::size_t elsewhere = 0;
    std::size_t absent = 0;
    std::size_t missingConditions = 0;
    std::size_t missingActions = 0;
    std::size_t passedSites = 0;
    enum class Site { Start, ReplyLink, EntryLink, SoleEntryLink, EntryAction, ReplyAction, End, Abort };
    // Exercise the real resref in its own module. Isolate the field so a quest,
    // speaker or earlier link cannot prevent the lookup or run unrelated scripts.
    const auto probeSite = [](GameSession& probe, const std::string& ref, Site site) {
        kotor::Dlg fixture;
        fixture.entries.resize(3);
        fixture.replies.resize(2);
        for (auto& entry : fixture.entries) {
            entry.text = "Test line";
        }
        fixture.starting = {0};
        fixture.entries[0].replies = {0};
        fixture.replies[0].text = "Continue";
        fixture.replies[0].entries = {2};
        fixture.replies[1].text = "Blocked";
        switch (site) {
        case Site::Start:
            fixture.starting = {1, 0};
            fixture.startingActive = {ref, ""};
            break;
        case Site::ReplyLink:
            fixture.entries[0].replies = {1, 0};
            fixture.entries[0].repliesActive = {ref, ""};
            break;
        case Site::EntryLink:
            fixture.replies[0].entries = {1, 2};
            fixture.replies[0].entriesActive = {ref, ""};
            break;
        case Site::SoleEntryLink:
            // tar02_gurney021 R24 has no fallback. A failed condition ends the conversation.
            fixture.replies[0].entriesActive = {ref};
            break;
        case Site::EntryAction: fixture.entries[0].script = ref; break;
        case Site::ReplyAction: fixture.replies[0].script = ref; break;
        case Site::End: fixture.endConversation = ref; break;
        case Site::Abort: fixture.endConversationAbort = ref; break;
        }
        probe.setDialogueForTest(std::move(fixture), "lookup_fixture", "Tester");
        const auto& view = probe.dialogue();
        bool passed = view.active && view.entry == 0 && view.options.size() == 1
            && view.options.front().reply == 0;
        if (passed) {
            probe.chooseDialogueOption(0);
            passed = site == Site::SoleEntryLink ? !view.active : (view.active && view.entry == 2);
        }
        if (site == Site::End) {
            probe.chooseDialogueOption(0);
        } else if (site == Site::Abort) {
            probe.endDialogue();
        } else {
            probe.clearDialogueForTest();
        }
        const auto& log = probe.scriptLog();
        return passed && !view.active
            && std::find(log.begin(), log.end(), "missing script " + ref) != log.end();
    };
    for (const auto& [module, names] : moduleDialogues) {
        try {
            install.bindModule(module);
            std::unique_ptr<GameSession> probe;
            for (const auto& name : names) {
                auto data = install.find(name, 2029);
                if (!data) {
                    continue; // An active MOD can replace the entire script RIM.
                }
                const auto dlg = kotor::Dlg::parse(kotor::Gff::parse(std::move(*data), name + ".dlg"), nullptr, name);
                std::map<std::string, std::vector<Site>> references;
                const auto add = [&](const std::string& resref, Site site) {
                    if (!resref.empty()) {
                        references[lowerKey(resref)].push_back(site);
                    }
                };
                add(dlg.endConversation, Site::End);
                add(dlg.endConversationAbort, Site::Abort);
                for (const auto& condition : dlg.startingActive) {
                    add(condition, Site::Start);
                }
                for (const auto& entry : dlg.entries) {
                    add(entry.script, Site::EntryAction);
                    for (const auto& condition : entry.repliesActive) {
                        add(condition, Site::ReplyLink);
                    }
                }
                for (const auto& reply : dlg.replies) {
                    add(reply.script, Site::ReplyAction);
                    for (const auto& condition : reply.entriesActive) {
                        add(condition, reply.entries.size() == 1 ? Site::SoleEntryLink : Site::EntryLink);
                    }
                }
                for (const auto& [ref, sites] : references) {
                    ++lookups;
                    if (install.find(ref, 2010)) {
                        continue;
                    }
                    const auto owners = scriptModules.find(ref);
                    if (owners == scriptModules.end()) {
                        ++absent;
                    } else {
                        ++elsewhere;
                    }
                    logWarn(concat("dialogue lookup: module=", module, " dlg=", name, " missing=", ref,
                                   " archive=", owners == scriptModules.end() ? "-" : *owners->second.begin()));
                    if (!probe) {
                        probe = std::make_unique<GameSession>(game.installPath(), module);
                    }
                    for (const Site site : sites) {
                        if (site == Site::Start || site == Site::ReplyLink
                            || site == Site::EntryLink || site == Site::SoleEntryLink) {
                            ++missingConditions;
                        } else {
                            ++missingActions;
                        }
                        if (probeSite(*probe, ref, site)) {
                            ++passedSites;
                        } else {
                            logWarn(concat("dialogue fallback failed: ", module, "/", name, " ", ref));
                        }
                    }
                }
            }
        } catch (const kotor::FormatError& exception) {
            ++parseFailures;
            logWarn(concat("dialogue lookup: ", module, ": ", exception.what()));
        }
    }
    logInfo(concat("dialogue lookup: module_groups=", moduleDialogues.size(), " distinct_references=", lookups,
                   " unresolved_in_archives=", elsewhere, " unresolved_without_archive=", absent));
    check(lookups > 0, "module_script_lookups");
    logInfo(concat("dialogue fallback: conditions=", missingConditions, " actions=", missingActions,
                   " passed=", passedSites));
    check(passedSites == missingConditions + missingActions, "missing_script_behavior");
    check(parseFailures == 0, "parse");
    check(dlgs > 1000, "dlgs");
    check(entries > 0, "entries");
    check(replies > 0, "replies");
    check(scripts > 0, "scripts");
    check(sounds > 0, "sounds");
    check(cameraModels > 0, "camera_models");
    check(camVidEffects == 0, "camvid_defaults");
    check(links > 0 && invalidLinks == 0, "links");

    // Non-default CamVidEffect (none ship in the corpus). Retail applies the
    // value only through a static camera (CameraAngle 6): the row becomes the
    // video effect, a missing row is ignored, -1 leaves the state alone, any
    // other camera disables it, and ending the conversation disables it.
    const auto camVidDialogue = [&](std::int32_t effect, std::int32_t angle, std::int32_t cameraId) {
        kotor::Dlg dlg;
        kotor::DlgEntry node;
        node.text = "CamVid fixture";
        node.camVidEffect = effect;
        node.cameraAngle = angle;
        node.cameraId = cameraId;
        dlg.entries.push_back(node);
        game.setDialogueForTest(std::move(dlg), "camvid_fixture", "Tester");
    };
    game.disableVideoEffect();
    const int rejectedBefore = game.unsupportedCamVidEffects();
    camVidDialogue(1, 6, 1);
    check(game.dialogue().camVidEffect == 1, "camvid_fixture_effect");
    check(game.videoEffect().row == 1 && game.videoEffect().saturation
              && game.videoEffect().scanNoise,
          "camvid_fixture_applied");
    check(game.unsupportedCamVidEffects() == rejectedBefore, "camvid_fixture_not_rejected");
    game.endDialogue();
    check(!game.videoEffect().active(), "camvid_end_disables");
    camVidDialogue(2, 6, 1);
    check(game.videoEffect().row == 2, "camvid_row2_applied");
    game.endDialogue();
    camVidDialogue(0, 6, 1);
    check(game.videoEffect().row == 0, "camvid_row0_applied");
    game.endDialogue();
    camVidDialogue(99, 6, 1);
    check(!game.videoEffect().active()
              && game.unsupportedCamVidEffects() == rejectedBefore + 1,
          "camvid_undefined_row_rejected");
    game.endDialogue();
    camVidDialogue(-1, 6, 1);
    check(!game.videoEffect().active(), "camvid_default_leaves_off");
    game.endDialogue();
    game.enableVideoEffect(1);
    camVidDialogue(-1, 6, 1);
    check(game.videoEffect().row == 1, "camvid_default_keeps_running_effect");
    game.endDialogue();
    game.enableVideoEffect(1);
    camVidDialogue(1, -1, -1);
    check(!game.videoEffect().active(), "camvid_non_static_camera_disables");
    game.endDialogue();
    camVidDialogue(1, 6, 1);
    game.clearDialogueForTest();
    check(!game.videoEffect().active(), "camvid_any_dialogue_exit_disables");
    logInfo(concat("dialogue corpus: dlgs=", dlgs, " entries=", entries,
                   " replies=", replies, " scripts=", scripts,
                   " sounds=", sounds, " cameraModels=", cameraModels,
                   " camVidEffects=", camVidEffects, " links=", links,
                   " invalidLinks=", invalidLinks));
    logInfo(ok ? "dialogue corpus: PASS" : "dialogue corpus: FAIL");
    return ok ? 0 : 69;
}

int runModulePlaythroughMatrix(const std::string& installPath)
{
    bool ok = true;
    const auto check = [&](bool condition, const char* label) {
        logInfo(concat("module playthrough: ", label, "=", condition ? 1 : 0));
        ok = ok && condition;
    };
    std::vector<std::string> modules;
    std::error_code moduleError;
    const std::filesystem::path modulesRoot =
        ke::kotor::caseResolve(std::filesystem::path(installPath) / "modules");
    if (std::filesystem::is_directory(modulesRoot, moduleError)) {
        for (const std::filesystem::directory_entry& item :
             std::filesystem::directory_iterator(modulesRoot, moduleError)) {
            if (moduleError || !item.is_regular_file()
                || item.path().extension() != ".rim") {
                continue;
            }
            const std::string stem = item.path().stem().string();
            if (stem.ends_with("_s") || stem.ends_with("_a")
                || stem.ends_with("_adx")) {
                continue;
            }
            modules.push_back(stem);
        }
    }
    std::sort(modules.begin(), modules.end());
    modules.erase(std::unique(modules.begin(), modules.end()), modules.end());
    check(modules.size() == 117, "module_count");
    std::size_t loaded = 0;
    std::size_t dialogues = 0;
    std::size_t conversationAttempts = 0;
    std::size_t conversationFailures = 0;
    std::size_t knownMissing = 0;
    std::size_t noStartLink = 0;
    std::size_t lines = 0;
    std::size_t warnings = 0;
    // Shipped KotOR 1 data references one DLG that is absent from the VFS;
    // retail cannot start it either. It is an explicit data anomaly, not an
    // engine failure.
    const std::set<std::string> knownMissingConversations = {"end_carth001"};
    for (const std::string& module : modules) {
        try {
            GameSession game(installPath, module);
            ++loaded;
            warnings += game.scene().warnings.size();
            check(!game.scene().area.empty(), "area");
            check(!game.scene().rooms.empty(), "rooms");
            for (int frame = 0; frame < 120; ++frame) {
                game.update(1.0f / 60.0f, InputState{});
            }
            const kotor::Vec3 position = game.position();
            check(std::isfinite(position.x) && std::isfinite(position.y)
                      && std::isfinite(position.z),
                  "position");
            std::size_t dialogueLines = 0;
            std::size_t moduleDialogues = 0;
            std::set<std::string> seenConversations;
            const std::string startModule = game.module();
            bool transitioned = false;
            for (std::size_t i = 0; i < game.scene().entities.size() && !transitioned; ++i) {
                // Copied: a conversation's scripts can spawn and move the entity vector.
                const std::string conversation = game.scene().entities[i].conversation;
                if (conversation.empty() || game.scene().entities[i].dead) {
                    continue;
                }
                std::string key = conversation;
                for (char& ch : key) {
                    ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
                }
                if (!seenConversations.insert(key).second) {
                    continue;
                }
                ++conversationAttempts;
                if (!game.startDialogue(i)) {
                    if (knownMissingConversations.contains(key)) {
                        ++knownMissing;
                        logInfo(concat("module playthrough: ", module,
                                       " known missing dialogue ", conversation));
                    } else if (game.dialogueHadNoStart()) {
                        // Every starting link's Active failed in this world state.
                        // Retail shows nothing here; it is not a load failure.
                        ++noStartLink;
                    } else {
                        ++conversationFailures;
                        logWarn(concat("module playthrough: ", module,
                                       " conversation load failed ", conversation));
                    }
                    continue;
                }
                ++dialogues;
                ++moduleDialogues;
                std::size_t conversationLines = 0;
                for (int step = 0; step < 64 && game.dialogue().active; ++step) {
                    ++dialogueLines;
                    ++conversationLines;
                    game.chooseDialogueOption(0);
                    if (game.module() != startModule) {
                        transitioned = true;
                        break;
                    }
                }
                const bool completed = !game.dialogue().active;
                logInfo(concat("module playthrough: ", module,
                               " dialogue=", conversation,
                               " lines=", conversationLines,
                               " completed=", completed ? 1 : 0,
                               " transitioned=", transitioned ? 1 : 0));
                if (game.dialogue().active) {
                    game.endDialogue();
                }
            }
            lines += dialogueLines;
            logInfo(concat("module playthrough: ", module, " area=", game.scene().area,
                           " entities=", game.scene().entities.size(),
                           " conversations=", moduleDialogues,
                           " dialogueLines=", dialogueLines,
                           " transitioned=", transitioned ? 1 : 0,
                           " warnings=", game.scene().warnings.size()));
        } catch (const std::exception& exception) {
            logWarn(concat("module playthrough: ", module, ": ", exception.what()));
            check(false, "exception");
        }
    }
    check(loaded == modules.size(), "modules");
    check(dialogues > 0, "dialogues");
    check(conversationFailures == 0, "conversation_load");
    check(conversationAttempts == dialogues + knownMissing + noStartLink,
          "conversation_attempts");
    check(knownMissing == 1, "known_missing");
    check(lines > 0, "lines");
    check(warnings == 0, "warnings");
    logInfo(concat("module playthrough: modules=", loaded, " dialogues=", dialogues,
                   " attempts=", conversationAttempts,
                   " failures=", conversationFailures,
                   " knownMissing=", knownMissing, " noStartLink=", noStartLink,
                   " lines=", lines, " warnings=", warnings));
    logInfo(ok ? "module playthrough: PASS" : "module playthrough: FAIL");
    return ok ? 0 : 71;
}


} // namespace app_detail
} // namespace ke
