use ke_formats::ResRef;
use ke_reflect::Reflect;

use crate::{Attachment, ObjectId, Words};

/// What the pages of the menu of a running game show.
///
/// Numbers of texts are places in the talk table. Whatever the rules decide is decided here: the pages only show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuView {
    /// Whose pages there are. The player controls the first, and the others follow in the order in which they would take the
    /// lead. At home these are the character that the player made and all companions, by their numbers.
    pub people: Vec<PersonView>,
    /// Whether the party is at home: aboard the Ebon Hawk or in its hideout. The pages then show any of the people without
    /// giving him the lead (K1 0x0054eaa0).
    pub is_home: bool,
    /// The name of the character that the player made. K2 lists the saves of that one first.
    pub hero: String,
    /// The money of the party.
    pub credits: i32,
    /// What the party has and nobody wears, in the order of its inventory. Items that are hidden from the player are left
    /// out.
    pub items: Vec<ItemView>,
    /// Whether the leader has already used an item in this round of a fight (K1 0x006b25e0).
    pub has_used_item: bool,
    /// The quests that go on.
    pub quests: QuestList,
    /// Those that have ended.
    pub ended_quests: QuestList,
    /// What was said in conversations, the newest last. K1 keeps 64 lines (0x00626400).
    pub talk: Vec<TalkView>,
    /// What the game told the player, the newest last, as many as of the others.
    pub notices: Vec<NoticeView>,
    /// What K2 told him about fights, which it keeps apart from the rest (K2 0x00759820).
    pub fights: Vec<NoticeView>,
    /// Everybody who can be a companion, by number. Nobody knows of those that are None yet.
    pub companions: Vec<Option<CompanionView>>,
    /// The choice of companions that a script asks for.
    pub choice: Option<ChoiceOfParty>,
    /// Why the player can't choose for himself now, as the number of a text (K1 0x00693650, K2 0x0089e000).
    pub choice_refusal: Option<u32>,
}

/// Somebody whose pages the menu has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PersonView {
    /// The creature.
    pub object: ObjectId,
    /// The number of a companion. The character that the player made has none.
    pub companion: Option<u8>,
    /// Its tag in small letters. A few companions stand differently on their stage.
    pub tag: String,
    /// The name, first and last.
    pub name: Words,
    /// The picture of the face, which depends on the alignment.
    pub portrait: String,
    /// Whether it is a droid, which has other places for its equipment.
    pub is_droid: bool,
    /// The classes, in the order in which they were taken.
    pub classes: Vec<ClassView>,
    /// The points that experience has brought.
    pub experience: u32,
    /// How many are needed for the next level, when there is one.
    pub next_level: Option<u32>,
    /// Whether it can go up a level now.
    pub can_level_up: bool,
    /// The level that its experience is enough for.
    pub possible_level: u8,
    /// From 0, which is dark, to 100.
    pub alignment: u8,
    /// Hit points now and when healthy. An effect may lend some.
    pub hit_points: NumberView,
    /// See `hit_points`.
    pub max_hit_points: i32,
    /// Force points now, for those whose newest class has them.
    pub force_points: Option<NumberView>,
    /// See `force_points`.
    pub max_force_points: i32,
    /// The defence. An effect may change it.
    pub defence: NumberView,
    /// Strength, dexterity, constitution, intelligence, wisdom and charisma.
    pub abilities: [AbilityView; 6],
    /// The saving throws: fortitude, reflex and will.
    pub saves: [NumberView; 3],
    /// The effects at work that have a picture, by their rows in `effecticon.2da`.
    pub effects: Vec<u16>,
    /// Whether it has what being as light or as dark as one can be gives its class (K2 0x0084e6f0).
    pub mastery: bool,
    /// Its skills, by their rows in `skills.2da`.
    pub skills: Vec<SkillView>,
    /// Its feats as rows of `feat.2da`, in chains of up to three that build on each other (K1 0x006ce370).
    pub feats: Vec<Vec<u16>>,
    /// Its powers, in chains of up to three. Only those have any whose newest class uses the Force (K1 0x006ce0f0).
    pub powers: Vec<Vec<PowerView>>,
    /// The places for its equipment.
    pub places: Vec<PlaceView>,
    /// What the right hand does, armed or not.
    pub right_hand: HandView,
    /// What the left hand does, if it holds something or the weapon in the right hand has two ends.
    pub left_hand: Option<HandView>,
    /// How it fights by itself, by `AISTATE` in `aiscripts.2da`.
    pub style: u16,
    /// What it looks like, without what it holds in its hands.
    pub figure: Option<FigureView>,
}

