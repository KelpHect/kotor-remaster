//! What an object is about to do, in the form of the original's saves: actions with a number and up to thirteen parameters
//! (K1 0x004cea20, 0x004cc7e0, 0x0057f4a0). The numbers of both games are the same, and K2 has some more (K2 0x005d56b0).

use ke_formats::ResRef;
use ke_formats::gff::{Struct, Value};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_rules::{FlightPath, PowerId, Slot, TrapWork};
use ke_script::Continuation;

use super::numbers::{Numbers, change_script};
use crate::animation::{self, Animation};
use crate::content::Content;
use crate::dialogue::{self, Start, Volume};
use crate::item::{Laying, Order, Usage};
use crate::movement::{self, Gait, Line, Target, Walk};
use crate::object::handling::{self, Deed};
use crate::power::{self, Cast, Casting, Means, Stage};
use crate::task::{Task, Tasks};
use crate::trap;

/// What an action works with. The numbers are those of the files.
#[derive(Clone, Debug)]
enum Parameter {
    Int(i32),
    Float(f32),
    Object(ObjectId),
    Text(Vec<u8>),
    Script(Continuation),
}

/// An action.
struct Entry {
    id: u32,
    parameters: Vec<Parameter>,
}

mod number {
    pub(super) const MOVE: u32 = 1;
    /// Looks whether somebody has got far enough away.
    pub(super) const CHECK_FLIGHT: u32 = 3;
    pub(super) const JUMP: u32 = 5;
    pub(super) const PLAY_ANIMATION: u32 = 6;
    pub(super) const PICK_UP: u32 = 7;
    pub(super) const PUT_ON: u32 = 8;
    pub(super) const PUT_DOWN: u32 = 9;
    pub(super) const TAKE_OFF: u32 = 11;
    pub(super) const SPEAK: u32 = 14;
    pub(super) const CAST: u32 = 15;
    /// Looks whether a walk to an object has ended near enough.
    pub(super) const CHECK_MOVE: u32 = 17;
    pub(super) const FACE_OBJECT: u32 = 19;
    pub(super) const OPEN: u32 = 20;
    pub(super) const CLOSE: u32 = 21;
    pub(super) const PLAY_SOUND: u32 = 23;
    pub(super) const TALK: u32 = 24;
    pub(super) const DISABLE_MINE: u32 = 25;
    pub(super) const RECOVER_MINE: u32 = 26;
    pub(super) const FLAG_MINE: u32 = 27;
    pub(super) const LAY_MINE: u32 = 29;
    pub(super) const WAIT: u32 = 30;
    pub(super) const RESUME_TALK: u32 = 32;
    pub(super) const GIVE: u32 = 34;
    pub(super) const TAKE: u32 = 35;
    pub(super) const DO_COMMAND: u32 = 37;
    pub(super) const UNLOCK: u32 = 38;
    pub(super) const LOCK: u32 = 39;
    pub(super) const USE: u32 = 40;
    /// Only in K2.
    pub(super) const CUT_OPEN: u32 = 67;
    /// The same as `CHECK_FLIGHT`, for a place.
    pub(super) const CHECK_FLIGHT_FROM_PLACE: u32 = 44;
    pub(super) const WANDER: u32 = 45;
    pub(super) const USE_ITEM: u32 = 46;
    pub(super) const JUMP_TO_OBJECT: u32 = 48;
    pub(super) const FACE_PLACE: u32 = 49;
    pub(super) const FOLLOW_LEADER: u32 = 61;
    pub(super) const BARK: u32 = 62;
    /// Looks whether a companion has come back to the trail of the leader.
    pub(super) const CHECK_RETURN: u32 = 64;
    /// Only in K2, like the next one.
    pub(super) const FOLLOW_OWNER: u32 = 70;
    pub(super) const SWITCH_WEAPONS: u32 = 71;
}

/// Bits of the sixth parameter of a walk (K1 0x004f8b60).
const RUNS: i32 = 1;
const HAS_LIMIT: i32 = 4;

