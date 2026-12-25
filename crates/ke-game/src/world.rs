use ke_frame::ObjectId;
use ke_reflect::binary::{DocumentError, from_document, to_document};
use ke_reflect::{Reflect, hash};

use crate::area::{Area, Destination, Module};
use crate::campaign::Campaign;
use crate::clock::Clock;
use crate::combat;
use crate::creation::Creation;
use crate::effect;
use crate::event::Events;
use crate::faction::Factions;
use crate::flight::Flights;
use crate::globals::Globals;
use crate::item::Supplies;
use crate::journal::Journal;
use crate::messages::Messages;
use crate::minigame;
use crate::module::Visits;
use crate::movement::{Control, Trail};
use crate::object::{Ghosts, Object, ObjectType, Objects};
use crate::party::Party;
use crate::random::Streams;
use crate::script::Parameters;
use crate::target::Target;
use crate::turn::{Level, Turns};

/// The whole state of the game, in parts.
///
/// Nothing else keeps state, and nothing in here points to anything outside: it can be copied, compared, stored and
/// read back. A function takes the parts it needs, such as `&mut Objects` and `&Party`, so that its signature says what
/// it can change.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct World {
    /// The game's time.
    pub clock: Clock,
    /// The random numbers of each part of the game.
    pub random: Streams,
    /// Everything scripts can name.
    pub objects: Objects,
    /// What is still to be seen of objects that are gone.
    pub ghosts: Ghosts,
    /// What the player was told.
    pub messages: Messages,
    /// Who has its turn when.
    pub turns: Turns,
    /// What happens later.
    pub events: Events,
    /// The module.
    pub module: Module,
    /// The area.
    pub area: Area,
    /// Where the party goes after this step, when a script, a door or the player asked for that.
    pub destination: Option<Destination>,
    /// What is left of the modules where the party was before.
    pub visits: Visits,
    /// Who talks with whom.
    pub dialogue: crate::dialogue::Dialogue,
    /// What covers the picture or takes its place.
    pub cinema: crate::cinema::Cinema,
    /// The player's character and its companions.
    pub party: Party,
    /// What they have together.
    pub supplies: Supplies,
    /// How far the quests are.
    pub journal: Journal,
    /// How the player steers the leader.
    pub control: Control,
    /// Where he has gone, and how far his companions have followed.
    pub trail: Trail,
    /// What the leader has before it.
    pub target: Target,
    /// What the factions think of each other.
    pub factions: Factions,
    /// What fights keep.
    pub combat: combat::Field,
    /// Pazaak, races and turrets.
    pub minigame: minigame::State,
    /// What effects need beside the objects that they are on.
    pub effects: effect::Field,
    /// What flies.
    pub flights: Flights,
    /// The new character or the new level that the player is working on.
    pub creation: Option<Creation>,
    /// The variables of the campaign.
    pub globals: Globals,
    /// What belongs to the whole campaign and to no family.
    pub campaign: Campaign,
    /// The number that `GetRunScriptVar` gives: the last one that a script passed to `ExecuteScript`, whichever it was
    /// (K1 0x00535b70).
    pub run_script_variable: i32,
    /// What the last dialogue gave to a script.
    pub script_parameters: Parameters,
}

impl World {
    /// A world with nothing in it. The same seed gives the same campaign.
    pub fn new(seed: u32) -> Self {
        Self {
            clock: Clock::default(),
            random: Streams::new(seed),
            objects: Objects::default(),
            ghosts: Ghosts::default(),
            messages: Messages::default(),
            turns: Turns::default(),
            events: Events::default(),
            module: Module::default(),
            area: Area::default(),
            destination: None,
            visits: Visits::default(),
            dialogue: crate::dialogue::Dialogue::default(),
            cinema: crate::cinema::Cinema::default(),
            party: Party::default(),
            journal: Journal::default(),
            supplies: Supplies::default(),
            control: Control::default(),
            trail: Trail::default(),
            target: Target::default(),
            factions: Factions::default(),
            combat: combat::Field::default(),
            minigame: minigame::State::default(),
            effects: effect::Field::default(),
            flights: Flights::default(),
            creation: None,
            globals: Globals::default(),
            campaign: Campaign::default(),
            run_script_variable: -1,
            script_parameters: Parameters::default(),
        }
    }

    /// The whole state in the form in which files hold it.
    pub fn store(&self) -> Vec<u8> {
        to_document(self)
    }

    /// Reads what [`Self::store`] gives. The game goes on from there as if nothing had happened.
    ///
    /// # Errors
    ///
    /// Fails when the file is damaged or comes from a newer program.
    pub fn restore(file: &[u8]) -> Result<Self, DocumentError> {
        let mut world: Self = from_document(file)?;
        world.objects.rebuild();
        Ok(world)
    }

    /// A number that stands for the whole state. Two worlds with the same one have gone the same way.
    pub fn hash(&self) -> u64 {
        hash(self)
    }

    /// Takes in a new object. It has turns from now on, unless it is of a type that never does anything. It isn't in the
    /// area before [`enter`](crate::area::enter).
    pub fn add(&mut self, object: Object) -> ObjectId {
        let kind = object.object_type();
        let id = self.objects.add(object);
        self.give_turns(id, kind);
        id
    }

    /// Takes in an object again that was away with its module. It has its number and its turns as if it were new.
    pub(crate) fn put_back(&mut self, object: Object) {
        let (id, kind) = (object.id(), object.object_type());
        self.objects.put_back(object);
        self.give_turns(id, kind);
    }

    fn give_turns(&mut self, id: ObjectId, kind: ObjectType) {
        if !matches!(kind, ObjectType::Module | ObjectType::Area | ObjectType::Waypoint | ObjectType::Sound) {
            self.turns.set(id, Level::Idle);
        }
    }

    /// Whether an object has no life left (K1 0x004cb810). Members of the party never die, they only lie on the ground
    /// (0x004ef820), and things that the story protects don't break (0x00588ab0).
    pub fn is_dead(&self, id: ObjectId) -> bool {
        let Some(object) = self.objects.get(id) else { return false };
        match object.object_type() {
            ObjectType::Module | ObjectType::Area => false,
            ObjectType::Creature if self.party.contains(id) => false,
            ObjectType::Door | ObjectType::Placeable if object.plot => false,
            _ => object.all_hit_points() < 1,
        }
    }
}