/// A number, and by how much something changes it at the moment: above 0 for the better, below 0 for the worse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NumberView {
    /// The number with the change in it.
    pub value: i32,
    /// The change.
    pub change: i32,
}

/// A class of somebody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassView {
    /// The row in `classes.2da`.
    pub class: u8,
    /// The level in it.
    pub level: u8,
}

/// An ability of somebody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AbilityView {
    /// The score.
    pub score: NumberView,
    /// What the score adds to rolls. Armor and effects may change that of the dexterity.
    pub modifier: NumberView,
}

/// A skill of somebody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkillView {
    /// The rank that was learned.
    pub rank: i32,
    /// What everything else adds to it.
    pub bonus: i32,
}

/// A power of somebody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerView {
    /// The row in `spells.2da`.
    pub power: u16,
    /// How many Force points it costs somebody who is neither light nor dark.
    pub cost: i32,
    /// How many more it costs this person (K1 0x006acce0).
    pub surcharge: i32,
    /// Whether the person doesn't know it yet. K2 lets the player see that there are some that nobody teaches in the usual way
    /// (K2 0x0089aaa0).
    pub is_secret: bool,
}

/// A place for equipment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaceView {
    /// Its number: 0 head, 1 body, 3 hands, 4 right weapon, 5 left weapon, 7 left arm, 8 right arm, 9 implant, 10 belt. K2
    /// has a second pair of weapons in 18 and 19.
    pub slot: u8,
    /// Whether what is there always stays there (K2 0x008ab3f0: the column `equipslotslocked` of `appearance.2da`).
    pub is_locked: bool,
    /// What is in it.
    pub worn: Option<ItemView>,
    /// Whether the weapon in the other hand takes this one, too. The place then shows it in the dark (K1 0x006b9970).
    pub is_taken: bool,
    /// Why nothing can be changed here now, as the number of a text (K1 0x006b8eb0).
    pub refusal: Option<u32>,
    /// What else of [`MenuView::items`] goes into this place, also for others only.
    pub choices: Vec<ChoiceView>,
}

/// An item that goes into a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceView {
    /// The item.
    pub item: ObjectId,
    /// Whether this person can wear it.
    pub fit: Fit,
}

/// Whether somebody can wear an item in a place (K1 0x006b9470).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// He can.
    Fits,
    /// He lacks what it needs.
    Refused,
    /// It doesn't go with the weapon in the other hand.
    Unpaired,
}

/// What a hand does in a fight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HandView {
    /// The least and the most damage.
    pub damage: [i32; 2],
    /// Whether effects and properties make it more than the weapon alone.
    pub is_damage_raised: bool,
    /// What is added to its attack rolls.
    pub attack: i32,
    /// Whether that is more than the attack bonus of the classes.
    pub is_attack_raised: bool,
}

/// An item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemView {
    /// The item.
    pub object: ObjectId,
    /// What it is called.
    pub name: Words,
    /// What is told about it.
    pub description: Words,
    /// The name of its picture.
    pub icon: String,
    /// The row in `baseitems.2da`.
    pub base: u16,
    /// How many there are in one.
    pub count: u32,
    /// How many charges are left.
    pub charges: u8,
    /// How often each power of the item can be used now, and at most, in the order of its properties that have one. 0 at
    /// most means that it never runs out (K1 0x0055a510, 0x00555a60).
    pub uses: Vec<[u16; 2]>,
    /// What it does, in the order of its template. What waits for an upgrade is left out.
    pub properties: Vec<PropertyView>,
    /// Whether the player hasn't seen it in the inventory yet.
    pub is_new: bool,
    /// Whether the story needs it.
    pub is_plot: bool,
    /// Whether it can be worn at all.
    pub is_wearable: bool,
    /// Whether the leader could use it (K1 0x00616520, 0x0051b440).
    pub is_usable: bool,
    /// Why it can't be used now, as the number of a text (K1 0x006b44d0).
    pub refusal: Option<u32>,
}

/// Something an item does, in the numbers of its template.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PropertyView {
    /// The row in `itempropdef.2da`.
    pub property: u16,
    /// What of that.
    pub subtype: u16,
    /// The row in `iprp_costtable.2da`, which names the table for the next one.
    pub cost_table: u8,
    /// How much.
    pub cost: u16,
    /// The row in `iprp_paramtable.2da`, which names the table for the next one.
    pub parameter_table: u8,
    /// How often, how long, or whatever else belongs to it.
    pub parameter: u8,
}