/// Bits of the tenth parameter of a cast beside the path of what flies: it is only for show (K1 0x004f9460).
const IS_FAKE: i32 = i32::MIN;
/// How somebody casts who does it as an ability of his own, and who does it for nothing. Other numbers are the place of a
/// class among his classes.
const MEANS: [(i32, Means); 2] = [(254, Means::Ability), (255, Means::Free)];
/// The paths of what flies.
const PATHS: [(i32, FlightPath); 4] = [
    (1, FlightPath::Homing),
    (2, FlightPath::Ballistic),
    (3, FlightPath::HighBallistic),
    (5, FlightPath::Accelerating),
];

fn runs(gait: Gait) -> i32 {
    if gait == Gait::Run { RUNS } else { 0 }
}

fn gait(flags: i32) -> Gait {
    if flags & RUNS != 0 { Gait::Run } else { Gait::Walk }
}

/// How loud somebody speaks (K1 0x00544090).
const VOLUMES: [(i32, Volume); 5] =
    [(1, Volume::Talk), (2, Volume::Shout), (3, Volume::Whisper), (13, Volume::SilentTalk), (14, Volume::SilentShout)];

/// What is done with mines.
const MINES: [(u32, TrapWork); 3] = [
    (number::DISABLE_MINE, TrapWork::Disable),
    (number::RECOVER_MINE, TrapWork::Recover),
    (number::FLAG_MINE, TrapWork::Flag),
];

