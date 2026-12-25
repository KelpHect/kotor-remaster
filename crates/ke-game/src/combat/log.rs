//! What the player reads about fights: who hit whom, and how that came about.
//!
//! The lines are those of the original's client (K1 0x00656d20, K2 0x00816400). It gets the numbers of an attack when a blow
//! lands or a bolt leaves the weapon (K1 0x005b8050, K2 0x006dcbe0).

use ke_frame::ObjectId;
use ke_rules::{AttackResult, AttackRoll, Damage, DamageRoll, FeatId, PowerId, Save, SaveRoll};

use super::Blow;
use super::blow::Outcome;
use super::harm::{damage_factor, side};
use crate::content::Content;
use crate::faction::PLAYER;
use crate::messages::{self, fill};
use crate::script::Ctx;
use crate::world::World;

/// The numbers of the texts.
mod text {
    pub const DAMAGED: u32 = 1402;
    pub const DAMAGES: u32 = 1403;
    pub const SAVE: u32 = 1406;
    pub const KILLED: u32 = 1407;
    pub const SUCCESS: u32 = 1392;
    pub const FAILURE: u32 = 1393;
    pub const SNEAK_ATTACK: u32 = 1459;
    pub const CRITICAL: u32 = 1511;
    pub const STATE: u32 = 42030;
    pub const IS_STUNNED: u32 = 42032;
    pub const ATTACK: u32 = 42042;
    pub const SUCCEEDS: u32 = 42043;
    pub const FAILS: u32 = 42044;
    pub const FEAT_USED: u32 = 42046;
    pub const RESULT: u32 = 42119;
    pub const HIT: u32 = 42133;
    pub const MISS: u32 = 42134;
    pub const ATTACK_PARTS: u32 = 42146;
    pub const THREAT_PARTS: u32 = 42148;
    pub const DEFENCE_PARTS: u32 = 42149;
    pub const DAMAGE_PARTS: u32 = 42150;
    pub const STRENGTH: u32 = 42154;
    pub const BONUS: u32 = 42155;
    pub const SNEAK_DAMAGE: u32 = 42156;
    pub const EFFECT_PARTS: u32 = 42157;
    pub const AFFECTED: u32 = 42158;
    pub const DEATH_BLOW: u32 = 42303;
    pub const MAIN_HAND: u32 = 42314;
    pub const OFF_HAND: u32 = 42315;
    pub const DIE: u32 = 42316;
    pub const BLOW_AT_SHOOTER: u32 = 42317;
    pub const NAMED: u32 = 42318;
    pub const CLOSE_SHOT: u32 = 42330;
    pub const FOCUS: u32 = 42331;
    pub const EFFECTS: u32 = 42332;
    pub const TWO_WEAPONS: u32 = 42333;
    pub const SMALL_WEAPON: u32 = 42334;
    pub const ARMOR: u32 = 42338;
    pub const DEFENCE_DEXTERITY: u32 = 42339;
    pub const CLASS: u32 = 42340;
    pub const NATURAL: u32 = 42341;
    pub const FEATS_AND_EFFECTS: u32 = 42342;
    pub const DUELING: u32 = 42343;
    pub const SPECIALIZATION: u32 = 42363;
    pub const DEXTERITY: u32 = 42375;
    pub const TIMES: u32 = 42386;
    pub const SAVE_BASE: u32 = 42387;
    pub const SAVE_MORE: u32 = 42388;
    pub const ALWAYS_HITS: u32 = 42390;
    pub const ALWAYS_MISSES: u32 = 42391;
    pub const BASE: u32 = 42392;
    pub const DEFLECTED: u32 = 42411;
    pub const DEFLECTION_PARTS: u32 = 42417;
    pub const DEFLECTION_BASE: u32 = 42419;
    pub const RETURNED: u32 = 42421;
    pub const HELPLESS: u32 = 42427;
    pub const TOUGHNESS: u32 = 42433;
    pub const WOOKIEE_TOUGHNESS: u32 = 42434;
    pub const DEFLECTION_EFFECTS: u32 = 42620;
    pub const SHARED_TARGET: u32 = 48201;
    pub const OTHER_EFFECTS: u32 = 113_780;
    pub const CHARISMA: u32 = 126_694;
    /// The kinds of damage: first the three of weapons together, then all others.
    pub const KINDS: [u32; 12] = [1423, 1422, 1440, 1441, 1442, 1443, 1444, 1445, 1446, 1447, 1448, 41902];
}

