use ke_formats::Game;
use ke_frame::{ItemView, PropertyView};

use crate::Ui;

/// Rows of `itempropdef.2da`.
mod property {
    pub const ABILITY: u16 = 0;
    pub const ARMOR: u16 = 1;
    pub const ARMOR_ALIGNMENT: u16 = 2;
    pub const ARMOR_DAMAGE: u16 = 3;
    pub const ARMOR_RACE: u16 = 4;
    pub const ENHANCEMENT: u16 = 5;
    pub const ENHANCEMENT_ALIGNMENT: u16 = 6;
    pub const ENHANCEMENT_RACE: u16 = 7;
    pub const ATTACK_PENALTY: u16 = 8;
    pub const FEAT: u16 = 9;
    pub const POWER: u16 = 10;
    pub const DAMAGE: u16 = 11;
    pub const DAMAGE_ALIGNMENT: u16 = 12;
    pub const DAMAGE_RACE: u16 = 13;
    pub const DAMAGE_IMMUNITY: u16 = 14;
    pub const DAMAGE_PENALTY: u16 = 15;
    pub const DAMAGE_REDUCTION: u16 = 16;
    pub const DAMAGE_RESISTANCE: u16 = 17;
    pub const DAMAGE_WEAKNESS: u16 = 18;
    pub const ABILITY_PENALTY: u16 = 19;
    pub const ARMOR_PENALTY: u16 = 20;
    pub const SKILL_PENALTY: u16 = 21;
    pub const IMMUNITY: u16 = 24;
    pub const FORCE_RESISTANCE: u16 = 25;
    pub const SAVE: u16 = 26;
    pub const SPECIAL_SAVE: u16 = 27;
    pub const KEEN: u16 = 28;
    pub const LIGHT: u16 = 29;
    pub const NO_DAMAGE: u16 = 31;
    pub const ON_HIT: u16 = 32;
    pub const SAVE_PENALTY: u16 = 33;
    pub const SPECIAL_SAVE_PENALTY: u16 = 34;
    pub const REGENERATION: u16 = 35;
    pub const SKILL: u16 = 36;
    pub const ATTACK: u16 = 38;
    pub const ATTACK_ALIGNMENT: u16 = 39;
    pub const ATTACK_RACE: u16 = 40;
    pub const OTHER_ATTACK_PENALTY: u16 = 41;
    pub const ONLY_ALIGNMENT: u16 = 43;
    pub const ONLY_CLASS: u16 = 44;
    pub const TRUE_SEEING: u16 = 47;
    pub const MASSIVE_CRITICALS: u16 = 49;
    pub const FREEDOM: u16 = 50;
    pub const FORCE_REGENERATION: u16 = 54;
    pub const DEFLECTION: u16 = 55;
    pub const DEFLECTION_PENALTY: u16 = 56;
    pub const ONLY_FEAT: u16 = 57;
}

/// Texts by their places in the table of all texts.
mod texts {
    /// On the workbench it is another word than in the description of a weapon.
    pub const ATTACK_BONUS: u32 = 375;
    pub const ONCE: u32 = 783;
    pub const VERSUS: u32 = 1395;
    pub const PROPERTIES: u32 = 1545;
    pub const DAMAGE: u32 = 31385;
    pub const FEATS: u32 = 38536;
    pub const PHYSICAL: u32 = 38552;
    pub const RANGE: u32 = 38565;
    pub const ATTACK: u32 = 38566;
    pub const CRITICAL: u32 = 38571;
    pub const CHANCE: u32 = 38574;
    pub const ON_HIT: u32 = 38583;
    pub const DEFENCE: u32 = 38593;
    pub const WEAKNESS: u32 = 41898;
    pub const USES: u32 = 41899;
    pub const UNLIMITED: u32 = 41900;
    pub const FORCE_RESISTANCE: u32 = 41930;
    pub const ONLY: u32 = 41934;
    pub const SAVES: u32 = 41935;
    pub const SKILLS: u32 = 41936;
    pub const MOST_DEXTERITY: u32 = 42144;
    pub const BALANCED: u32 = 42145;
    pub const SECONDS: u32 = 47878;
    pub const DIFFICULTY: u32 = 49135;
}