impl Entry {
    /// The action that a task is, in this area.
    fn new(task: &Task, area: ObjectId) -> Option<Self> {
        use Parameter::{Float, Int, Object, Script, Text};
        let floats = |place: Vec3| place.to_array().map(Float).into_iter();
        let (id, parameters) = match task {
            Task::Do(piece) => (number::DO_COMMAND, vec![Script(piece.clone())]),
            Task::Wait(millis) => (number::WAIT, vec![Float(*millis as f32 / 1000.0)]),
            Task::Sound(name) => (number::PLAY_SOUND, vec![Text(name.as_str().into())]),
            Task::Animate(task) => {
                // The last one says that it begins only now.
                let parameters = vec![Int(task.animation.0.into()), Float(task.speed), Float(task.seconds), Int(1)];
                (number::PLAY_ANIMATION, parameters)
            }
            Task::FaceObject(object) => (number::FACE_OBJECT, vec![Object(*object)]),
            Task::Walk(walk) => {
                let limit = walk.limit.map(|millis| millis as f32 / 1000.0);
                let flags = runs(walk.gait) | if limit.is_some() { HAS_LIMIT } else { 0 };
                let how = [
                    Object(area),
                    Object(walk.object),
                    Int(flags),
                    Float(walk.range),
                    Int(0),
                    Float(limit.unwrap_or_default()),
                    Float(0.0),
                    Float(0.0),
                    Int(0),
                    Int(0),
                ];
                (number::MOVE, floats(walk.goal).chain(how).collect())
            }
            Task::Move(order) => match *order {
                movement::Order::Approach { object, gait, range } => {
                    let how = vec![Object(object), Int(runs(gait)), Float(range), Float(range), Int(0)];
                    (number::CHECK_MOVE, how)
                }
                movement::Order::Jump { to, line } => {
                    let is_straight = Int((line == Line::Free).into());
                    match to {
                        Target::Object(object) => (number::JUMP_TO_OBJECT, vec![Object(object), is_straight]),
                        Target::Place(place, direction) => {
                            let how = [Object(area), is_straight].into_iter().chain(floats(direction));
                            (number::JUMP, floats(place).chain(how).collect())
                        }
                    }
                }
                movement::Order::Flee { from, gait, range, tries } => {
                    let how = [Int(runs(gait)), Float(range), Int(tries as i32)];
                    match from {
                        Target::Object(object) => {
                            (number::CHECK_FLIGHT, [Object(object)].into_iter().chain(how).collect())
                        }
                        Target::Place(place, _) => {
                            (number::CHECK_FLIGHT_FROM_PLACE, floats(place).chain(how).collect())
                        }
                    }
                }
                movement::Order::Wander { around } => (number::WANDER, floats(around).chain([Object(area)]).collect()),
                movement::Order::FacePlace(place) => (number::FACE_PLACE, floats(place).collect()),
                movement::Order::FollowLeader => (number::FOLLOW_LEADER, vec![]),
                // No script of the games asks for it.
                movement::Order::Follow { .. } => return None,
                movement::Order::FollowOwner { range } => (number::FOLLOW_OWNER, vec![Float(range)]),
                movement::Order::BeThere { place, range } => {
                    let how = [Object(area), Object(ObjectId::INVALID), Int(RUNS), Float(range)];
                    (number::CHECK_RETURN, floats(place).chain(how).collect())
                }
            },
            // Fights begin anew.
            Task::Combat(_) => return None,
            // Going after the target belongs to the walk.
            Task::Power(power::Order::Follow(_)) => return None,
            Task::Power(power::Order::Begin(casting) | power::Order::Cast(casting, _)) => {
                let Casting { what: Cast { power, target, place, .. }, means, path, is_fake } = *casting;
                let class = match means {
                    Means::Force(place) => place.into(),
                    _ => MEANS.iter().find(|(_, other)| *other == means)?.0,
                };
                let path =
                    path.and_then(|path| PATHS.iter().find(|(_, other)| *other == path)).map_or(0, |(path, _)| *path);
                let flags = path | if is_fake { IS_FAKE } else { 0 };
                let what = [Int(power.0.into()), Int(class), Int(0), Int(0), Int(0), Object(target)];
                let how = [Int(flags), Int(-1), Int(255)];
                let place = place.to_array().map(Float);
                (number::CAST, what.into_iter().chain(place).chain(how).collect())
            }
            Task::Dialogue(order) => match order {
                dialogue::Order::Start(Start { target, file, private, from_afar, has_walked, stand_in }) => {
                    let flags = [*private, !has_walked, *from_afar].map(|flag| Int(flag.into()));
                    let whom = [Object(*target), Text(file.as_bytes().to_vec())];
                    (number::TALK, whom.into_iter().chain(flags).chain([Object(*stand_in)]).collect())
                }
                dialogue::Order::Resume => (number::RESUME_TALK, vec![]),
                dialogue::Order::Say(words, volume) => {
                    let volume = VOLUMES.iter().find(|(_, other)| other == volume)?.0;
                    (number::SPEAK, vec![Text(words.as_bytes().to_vec()), Int(volume)])
                }
                dialogue::Order::Bark(text) => (number::BARK, vec![Int(*text)]),
            },
            Task::Handle(task) => match task.deed {
                Deed::Open => (number::OPEN, vec![Object(task.thing), Int(0)]),
                Deed::Close => (number::CLOSE, vec![Object(task.thing), Int(0)]),
                Deed::Lock => (number::LOCK, vec![Object(task.thing)]),
                Deed::Unlock { tool } => {
                    let (tool, property) = tool.unwrap_or_default();
                    (number::UNLOCK, vec![Object(task.thing), Object(tool), Int(property as i32)])
                }
                Deed::Use => (number::USE, vec![Object(task.thing)]),
                Deed::CutOpen => (number::CUT_OPEN, vec![Object(task.thing)]),
            },
            Task::Mine(order) => {
                let id = MINES.iter().find(|(_, work)| *work == order.work)?.0;
                (id, vec![Object(order.mine)])
            }
            Task::Item(order) => match *order {
                Order::PutOn { item, slot } => (number::PUT_ON, vec![Object(item), Int(slot.mask() as i32), Int(0)]),
                Order::TakeOff { item } => (number::TAKE_OFF, vec![Object(item), Object(ObjectId::INVALID), Int(0)]),
                Order::PickUp { item, .. } => (number::PICK_UP, vec![Object(item), Object(ObjectId::INVALID), Int(0)]),
                Order::PutDown { item, place, .. } => {
                    let place = place.to_array().map(Float);
                    (number::PUT_DOWN, [Object(item)].into_iter().chain(place).chain([Int(0)]).collect())
                }
                Order::Give { item, to, count } => {
                    (number::GIVE, vec![Object(item), Object(to), Int(0), Int(count.unwrap_or(-1))])
                }
                Order::Take { item, from } => (number::TAKE, vec![Object(item), Object(from), Int(1)]),
                Order::SwitchWeapons => (number::SWITCH_WEAPONS, vec![]),
                Order::Lay(Laying { item, target, place, .. }) => {
                    let place = place.to_array().map(Float);
                    (number::LAY_MINE, [Object(item), Object(target)].into_iter().chain(place).collect())
                }
                Order::Use(Usage { item, property, target, place, .. }) => {
                    let place = place.to_array().map(Float);
                    let what = [Object(item), Int(property as i32), Int(0), Object(target)];
                    (number::USE_ITEM, what.into_iter().chain(place).collect())
                }
            },
        };
        Some(Self { id, parameters })
    }