/// What somebody looks like.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FigureView {
    /// The model of the body.
    pub model: ResRef,
    /// The texture that takes the place of the model's own.
    pub texture: Option<ResRef>,
    /// What hangs on it: the head, a mask.
    pub attachments: Vec<Attachment>,
}

/// Quests in the order that the player has chosen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestList {
    /// The order.
    pub order: QuestOrder,
    /// The quests.
    pub quests: Vec<QuestView>,
}

/// The order of a list of quests (K1 0x00676530).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum QuestOrder {
    /// The newest entry first.
    #[default]
    Received,
    /// By the letters of their names.
    Name,
    /// The most important one first.
    Priority,
    /// By the planet.
    Planet,
}

/// A quest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestView {
    /// Its tag, by which commands name it.
    pub tag: String,
    /// What it is called.
    pub name: Words,
    /// The newest entry.
    pub text: Words,
    /// The row in `planetary.2da` of where it takes place. None for quests that don't belong to one planet.
    pub planet: Option<u8>,
    /// Whether the player hasn't read the newest entry yet.
    pub is_new: bool,
}

/// A line of a conversation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TalkView {
    /// Who said it. Without a name only the line is shown.
    pub speaker: String,
    /// The line, with the names in it.
    pub line: String,
}

/// Something the game told the player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoticeView {
    /// The words.
    pub text: String,
    /// Whether it is shown in red (K1 0x00626920).
    pub is_warning: bool,
}

/// The map of an area, as far as the party has seen it.
///
/// Places on it are units from its top left corner. It is 440 of them wide and 256 tall in K1 (0x00578c60), and 588 by 294 in
/// K2 (0x005f6b90).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapView {
    /// The name of the area.
    pub area: Words,
    /// The picture, such as `lbl_map_m02aa`, which is 512 units wide and cut off at the right. Areas without a map have none.
    pub picture: Option<String>,
    /// How many columns and rows of cells hide what nobody has seen (K1 0x006943d0).
    pub cells: [u32; 2],
    /// Whether each cell has been seen. There is one more in each row and column than `cells` says, because they lie on the
    /// corners of the grid.
    pub seen: Vec<bool>,
    /// The notes that the party has found, in the order of the original's list, which begins with the last one of the area
    /// (K1 0x00692c70).
    pub notes: Vec<MapNoteView>,
    /// Where the members of the party are, the leader first. None for those that are outside of it.
    pub members: Vec<Option<[i32; 2]>>,
    /// Which way the leader looks on it, in degrees against the clock from the right.
    pub heading: f32,
    /// How many degrees it is turned against the world: 0, 90, 180 or 270 (K1 0x00578ed0).
    pub turn: u16,
    /// K2: something jams it. The page shows only noise, and there is no small map (K2 0x00894320, 0x00750790).
    pub is_jammed: bool,
    /// Why the party can't be chosen and nobody can go home from here, as the number of a text (K1 0x00693650). The map of K2
    /// has no button for the party, and this only bars the way home (0x00894320).
    pub choice_refusal: Option<u32>,
    /// What the button for the way home says, as the number of a text. Scripts set it.
    pub way_home: Option<u32>,
    /// What the player is asked before he goes home, as the number of a text. Without one the way is closed.
    pub way_home_question: Option<u32>,
}

/// A note on the map.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapNoteView {
    /// The waypoint.
    pub object: ObjectId,
    /// Where it is.
    pub place: [i32; 2],
    /// What it says.
    pub text: Words,
}

/// Somebody who can come along.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompanionView {
    /// The name.
    pub name: Words,
    /// The picture of the face.
    pub portrait: String,
    /// The row in `classes.2da` of the newest class.
    pub class: u8,
    /// The level in all classes together.
    pub level: u8,
    /// From 0, which is dark, to 100.
    pub alignment: u8,
    /// Whether he can be chosen now.
    pub is_selectable: bool,
    /// Whether he travels with the party.
    pub is_member: bool,
    /// What he looks like, and his tag in small letters. K2 shows him in the round.
    pub figure: Option<FigureView>,
    /// See `figure`.
    pub tag: String,
}

/// A choice of companions that a script asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChoiceOfParty {
    /// The numbers of those who have to come along.
    pub required: Vec<u8>,
    /// Whether the player can leave it without an answer. In K1 he never can.
    pub can_keep: bool,
}