/// The first three kinds of damage in `iprp_damagetype.2da` are one for the player.
const PHYSICAL: u16 = 2;
/// The names of the others (K1 0x005545d0).
const DAMAGE: [u32; 11] = [38553, 38554, 38555, 38556, 38557, 38558, 38559, 38560, 38561, 38562, 41903];

/// Values of `itemtype` in `baseitems.2da` that nothing is said about but the description.
const SILENT: [i32; 2] = [6, 46];
/// Its value for armor that doesn't say how much dexterity it allows.
const CLOTHING: i32 = 15;

/// The words that the tables have for a property (K1 0x00554e00).
#[derive(Default)]
struct Names {
    property: String,
    /// What it works on.
    subject: String,
    cost: String,
    parameter: String,
}

struct Facts<'a, 'u> {
    ui: &'a mut Ui<'u>,
    item: &'a ItemView,
    text: String,
}

fn number(ui: &mut Ui, table: &str, row: u16, column: &str) -> Option<i32> {
    let table = ui.table(table)?;
    table.int(row.into(), table.column(column))
}

/// The name of a table in a cell of another.
fn table_in(ui: &mut Ui, table: &str, row: u16, column: &str) -> Option<String> {
    let table = ui.table(table)?;
    table.text(row.into(), table.column(column)).map(str::to_owned)
}

/// The name in a row of a table, or nothing without a table.
fn name(ui: &mut Ui, table: Option<&str>, row: u16) -> String {
    let name = table.and_then(|table| number(ui, table, row, "name"));
    name.map_or_else(String::new, |name| ui.string(name as u32).to_string())
}

fn names(ui: &mut Ui, view: PropertyView) -> Names {
    const PROPERTIES: &str = "itempropdef";
    let kind = view.property;
    let subjects = table_in(ui, PROPERTIES, kind, "subtyperesref");
    let costs = number(ui, PROPERTIES, kind, "costtableresref");
    let costs = costs.and_then(|costs| table_in(ui, "iprp_costtable", costs as u16, "name"));
    let of_subject = |ui: &mut Ui| number(ui, subjects.as_deref()?, view.subtype, "param1resref");
    let parameters = number(ui, PROPERTIES, kind, "param1resref").or_else(|| of_subject(ui));
    let parameters = parameters.and_then(|table| table_in(ui, "iprp_paramtable", table as u16, "tableresref"));
    Names {
        property: name(ui, Some(PROPERTIES), kind),
        subject: name(ui, subjects.as_deref(), view.subtype),
        cost: name(ui, costs.as_deref(), view.cost),
        parameter: name(ui, parameters.as_deref(), view.parameter.into()),
    }
}

/// What an upgrade adds to an item, one property in a line, in the order of their letters (K1 0x0055f510, 0x0055e180). K2 has
/// a shorter list of the first five (0x00615ff0).
pub(super) fn properties(ui: &mut Ui, properties: &[PropertyView]) -> String {
    if ui.game() == Game::K2 {
        return properties.iter().take(5).map(|view| short_line(ui, *view)).collect();
    }
    let mut lines: Vec<String> = properties.iter().map(|view| property_line(ui, *view)).collect();
    lines.sort();
    let title = ui.string(texts::PROPERTIES);
    lines.into_iter().fold(format!("{title}:\n"), |text, line| text + &line + "\n")
}

fn short_line(ui: &mut Ui, view: PropertyView) -> String {
    let Names { property: mut line, subject, cost, .. } = names(ui, view);
    if !cost.is_empty() {
        line += if line.ends_with('+') { "" } else { ": " };
        line += &cost;
    }
    if !subject.is_empty() {
        line += if cost.is_empty() { ": " } else { ", " };
        line += &subject;
    }
    line + "\n"
}