    /// The task that an action is, when this engine has one.
    fn task(&self) -> Option<Task> {
        let int = |at: usize| match self.parameters.get(at)? {
            Parameter::Int(value) => Some(*value),
            _ => None,
        };
        let float = |at: usize| match self.parameters.get(at)? {
            Parameter::Float(value) => Some(*value),
            _ => None,
        };
        let object = |at: usize| match self.parameters.get(at)? {
            Parameter::Object(value) => Some(*value),
            _ => None,
        };
        let text = |at: usize| match self.parameters.get(at)? {
            Parameter::Text(value) => Some(value.as_slice()),
            _ => None,
        };
        let place = |at: usize| Some(Vec3::new(float(at)?, float(at + 1)?, float(at + 2)?));
        let handle = |deed: Deed| Some(Task::Handle(handling::Task::new(deed, object(0)?)));
        let line = |at: usize| Some(if int(at)? != 0 { Line::Free } else { Line::Any });
        let flight = |from: Target, at: usize| {
            let (gait, range) = (gait(int(at)?), float(at + 1)?);
            Some(movement::Order::Flee { from, gait, range, tries: u32::try_from(int(at + 2)?).ok()? })
        };
        let first = self.parameters.first();
        Some(match self.id {
            number::DO_COMMAND => match first? {
                Parameter::Script(piece) => Task::Do(piece.clone()),
                _ => return None,
            },
            number::WAIT => Task::Wait((float(0)? * 1000.0) as u64),
            number::PLAY_SOUND => Task::Sound(ResRef::from_bytes(text(0)?)?),
            number::PLAY_ANIMATION => Task::Animate(animation::Task {
                animation: Animation(u16::try_from(int(0)?).ok()?),
                speed: float(1)?,
                seconds: float(2)?,
                is_heard: false,
            }),
            number::FACE_OBJECT => Task::FaceObject(object(0)?),
            number::MOVE => {
                let flags = int(5)?;
                let walk = Walk::to(place(0)?).at(gait(flags)).within(float(6)?).toward(object(4)?);
                let limit = float(8).filter(|_| flags & HAS_LIMIT != 0);
                Task::Walk(limit.map_or(walk, |seconds| walk.for_at_most((seconds * 1000.0) as u64)))
            }
            number::CHECK_MOVE => {
                let (object, gait, range) = (object(0)?, gait(int(1)?), float(2)?);
                Task::Move(movement::Order::Approach { object, gait, range })
            }
            number::CHECK_FLIGHT => Task::Move(flight(Target::Object(object(0)?), 1)?),
            number::CHECK_FLIGHT_FROM_PLACE => Task::Move(flight(Target::Place(place(0)?, Vec3::ZERO), 3)?),
            number::JUMP_TO_OBJECT => {
                Task::Move(movement::Order::Jump { to: Target::Object(object(0)?), line: line(1)? })
            }
            number::JUMP => {
                Task::Move(movement::Order::Jump { to: Target::Place(place(0)?, place(5)?), line: line(4)? })
            }
            number::WANDER => Task::Move(movement::Order::Wander { around: place(0)? }),
            number::FACE_PLACE => Task::Move(movement::Order::FacePlace(place(0)?)),
            number::FOLLOW_LEADER => Task::Move(movement::Order::FollowLeader),
            number::FOLLOW_OWNER => Task::Move(movement::Order::FollowOwner { range: float(0)? }),
            number::CHECK_RETURN => Task::Move(movement::Order::BeThere { place: place(0)?, range: float(6)? }),
            number::PICK_UP => Task::Item(Order::PickUp { item: object(0)?, has_stooped: false }),
            number::PUT_ON => Task::Item(Order::PutOn { item: object(0)?, slot: Slot::from_mask(int(1)? as u32)? }),
            number::PUT_DOWN => Task::Item(Order::PutDown { item: object(0)?, place: place(1)?, has_stooped: false }),
            number::TAKE_OFF => Task::Item(Order::TakeOff { item: object(0)? }),
            number::GIVE => {
                let count = int(3).filter(|count| *count > 0);
                Task::Item(Order::Give { item: object(0)?, to: object(1)?, count })
            }
            number::TAKE => Task::Item(Order::Take { item: object(0)?, from: object(1)? }),
            number::LAY_MINE => Task::Item(Order::Lay(Laying::new(object(0)?, object(1)?, place(2)?))),
            number::USE_ITEM => {
                Task::Item(Order::Use(Usage::new(object(0)?, u32::try_from(int(1)?).ok()?, object(3)?, place(4)?)))
            }
            number::SPEAK => {
                let volume = VOLUMES.iter().find(|(number, _)| Some(*number) == int(1))?.1;
                Task::Dialogue(dialogue::Order::Say(ke_script::Text::new(text(0)?), volume))
            }
            number::BARK => Task::Dialogue(dialogue::Order::Bark(int(0)?)),
            number::TALK => Task::Dialogue(dialogue::Order::Start(Start {
                target: object(0)?,
                file: ke_script::Text::new(text(1)?),
                private: int(2)? != 0,
                has_walked: int(3)? == 0,
                from_afar: int(4)? != 0,
                stand_in: object(5)?,
            })),
            number::RESUME_TALK => Task::Dialogue(dialogue::Order::Resume),
            number::SWITCH_WEAPONS => Task::Item(Order::SwitchWeapons),
            number::OPEN => handle(Deed::Open)?,
            number::CLOSE => handle(Deed::Close)?,
            number::LOCK => handle(Deed::Lock)?,
            number::UNLOCK => {
                let tool = object(1).filter(|tool| tool.is_valid());
                handle(Deed::Unlock { tool: tool.zip(int(2).map(|property| property as u32)) })?
            }
            number::USE => handle(Deed::Use)?,
            number::CUT_OPEN => handle(Deed::CutOpen)?,
            number::DISABLE_MINE | number::RECOVER_MINE | number::FLAG_MINE => {
                let (_, work) = MINES.into_iter().find(|(number, _)| *number == self.id)?;
                Task::Mine(trap::Order::new(work, object(0)?))
            }
            number::CAST => {
                // What a placeable casts has another form.
                let is_by_thing = self.parameters.len() < 12;
                let (target, at, flags) = if is_by_thing { (2, 3, 6) } else { (5, 6, 9) };
                let (class, flags) = (if is_by_thing { 255 } else { int(1)? }, int(flags)?);
                let means = MEANS.iter().find(|(number, _)| *number == class).map(|(_, means)| *means);
                let what = Cast {
                    power: PowerId(u16::try_from(int(0)?).ok()?),
                    target: object(target)?,
                    place: place(at)?,
                    item: ObjectId::INVALID,
                };
                let casting = Casting {
                    what,
                    means: means.unwrap_or(Means::Force(class as u8)),
                    path: PATHS.iter().find(|(number, _)| *number == flags & 0xFF).map(|(_, path)| *path),
                    is_fake: flags & IS_FAKE != 0,
                };
                Task::Power(power::Order::Cast(casting, Stage::default()))
            }
            _ => return None,
        })
    }

