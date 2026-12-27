//! A campaign that begins in the middle of its story.
//!
//! There are no saves of the second game to begin from. Whoever wants to play a later part says what the parts before have left
//! behind: how far the character is, whom it has met, what it owns, and what the scripts have noted.

use ke_formats::{Game, ResRef};
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::{Alignment, ClassId};

use crate::content::Content;
use crate::globals::Global;
use crate::growth;
use crate::item;
use crate::journal;
use crate::object::Object;
use crate::party;
use crate::world::World;

/// What the story up to here has left behind. Every part names the script or file of the game that it was read from.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Midway {
    /// The module where the story goes on.
    pub module: ResRef,
    /// The tag of the waypoint to arrive at. Without one it is the entry of the module.
    pub waypoint: String,
    /// What the player's character is.
    pub class: ClassId,
    /// All the experience that it has got. It and the companions take the levels for it with the choices of the game.
    pub experience: u32,
    /// Where it stands between dark, 0, and light, 100.
    pub alignment: u8,
    /// Its money.
    pub credits: i32,
    /// The global variables that no longer have their first value.
    pub globals: Vec<Noted>,
    /// Who can come along.
    pub companions: Vec<Met>,
    /// K2: the creatures that go along with one of them.
    pub puppets: Vec<Attached>,
    /// What the party owns.
    pub items: Vec<Owned>,
    /// The quests that have begun.
    pub quests: Vec<Begun>,
}

/// A global variable.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Noted {
    /// Its name in `globalcat.2da`.
    pub name: String,
    /// Its value.
    pub value: Global,
    /// Who gives it that value.
    pub from: String,
}

/// Somebody who can come along.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Met {
    /// The row in `npc.2da`.
    pub number: u8,
    /// The template of the creature.
    pub template: ResRef,
    /// K2: what the player means to it, from 0 to 100.
    pub influence: i32,
    /// Where the player meets it.
    pub from: String,
}

/// A creature that goes along with a companion.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Attached {
    /// Its number, from 0.
    pub number: u8,
    /// The template of the creature.
    pub template: ResRef,
    /// The number of the companion.
    pub owner: u8,
    /// Where the player meets it.
    pub from: String,
}

/// Some items of one kind.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Owned {
    /// Their template.
    pub item: ResRef,
    /// How many.
    pub count: i32,
    /// Where they were found.
    pub from: String,
}

/// A quest.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Begun {
    /// Its tag in `global.jrl`.
    pub tag: String,
    /// The number of its entry.
    pub state: i32,
    /// Who gives it that entry.
    pub from: String,
}

impl Midway {
    /// Lets a new campaign, in which the player's character has just been made, be this far. The module has to be opened
    /// afterwards.
    ///
    /// # Errors
    ///
    /// Fails with the name of the first thing that the game doesn't have.
    pub fn prepare(&self, world: &mut World, content: &Content) -> Result<(), String> {
        for Noted { name, value, .. } in &self.globals {
            world.globals.set(name, value.clone());
            if world.globals.get(name) != Some(value) {
                return Err(format!("the global variable {name}"));
            }
        }
        let player = world.party.player;
        // They bring experience, too, which is in the sum already.
        for Begun { tag, state, .. } in &self.quests {
            journal::advance(world, content, &tag.as_str().into(), *state);
            if world.journal.state(tag.as_bytes()) != *state {
                return Err(format!("the quest {tag}"));
            }
        }
        self.raise(world, content, player);
        for Met { number, template, influence, .. } in &self.companions {
            let companion = world.party.companions.get_mut(usize::from(*number));
            companion.ok_or_else(|| format!("the companion {number}"))?.influence = *influence;
            if !party::meet(world, content, *number, *template) {
                return Err(format!("the companion {template}"));
            }
        }
        for Attached { number, template, owner, .. } in &self.puppets {
            if !party::attach(world, content, *number, *template, *owner) {
                return Err(format!("the puppet {template}"));
            }
        }
        item::give_credits(world, player, self.credits);
        for Owned { item, count, .. } in &self.items {
            if !item::give(world, content, player, *item, *count) {
                return Err(format!("the item {item}"));
            }
        }
        // Nobody has to hear now of what was long ago.
        world.party.summary = party::Summary::default();
        Ok(())
    }

    /// Gives the character its alignment and its levels, before the companions follow it in both.
    fn raise(&self, world: &mut World, content: &Content, player: ObjectId) {
        world.party.experience = self.experience;
        if let Some(creature) = world.objects.get_mut(player).and_then(Object::creature_mut) {
            creature.sheet.alignment = Alignment::new(self.alignment.into());
            creature.sheet.experience = 0;
        }
        if content.game() == Game::K2 {
            party::note_alignment(world, self.alignment);
        }
        growth::receive(world, content, player, self.experience);
        growth::level_up_by_itself(world, content, player);
    }
}