fn property_line(ui: &mut Ui, view: PropertyView) -> String {
    if view.property == property::ENHANCEMENT {
        let [attack, damage] = [texts::ATTACK_BONUS, texts::DAMAGE].map(|text| ui.string(text));
        return format!("{attack} +{}, {damage} +{}", view.cost, view.cost);
    }
    let Names { property, subject, cost, parameter } = names(ui, view);
    let subject = if (view.property, view.subtype <= PHYSICAL) == (property::DAMAGE, true) {
        ui.string(texts::PHYSICAL).to_string()
    } else {
        subject
    };
    let words: Vec<String> = [subject, cost, parameter].into_iter().filter(|word| !word.is_empty()).collect();
    if words.is_empty() { property } else { format!("{property}: {}", words.join(", ")) }
}

/// What it takes to use an item and what it does, in the words and with the empty lines of the original (K1 0x0055f340).
pub(super) fn facts(ui: &mut Ui, item: &ItemView) -> String {
    let mut facts = Facts { ui, item, text: String::new() };
    if facts.base("itemtype").is_some_and(|kind| SILENT.contains(&kind)) {
        return String::new();
    }
    facts.feats();
    if facts.base("weapontype").unwrap_or(0) != 0 {
        facts.damage();
        facts.range();
        facts.critical();
        facts.on_hit();
        if facts.base("weaponsize") == Some(2) {
            facts.say(texts::BALANCED);
            facts.text += "\n\n";
        }
    }
    facts.attack();
    facts.defence();
    facts.uses();
    facts.immunities();
    facts.saves();
    facts.skills();
    facts.others();
    facts.text
}

/// The number behind the first word of a text such as "Penalty -2", which is how the original gets at it, too.
fn number_in(text: &str, sign: &str) -> i32 {
    let rest = text.trim_start().split_once(char::is_whitespace).map_or("", |(_, rest)| rest.trim_start());
    let digits = rest.strip_prefix(sign).unwrap_or(rest);
    let end = digits.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse().unwrap_or(0)
}

/// What stands before a colon, with the colon.
fn title_of(name: &str) -> String {
    name.split_once(':').map_or_else(|| name.to_owned(), |(title, _)| format!("{title}: "))
}

/// How much more damage it is, such as "+2" or "+1-6".
fn more([least, most]: [i32; 2]) -> String {
    if least == most { format!("+{least}") } else { format!("+{least}-{most}") }
}

/// Whether two bonuses to the damage are added up.
fn are_alike(one: &PropertyView, other: &PropertyView) -> bool {
    one.subtype == other.subtype || one.subtype.max(other.subtype) <= PHYSICAL
}

impl Facts<'_, '_> {
    fn string(&mut self, strref: u32) -> String {
        self.ui.string(strref).to_string()
    }

    fn say(&mut self, strref: u32) {
        let text = self.ui.string(strref);
        self.text += &text;
    }

    fn number(&mut self, table: &str, row: u16, column: &str) -> Option<i32> {
        number(self.ui, table, row, column)
    }

    fn base(&mut self, column: &str) -> Option<i32> {
        self.number("baseitems", self.item.base, column)
    }

    fn names(&mut self, view: PropertyView) -> Names {
        names(self.ui, view)
    }

    fn all(&self, kinds: &[u16]) -> Vec<PropertyView> {
        self.item.properties.iter().filter(|view| kinds.contains(&view.property)).copied().collect()
    }

    /// Those that no better one of the same kind makes useless (K1 0x00555610).
    fn best(&self, kinds: &[u16]) -> Vec<PropertyView> {
        let all = self.all(kinds);
        let is_beaten = |view: &PropertyView| {
            let is_same = |other: &&PropertyView| (other.property, other.subtype) == (view.property, view.subtype);
            all.iter().filter(is_same).any(|other| other.cost > view.cost)
        };
        all.iter().filter(|view| !is_beaten(view)).copied().collect()
    }