    fn read(from: &Struct, content: &Content, numbers: &Numbers) -> Option<Self> {
        let object = |id| numbers.find(id);
        let parameter = |from: &Struct| {
            Some(match from.u32("Type")? {
                1 => Parameter::Int(from.i32("Value")?),
                2 => Parameter::Float(from.f32("Value")?),
                // Scripts leave a 0 where nobody is needed. It is the number of the module.
                3 => match from.u32("Value")? {
                    0 => Parameter::Object(ObjectId::INVALID),
                    number => Parameter::Object(object(ObjectId::new(number))),
                },
                4 => Parameter::Text(from.string("Value")?.to_vec()),
                5 => {
                    let find = |name| content.script(name).cloned();
                    Parameter::Script(change_script(Continuation::from_save(from.structure("Value")?, find)?, &object))
                }
                _ => return None,
            })
        };
        // Both games misspell the label.
        let parameters = from.list("Paramaters").iter().map(parameter).collect::<Option<_>>()?;
        Some(Self { id: from.u32("ActionId")?, parameters })
    }

    fn write(self, group: u16, numbers: &Numbers) -> Struct {
        let object = |id| numbers.in_file(id);
        let mut entry = Struct::new(0);
        entry.set("ActionId", Value::U32(self.id));
        entry.set("GroupActionId", Value::U16(group));
        entry.set("NumParams", Value::U16(self.parameters.len() as u16));
        let parameter = |parameter: Parameter| {
            let (kind, value) = match parameter {
                Parameter::Int(value) => (1, Value::I32(value)),
                Parameter::Float(value) => (2, Value::F32(value)),
                Parameter::Object(id) => (3, Value::U32(object(id).raw())),
                Parameter::Text(text) => (4, Value::String(text)),
                Parameter::Script(piece) => {
                    let piece = change_script(piece, &object).to_save();
                    (5, Value::Struct(Struct { id: 2, ..piece }))
                }
            };
            let mut structure = Struct::new(1);
            structure.set("Type", Value::U32(kind));
            structure.set("Value", value);
            structure
        };
        if !self.parameters.is_empty() {
            entry.set("Paramaters", Value::List(self.parameters.into_iter().map(parameter).collect()));
        }
        entry
    }
}