/// Fills texts of the game.
struct Writer<'a> {
    world: &'a World,
    content: &'a Content,
}

impl Writer<'_> {
    fn text(&self, number: u32, tokens: &[&str]) -> String {
        fill(self.world, self.content, number, tokens)
    }

    fn word(&self, number: u32) -> String {
        self.text(number, &[])
    }

    /// A part of a sum. Nothing when it is 0.
    fn part(&self, number: u32, amount: i32) -> String {
        if amount == 0 { String::new() } else { self.text(number, &[&amount.to_string()]) }
    }

    /// A part of a sum that a feat or a power is named for. Nothing when it is 0.
    fn named(&self, name: Option<u32>, amount: i32) -> String {
        match name {
            Some(name) if amount != 0 => self.text(text::NAMED, &[&self.word(name), &amount.to_string()]),
            _ => String::new(),
        }
    }

    fn feat(&self, feat: FeatId) -> Option<u32> {
        self.content.rules()?.feat(feat).map(|feat| feat.name)
    }

    fn power(&self, power: PowerId) -> Option<u32> {
        self.content.rules()?.power(power).map(|power| power.name)
    }

    fn name(&self, id: ObjectId) -> String {
        let object = self.world.objects.get(id);
        object.map(|object| messages::name(self.world, self.content, object)).unwrap_or_default()
    }

    /// The damage by its kinds.
    fn kinds(&self, damage: &Damage) -> Vec<String> {
        let physical = (0..3).map(|kind| damage.of_kind(kind).max(0)).sum();
        let others = (3..).map(|kind| damage.of_kind(kind));
        let amounts = std::iter::once(physical).chain(others.take(text::KINDS.len() - 1));
        let kinds = text::KINDS.into_iter().zip(amounts).filter(|(_, amount)| *amount > 0);
        kinds.map(|(number, amount)| self.part(number, amount)).collect()
    }
}

/// Whether the player reads about something between two: one of them is on his side and not more than 30 metres away from
/// his character (K1 0x004ec9e0).
fn is_told(world: &World, both: [ObjectId; 2]) -> bool {
    const FAR: f32 = 30.0;
    let Some(leader) = world.objects.get(world.party.leader()) else { return false };
    both.into_iter().filter_map(|id| world.objects.get(id)).any(|object| {
        let is_ours = object.creature().is_some() && side(world, object) == PLAYER;
        is_ours && object.position().distance_squared(leader.position()) <= FAR * FAR
    })
}

/// Tells the player of a blow or a bolt that counts.
pub(super) fn tell_blow(ctx: &mut Ctx<'_>, id: ObjectId, target: ObjectId, is_shot: bool, blow: &Blow) {
    let Some(roll) = blow.roll.filter(|_| is_told(ctx.world, [id, target])) else { return };
    let writer = Writer { world: ctx.world, content: ctx.content };
    let summary = summary(&writer, id, target, blow, &roll);
    let mut lines = vec![attack(&writer, is_shot, blow, &roll)];
    lines.extend(threat(&writer, &roll));
    lines.extend(defence(&writer, &roll));
    let parts = damage(&writer, &blow.harm);
    if blow.harm.damage.total > 0 {
        let total = blow.harm.damage.total.to_string();
        lines.push(
            writer.text(text::DAMAGE_PARTS, &[&(writer.part(text::TIMES, blow.harm.multiplier) + &total), &parts]),
        );
    }
    if let Some(is_stunned) = blow.stuns {
        // When the target resists, the original forgets to put in a state. What stood there before is the damage.
        let state = if is_stunned { writer.word(text::IS_STUNNED) } else { parts };
        lines.push(writer.word(text::EFFECT_PARTS) + &writer.text(text::AFFECTED, &[&writer.name(target), &state]));
    }
    lines.extend(deflection(&writer, target, blow, &roll));
    add(ctx, summary, true);
    lines.into_iter().for_each(|line| add(ctx, line, false));
}