    /// The least and the most of a cost that stands for damage (K1 0x00555380).
    fn roll(&mut self, cost: u16) -> [i32; 2] {
        match self.number("iprp_damagecost", cost, "numdice") {
            None => [cost.into(); 2],
            Some(0) => [1, cost.into()],
            Some(dice) => [dice, dice * self.number("iprp_damagecost", cost, "die").unwrap_or(0)],
        }
    }

    fn rolls(&mut self, views: &[PropertyView]) -> [i32; 2] {
        let rolls = views.iter().map(|view| self.roll(view.cost));
        rolls.fold([0, 0], |[least, most], roll| [least + roll[0], most + roll[1]])
    }

    /// The feats that somebody needs (K1 0x00556490). Of those for armor only the one for the heaviest counts.
    fn feats(&mut self) {
        const ARMOR: [u16; 3] = [4, 6, 5];
        let feats = ["reqfeat0", "reqfeat1", "reqfeat2", "reqfeat3", "reqfeat4"].map(|column| self.base(column));
        let mut feats: Vec<u16> = feats.into_iter().flatten().map(|feat| feat as u16).collect();
        let heaviest = ARMOR.into_iter().find(|feat| feats.contains(feat));
        feats.retain(|feat| !ARMOR.contains(feat) || Some(*feat) == heaviest);
        feats.extend(self.all(&[property::ONLY_FEAT]).iter().map(|view| view.subtype));
        feats.retain(|feat| *feat != 0);
        if feats.is_empty() {
            return;
        }
        self.say(texts::FEATS);
        self.text += ":\n";
        for feat in feats {
            self.text += &name(self.ui, Some("feat"), feat).replacen(':', " - ", 1);
            self.text += "\n";
        }
        self.text += "\n";
    }

    /// K1 0x00556de0.
    fn damage(&mut self) {
        self.say(texts::DAMAGE);
        self.text += ": ";
        let own = self.base("damageflags").filter(|kinds| *kinds != 0).unwrap_or(8);
        let is_own = |view: &PropertyView| own >> view.subtype & 1 != 0;
        let bonuses = self.all(&[property::DAMAGE]);
        if self.all(&[property::NO_DAMAGE]).is_empty() {
            let kinds = self.kinds_of_damage(own);
            let dice = self.base("numdice").unwrap_or(0);
            let die = self.base("dietoroll").unwrap_or(0);
            let own_bonuses: Vec<PropertyView> = bonuses.iter().filter(|view| is_own(view)).copied().collect();
            let bonus = self.rolls(&own_bonuses);
            let sum = |kind| -> i32 { self.all(&[kind]).iter().map(|view| i32::from(view.cost)).sum() };
            let more = sum(property::ENHANCEMENT) - sum(property::DAMAGE_PENALTY);
            let [least, most] = [dice + bonus[0] + more, dice * die + bonus[1] + more];
            self.text += &format!("{kinds}{least}-{most}\n\n");
        } else {
            self.text += "0\n";
        }

        let versus = self.string(texts::VERSUS);
        for kind in [property::DAMAGE_ALIGNMENT, property::DAMAGE_RACE] {
            let all = self.all(&[kind]);
            if let Some(last) = all.last() {
                let (roll, names) = (more(self.rolls(&all)), self.names(*last));
                self.text += &format!("{}: {roll} {versus} {}\n\n", names.property, names.subject);
            }
        }
        for view in self.best(&[property::DAMAGE_REDUCTION]) {
            let names = self.names(view);
            let strength = number_in(&names.subject, "+");
            self.text += &format!("{}: +{strength} ({})\n\n", names.property, names.cost);
        }

        let mut separator = "";
        for (number, view) in bonuses.iter().enumerate().filter(|(_, view)| !is_own(view)) {
            let names = self.names(*view);
            if separator.is_empty() {
                // This comes again when the first ones have been added up with the weapon's own.
                self.text += &format!("{}: ", names.property);
            }
            if bonuses[..number].iter().any(|before| are_alike(before, view)) {
                continue;
            }
            let alike: Vec<PropertyView> = bonuses.iter().filter(|other| are_alike(other, view)).copied().collect();
            let kind = if view.subtype <= PHYSICAL { self.string(texts::PHYSICAL) } else { names.subject };
            let bonus = more(self.rolls(&alike));
            self.text += &format!("{separator}{bonus} {kind}");
            separator = ", ";
        }
        if !separator.is_empty() {
            self.text += "\n\n";
        }
    }