/// Reads the tasks of an object. What this engine can't do yet is left out. How long it has been at the first one isn't
/// saved.
pub(super) fn read(from: &Struct, content: &Content, numbers: &Numbers) -> Tasks {
    let (mut tasks, mut last) = (Tasks::default(), None);
    for from in from.list("ActionList") {
        let Some(entry) = Entry::read(from, content, numbers) else { continue };
        let Some(task) = entry.task() else {
            ke_log::debug!("the action {} is left out", entry.id);
            continue;
        };
        let group = from.u16("GroupActionId");
        if group.is_some() && std::mem::replace(&mut last, group) == group {
            tasks.push_along(task);
        } else {
            tasks.push(task);
        }
    }
    tasks
}

/// The tasks of an object with their groups.
pub(super) fn write(tasks: &Tasks, numbers: &Numbers, area: ObjectId) -> Vec<Struct> {
    let entries = tasks.with_groups().filter_map(|(task, group)| Some((Entry::new(task, area)?, group)));
    entries.map(|(entry, group)| entry.write(group as u16, numbers)).collect()
}

#[cfg(test)]
mod tests {
    use ke_formats::Game;
    use ke_script::Text;

    use super::*;

    #[test]
    fn tasks_survive_in_a_save() {
        let content = Content::new(Game::K1);
        let numbers = Numbers::new(ObjectId::new(1000), 50, None);
        let [thing, somebody] = [1007, 1008].map(ObjectId::new);
        let place = Vec3::new(1.0, 2.5, -3.0);
        let handle = |deed| Task::Handle(handling::Task::new(deed, thing));
        let say = |volume| Task::Dialogue(dialogue::Order::Say(Text::new(b"words"), volume));
        let flee = |from| Task::Move(movement::Order::Flee { from, gait: Gait::Run, range: 30.0, tries: 10 });
        let talk = Start { private: true, has_walked: true, ..Start::new(somebody, Text::new(b"a_talk")) };
        let cast = |means, path, is_fake| {
            let what = Cast { power: PowerId(7), target: somebody, place, item: ObjectId::INVALID };
            Task::Power(power::Order::Cast(Casting { what, means, path, is_fake }, Stage::default()))
        };
        let list = [
            Task::Wait(1500),
            Task::Sound(ResRef::new("a_sound").expect("a name")),
            Task::Animate(animation::Task { animation: Animation(10_010), speed: 0.5, seconds: 2.0, is_heard: false }),
            Task::FaceObject(somebody),
            Task::Walk(Walk::to(place).at(Gait::Run).within(1.5).for_at_most(20_000)),
            Task::Walk(Walk::to(place).toward(somebody)),
            Task::Move(movement::Order::Approach { object: thing, gait: Gait::Run, range: 2.5 }),
            Task::Move(movement::Order::Jump { to: Target::Object(thing), line: Line::Free }),
            Task::Move(movement::Order::Jump { to: Target::Place(place, Vec3::Y), line: Line::Any }),
            flee(Target::Object(somebody)),
            flee(Target::Place(place, Vec3::ZERO)),
            Task::Move(movement::Order::Wander { around: place }),
            Task::Move(movement::Order::FacePlace(place)),
            Task::Move(movement::Order::FollowLeader),
            Task::Move(movement::Order::FollowOwner { range: 2.5 }),
            Task::Move(movement::Order::BeThere { place, range: 0.5 }),
            Task::Item(Order::PickUp { item: thing, has_stooped: false }),
            Task::Item(Order::PutOn { item: thing, slot: Slot::Head }),
            Task::Item(Order::TakeOff { item: thing }),
            Task::Item(Order::PutDown { item: thing, place, has_stooped: false }),
            Task::Item(Order::Give { item: thing, to: somebody, count: Some(3) }),
            Task::Item(Order::Take { item: thing, from: somebody }),
            Task::Item(Order::SwitchWeapons),
            Task::Item(Order::Use(Usage::new(thing, 1, somebody, place))),
            Task::Item(Order::Lay(Laying::new(thing, somebody, place))),
            Task::Dialogue(dialogue::Order::Start(talk)),
            Task::Dialogue(dialogue::Order::Resume),
            Task::Dialogue(dialogue::Order::Bark(1234)),
            say(Volume::Talk),
            say(Volume::Whisper),
            say(Volume::SilentShout),
            handle(Deed::Open),
            handle(Deed::Close),
            handle(Deed::Lock),
            handle(Deed::Unlock { tool: None }),
            handle(Deed::Unlock { tool: Some((somebody, 2)) }),
            handle(Deed::Use),
            cast(Means::Force(1), None, false),
            cast(Means::Ability, Some(FlightPath::Accelerating), false),
            cast(Means::Free, Some(FlightPath::Homing), true),
        ];
        let mut tasks = Tasks::default();
        list.iter().for_each(|task| tasks.push(task.clone()));
        let mut file = Struct::new(0);
        file.set("ActionList", Value::List(write(&tasks, &numbers, ObjectId::new(1001))));
        let again = read(&file, &content, &numbers);
        assert_eq!(again.waiting().cloned().collect::<Vec<_>>(), list);
    }

    #[test]
    fn a_damaged_action_is_left_out() {
        let numbers = Numbers::new(ObjectId::new(1000), 50, None);
        let mut tasks = Tasks::default();
        tasks.push(Task::Wait(1500));
        tasks.push(Task::Wait(2500));
        let mut actions = write(&tasks, &numbers, ObjectId::new(1001));
        // A number where the seconds belong.
        if let Some(Value::List(parameters)) = actions[0].get_mut("Paramaters") {
            parameters[0].set("Type", Value::U32(1));
        }
        let mut file = Struct::new(0);
        file.set("ActionList", Value::List(actions));
        let again = read(&file, &Content::new(Game::K1), &numbers);
        assert_eq!(again.waiting().collect::<Vec<_>>(), [&Task::Wait(2500)]);
    }
}