fn add(ctx: &mut Ctx<'_>, line: String, is_warning: bool) {
    ctx.world.messages.add_fight(ctx.content.game(), line, is_warning);
}

/// Who attacked whom, and what came of it.
fn summary(writer: &Writer<'_>, id: ObjectId, target: ObjectId, blow: &Blow, roll: &AttackRoll) -> String {
    /// What separates the sentences.
    const STOP: &str = ". ";
    let (verb, result) = if blow.result.is_hit() { (text::SUCCEEDS, text::HIT) } else { (text::FAILS, text::MISS) };
    let mut line = writer.text(text::ATTACK, &[&writer.name(id), &writer.word(verb), &writer.name(target)]) + STOP;
    if let Some(name) = blow.feat.and_then(|feat| writer.feat(feat)) {
        line += &writer.text(text::FEAT_USED, &[&writer.word(name)]);
        line += STOP;
    }
    let mut damage = blow.harm.damage.total.max(0);
    if writer.world.party.contains(target) {
        damage = (damage as f32 * damage_factor(writer.world, writer.content)) as i32;
    }
    let numbers = [roll.total(), roll.defence.map_or(0, |defence| defence.total()), damage];
    let [total, defence, damage] = numbers.map(|number| number.to_string());
    line += &writer.text(text::RESULT, &[&writer.word(result), &total, &defence, &damage]);
    for (holds, number) in [
        (blow.result == Outcome::Critical, text::CRITICAL),
        (blow.is_sneak, text::SNEAK_ATTACK),
        (blow.result == Outcome::Certain, text::DEATH_BLOW),
        (is_always_hit(roll), text::ALWAYS_HITS),
        (is_always_miss(roll), text::ALWAYS_MISSES),
        (blow.result == Outcome::Deflected, text::DEFLECTED),
        (blow.result == Outcome::Returned, text::RETURNED),
    ] {
        if holds {
            line += " ";
            line += &writer.word(number);
        }
    }
    if blow.stuns == Some(true) {
        line += &writer.text(text::STATE, &[&writer.name(target), &writer.word(text::IS_STUNNED)]);
    }
    line
}

/// Whether the die alone made it hit.
fn is_always_hit(roll: &AttackRoll) -> bool {
    roll.roll == 20 && roll.result.is_hit() && roll.result != AttackResult::Kill
}

fn is_always_miss(roll: &AttackRoll) -> bool {
    roll.roll == 1 && roll.result == AttackResult::Miss
}