    /// The names of kinds of damage, each with a comma behind it (K1 0x005545d0).
    fn kinds_of_damage(&mut self, flags: i32) -> String {
        let physical = (flags & 7 != 0).then_some(texts::PHYSICAL);
        let others = (3..).zip(DAMAGE).filter(|(kind, _)| flags >> kind & 1 != 0).map(|(_, name)| name);
        physical.into_iter().chain(others).fold(String::new(), |kinds, kind| {
            let name = self.ui.string(kind);
            kinds + &name + ", "
        })
    }

    /// K1 0x005543b0.
    fn range(&mut self) {
        if self.base("rangedweapon").unwrap_or(0) == 0 {
            return;
        }
        let range = self
            .ui
            .table("baseitems")
            .and_then(|table| table.float(self.item.base.into(), table.column("maxattackrange")));
        self.say(texts::RANGE);
        self.text += &format!(": {}m\n\n", range.unwrap_or(0.0) as i32);
    }

    /// K1 0x00558950.
    fn critical(&mut self) {
        self.say(texts::CRITICAL);
        let [threat, times] = ["critthreat", "crithitmult"].map(|column| self.base(column).unwrap_or(0));
        let threat = if self.all(&[property::KEEN]).is_empty() { threat } else { 2 * threat };
        self.text += &format!(":\n{}-20,x{times}", 21 - threat);
        let massive = self.best(&[property::MASSIVE_CRITICALS]);
        let [least, most] = self.rolls(&massive);
        if [least, most] != [0, 0] {
            self.text += &format!(" +{least}-{most}");
        }
        self.text += "\n\n";
    }

    /// The chance in percent and the seconds that something lasts (K1 0x005554d0).
    fn chance(&mut self, view: PropertyView) -> [i32; 2] {
        let [chance, rounds] = ["effectchance", "durationrounds"]
            .map(|column| self.number("iprp_onhitdur", view.parameter.into(), column).unwrap_or(0));
        [chance, 3 * rounds]
    }

    /// K1 0x00558c10.
    fn on_hit(&mut self) {
        for view in self.all(&[property::ON_HIT]) {
            // What the original doesn't know it passes over.
            if view.subtype > 10 {
                continue;
            }
            let [on_hit, difficulty] = [texts::ON_HIT, texts::DIFFICULTY].map(|text| self.string(text));
            let Names { subject, cost, parameter, .. } = self.names(view);
            let line = match view.subtype {
                0..=5 => {
                    let [chance, seconds] = self.chance(view);
                    let [chances, unit] = [texts::CHANCE, texts::SECONDS].map(|text| self.string(text));
                    let against = self.number("iprp_onhitdc", view.cost, "value").unwrap_or(0);
                    format!("{on_hit}: {subject} {chance}% {chances}, {seconds} {unit}, {difficulty} {against}\n\n")
                }
                7 => {
                    let against = self.number("poison", view.parameter.into(), "dc_save").unwrap_or(0);
                    format!("{on_hit}: {parameter} {difficulty} {against}\n\n")
                }
                10 => format!("{on_hit}: {subject} , {cost}\n\n"),
                _ => format!("{on_hit}: {subject} {parameter} {cost}\n\n"),
            };
            self.text += &line;
        }
    }