/// How the roll came about.
fn attack(writer: &Writer<'_>, is_shot: bool, blow: &Blow, roll: &AttackRoll) -> String {
    let hand = writer.word(if blow.is_off_hand { text::OFF_HAND } else { text::MAIN_HAND });
    let mut line = writer.text(text::ATTACK_PARTS, &[&hand, &roll.total().to_string()]);
    line += &writer.text(text::DIE, &[&roll.roll.to_string()]);
    let decided = [(is_always_hit(roll), text::ALWAYS_HITS), (is_always_miss(roll), text::ALWAYS_MISSES)];
    if let Some((_, number)) = decided.into_iter().find(|(holds, _)| *holds) {
        return line + " " + &writer.word(number);
    }
    let bonus = &roll.bonus;
    // Lines of feats and powers of which only the rank is known.
    let rank = |amount: i32| u16::try_from(amount - 1).ok();
    let feat = |first: FeatId, amount| writer.feat(FeatId(first.0 + rank(amount)?));
    let power = |powers: [PowerId; 2], amount| writer.power(*powers.get(usize::from(rank(amount)?))?);
    let inspires = [PowerId::INSPIRE_FOLLOWERS_3, PowerId::INSPIRE_FOLLOWERS_6];
    let dreads = [PowerId::CRUSH_OPPOSITION_3, PowerId::CRUSH_OPPOSITION_6];
    line += &writer.text(text::BASE, &[&bonus.base.to_string()]);
    for part in [
        writer.part(text::TWO_WEAPONS, bonus.two_weapons),
        writer.part(text::SMALL_WEAPON, bonus.small_weapon),
        writer.named(blow.feat.and_then(|feat| writer.feat(feat)), bonus.combat_move),
        writer.named(feat(FeatId::DUELING, bonus.dueling), bonus.dueling),
        writer.part(if is_shot { text::CLOSE_SHOT } else { text::BLOW_AT_SHOOTER }, bonus.distance),
        writer.part(text::SHARED_TARGET, bonus.shared_target),
        writer.named(feat(FeatId::TARGETING_1, bonus.targeting), bonus.targeting),
        writer.named(power(inspires, bonus.inspiration), bonus.inspiration),
        writer.named(power(dreads, bonus.dread), -bonus.dread),
        writer.part(text::CHARISMA, bonus.charisma),
        writer.part(if bonus.uses_dexterity { text::DEXTERITY } else { text::STRENGTH }, bonus.ability),
        writer.part(text::FOCUS, bonus.focus),
        writer.part(text::EFFECTS, bonus.effects),
    ] {
        line += &part;
    }
    line
}

/// How a threat of a critical hit went, if there was one.
fn threat(writer: &Writer<'_>, roll: &AttackRoll) -> Option<String> {
    let confirmation = roll.confirmation?;
    let is_critical = roll.result == AttackResult::Critical;
    let result = writer.word(if is_critical { text::SUCCESS } else { text::FAILURE });
    let defence = roll.defence.map_or(0, |defence| defence.total());
    let [die, needed, total, defence] =
        [roll.roll, roll.threat, roll.bonus.total() + confirmation, defence].map(|number| number.to_string());
    Some(writer.text(text::THREAT_PARTS, &[&die, &needed, &result, &total, &defence]))
}

/// What the defence is made of. The part of shields has no words, but the sum contains it.
fn defence(writer: &Writer<'_>, roll: &AttackRoll) -> Option<String> {
    let defence = roll.defence?;
    let more = defence.dodge + defence.deflection + defence.form + defence.total_defence + defence.precognition;
    let mut line = writer.text(text::DEFENCE_PARTS, &[&defence.total().to_string()]);
    for (number, amount) in [
        (text::ARMOR, defence.armor),
        (text::DEFENCE_DEXTERITY, defence.dexterity),
        (text::CLASS, defence.class),
        (text::NATURAL, defence.natural),
        (text::FEATS_AND_EFFECTS, more),
        (text::DUELING, defence.feat),
        (text::HELPLESS, defence.helpless),
    ] {
        line += &writer.part(number, amount);
    }
    Some(line)
}

/// What the damage is made of.
fn damage(writer: &Writer<'_>, harm: &DamageRoll) -> String {
    let mut line = writer.kinds(&harm.damage).join(" + ");
    // The words for these two begin with a sign themselves.
    for (number, amount) in [(text::STRENGTH, harm.strength), (text::SPECIALIZATION, harm.specialization)] {
        if amount != 0 {
            line += " ";
            line += &writer.part(number, amount);
        }
    }
    for (sign, number, amount) in [
        (" + ", text::BONUS, harm.bonus.max(0)),
        (" + ", text::OTHER_EFFECTS, harm.effects),
        (" + ", text::SNEAK_DAMAGE, harm.sneak_attack.max(0)),
        (" - ", text::TOUGHNESS, harm.improved_toughness),
        (" - ", text::WOOKIEE_TOUGHNESS, harm.wookiee_toughness),
    ] {
        if amount != 0 {
            line += sign;
            line += &writer.part(number, amount);
        }
    }
    line
}

/// How the target stopped a bolt.
fn deflection(writer: &Writer<'_>, target: ObjectId, blow: &Blow, roll: &AttackRoll) -> Option<String> {
    let deflection = roll.deflection.filter(|_| matches!(blow.result, Outcome::Deflected | Outcome::Returned))?;
    let mut parts = writer.part(text::DIE, deflection.roll);
    for (feat, amount) in deflection.feats.into_iter().flatten() {
        parts += &writer.named(writer.feat(feat), amount);
    }
    for (power, amount) in deflection.powers.into_iter().flatten() {
        parts += &writer.named(writer.power(power), amount);
    }
    parts += &writer.part(text::DEFLECTION_BASE, deflection.base_attack);
    parts += &writer.part(text::DEFLECTION_EFFECTS, deflection.effects);
    let [total, attack] = [deflection.total(), roll.total()].map(|number| number.to_string());
    Some(writer.text(text::DEFLECTION_PARTS, &[&writer.name(target), &total, &parts, &attack]))
}

/// Tells the player of damage that isn't from an attack (K1 0x004dfa40).
pub(super) fn tell_damage(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId, damage: &Damage) {
    if !is_told(ctx.world, [id, by]) {
        return;
    }
    let writer = Writer { world: ctx.world, content: ctx.content };
    let (target, total) = (writer.name(id), damage.total.max(0).to_string());
    let is_creature = ctx.world.objects.get(by).is_some_and(|by| by.creature().is_some());
    let line = if is_creature {
        writer.text(text::DAMAGES, &[&writer.name(by), &target, &total])
    } else {
        writer.text(text::DAMAGED, &[&target, &total, &total])
    };
    let line = format!("{line} ({})", writer.kinds(damage).join(" "));
    add(ctx, line, false);
}

/// Tells the player what a kill was worth (K1 0x004fb1e0).
pub(super) fn tell_kill(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId, experience: i32) {
    let world = &*ctx.world;
    // Whatever kills without being a creature counts as the player's character.
    let is_creature = world.objects.get(by).is_some_and(|by| by.creature().is_some());
    let by = if is_creature { by } else { world.party.leader() };
    if is_told(world, [by, ObjectId::INVALID]) {
        let writer = Writer { world, content: ctx.content };
        let line = writer.text(text::KILLED, &[&writer.name(by), &writer.name(id), &experience.to_string()]);
        add(ctx, line, false);
    }
}

/// Tells the player of a saving throw of his character, or of one against what it does (K1 0x005b92b0).
pub(crate) fn tell_save(ctx: &mut Ctx<'_>, id: ObjectId, by: ObjectId, throw: &SaveRoll) {
    if ![id, by].contains(&ctx.world.party.leader()) {
        return;
    }
    let writer = Writer { world: ctx.world, content: ctx.content };
    let save = match throw.save {
        Save::Reflex => 1374,
        Save::Fortitude => 1375,
        Save::Will => 1376,
    };
    let total = throw.roll + throw.bonus;
    let result = if total < throw.difficulty { text::FAILURE } else { text::SUCCESS };
    let line = writer.text(
        text::SAVE,
        &[
            &writer.name(id),
            &writer.word(save),
            &writer.word(result),
            &total.to_string(),
            &throw.roll.to_string(),
            &(writer.part(text::SAVE_BASE, throw.base) + &writer.part(text::SAVE_MORE, throw.bonus - throw.base)),
            &throw.difficulty.to_string(),
        ],
    );
    add(ctx, line, false);
}