    /// K1 0x0055e930, 0x005584c0.
    fn attack(&mut self) {
        let sum = |kinds: &[u16]| -> i32 { self.all(kinds).iter().map(|view| i32::from(view.cost)).sum() };
        let modifier = sum(&[property::ENHANCEMENT, property::ATTACK])
            - sum(&[property::ATTACK_PENALTY, property::OTHER_ATTACK_PENALTY]);
        let groups = [
            property::ENHANCEMENT_ALIGNMENT,
            property::ENHANCEMENT_RACE,
            property::ATTACK_ALIGNMENT,
            property::ATTACK_RACE,
        ];
        let has_groups = !self.all(&groups).is_empty();
        if modifier != 0 {
            self.say(texts::ATTACK);
            self.text += &format!(": {modifier:+}\n");
        } else if has_groups {
            self.say(texts::ATTACK);
            self.text += ": ";
        }
        let versus = self.string(texts::VERSUS);
        for kind in groups {
            let all = self.all(&[kind]);
            for (number, view) in all.iter().enumerate() {
                let is_same = |other: &&PropertyView| other.subtype == view.subtype;
                if all[..number].iter().any(|before| is_same(&before)) {
                    continue;
                }
                let sum: i32 = all.iter().filter(is_same).map(|view| i32::from(view.cost)).sum();
                let subject = self.names(*view).subject;
                self.text += &format!("+{sum} {versus} {subject}\n");
            }
        }
        // It comes for every item.
        self.text += "\n";
    }

    /// K1 0x005599d0.
    fn defence(&mut self) {
        let adds_up = self.base("ac_enchant") == Some(0);
        let bonuses = if adds_up { self.all(&[property::ARMOR]) } else { self.best(&[property::ARMOR]) };
        let bonus: i32 = bonuses.iter().map(|view| i32::from(view.cost)).sum();
        let penalties = self.all(&[property::ARMOR_PENALTY]);
        let best = self.best(&[property::ARMOR_PENALTY]);
        let penalty = penalties.first().filter(|view| best.contains(view)).map_or(0, |view| i32::from(view.cost));
        let defence = self.base("baseac").unwrap_or(0) + bonus - penalty;
        if defence != 0 {
            self.say(texts::DEFENCE);
            self.text += &format!(": {defence}\n\n");
        }
        if self.base("itemtype") != Some(CLOTHING)
            && let Some(dexterity) = self.base("dexbonus").filter(|bonus| *bonus >= 0)
        {
            self.say(texts::MOST_DEXTERITY);
            self.text += &format!(": +{dexterity}\n\n");
        }
        let versus = self.string(texts::VERSUS);
        let armor = [property::ARMOR_ALIGNMENT, property::ARMOR_DAMAGE, property::ARMOR_RACE];
        let damage = [property::DAMAGE_IMMUNITY, property::DAMAGE_RESISTANCE];
        for view in self.best(&[armor.as_slice(), &damage].concat()) {
            let Names { property, subject, cost, .. } = self.names(view);
            self.text += &if armor.contains(&view.property) {
                format!("+{cost} {versus} {subject}\n\n")
            } else {
                format!("{property}: {cost} {versus} {subject}\n\n")
            };
        }
    }

    /// How often its powers can be used.
    fn uses(&mut self) {
        const ONCE: u16 = 1;
        for (number, view) in self.all(&[property::POWER]).into_iter().enumerate() {
            if view.cost == ONCE {
                self.say(texts::ONCE);
            } else {
                self.say(texts::USES);
                self.text += ": ";
                match self.item.uses.get(number) {
                    Some([left, most]) if *most > 0 => {
                        self.text += &format!("{left}/{most}");
                    }
                    _ => self.say(texts::UNLIMITED),
                }
            }
            self.text += "\n\n";
        }
    }

    fn immunities(&mut self) {
        let all = self.all(&[property::IMMUNITY]);
        let Some(first) = all.first() else { return };
        let title = self.names(*first).property;
        let subjects: Vec<String> = all.into_iter().map(|view| self.names(view).subject).collect();
        self.text += &format!("{title}: {}\n\n", subjects.join(", "));
    }

    fn saves(&mut self) {
        let better = [property::SAVE, property::SPECIAL_SAVE];
        let worse = [property::SAVE_PENALTY, property::SPECIAL_SAVE_PENALTY];
        let list = self.best(&[better, worse].concat()).into_iter().map(|view| {
            let Names { subject, cost, .. } = self.names(view);
            if better.contains(&view.property) {
                format!("{subject} +{cost}")
            } else {
                format!("{subject} -{}", number_in(&cost, "-"))
            }
        });
        let list: Vec<String> = list.collect();
        self.list(texts::SAVES, &list);
    }

    fn skills(&mut self) {
        let list = self.best(&[property::SKILL, property::SKILL_PENALTY]).into_iter().map(|view| {
            let Names { subject, cost, .. } = self.names(view);
            if view.property == property::SKILL {
                format!("{subject} {cost}")
            } else {
                format!("{subject} -{}", number_in(&cost, "-"))
            }
        });
        let list: Vec<String> = list.collect();
        self.list(texts::SKILLS, &list);
    }

    fn list(&mut self, title: u32, list: &[String]) {
        if !list.is_empty() {
            self.say(title);
            self.text += &format!(": {}\n\n", list.join(", "));
        }
    }

    /// Everything else, one after the other (K1 0x0055a510).
    fn others(&mut self) {
        const EVERY: [u16; 6] = [
            property::FEAT,
            property::LIGHT,
            property::TRUE_SEEING,
            property::FREEDOM,
            property::ONLY_ALIGNMENT,
            property::ONLY_CLASS,
        ];
        const BEST: [u16; 8] = [
            property::ABILITY,
            property::DAMAGE_WEAKNESS,
            property::ABILITY_PENALTY,
            property::FORCE_RESISTANCE,
            property::REGENERATION,
            property::FORCE_REGENERATION,
            property::DEFLECTION,
            property::DEFLECTION_PENALTY,
        ];
        let best = self.best(&BEST);
        let item = self.item;
        for view in item.properties.iter().filter(|view| EVERY.contains(&view.property) || best.contains(view)) {
            let Names { property, subject, cost, .. } = self.names(*view);
            let line = match view.property {
                property::ABILITY => format!("{subject}: {cost}"),
                property::FEAT => format!("{property}: {subject}"),
                property::DAMAGE_WEAKNESS => {
                    let [title, versus, chances, unit] =
                        [texts::WEAKNESS, texts::VERSUS, texts::CHANCE, texts::SECONDS].map(|text| self.string(text));
                    let [chance, seconds] = self.chance(*view);
                    format!("{title}: {chance}% {chances}, {seconds}{unit} {versus} {subject}")
                }
                property::ABILITY_PENALTY => format!("{subject}: -{}", number_in(&cost, "-")),
                property::FORCE_RESISTANCE => {
                    format!("{}: +{}", self.string(texts::FORCE_RESISTANCE), number_in(&cost, ""))
                }
                property::REGENERATION | property::FORCE_REGENERATION => format!("{property}: {cost}"),
                property::ONLY_ALIGNMENT | property::ONLY_CLASS => {
                    format!("{}: {subject}", self.string(texts::ONLY))
                }
                // "Increase" and "Decrease", which stand behind a colon, are left out.
                property::DEFLECTION => format!("{}+{}", title_of(&property), view.cost),
                property::DEFLECTION_PENALTY => format!("{} -{}", title_of(&property), number_in(&cost, "-")),
                _ => property,
            };
            self.text += &format!("{line}\n\n");
        }
    }
}
