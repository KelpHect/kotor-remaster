use ke_frame::{Command, ObjectId, PartyCommand, PlayerAction, StepInput};
use ke_rules::{FeatId, PowerId};
use ke_script::Machine;

use crate::animation;
use crate::area::Destination;
use crate::campaign;
use crate::clock;
use crate::combat;
use crate::content::Content;
use crate::creation;
use crate::door;
use crate::effect;
use crate::globals::Global;
use crate::item;
use crate::map;
use crate::minigame::pazaak;
use crate::module;
use crate::movement;
use crate::output::Output;
use crate::party;
use crate::power;
use crate::script::Ctx;
use crate::target;
use crate::trap;
use crate::turn;
use crate::world::World;

/// Brings the world forward by one sixtieth of a second.
///
/// Within a step the original's order holds (K1 0x004babb0): what the player asked for, then the turns of all objects
/// with the events between them, then the module and the area, and at last what their bodies show of it. The result depends on nothing but the arguments.
///
/// When [`World::destination`] is set afterwards, the party leaves: load the content of that module and give it to
/// [`module::open`](crate::module::open) before the next step.
pub fn step(world: &mut World, content: &Content, input: &StepInput, output: &mut Output) {
    output.clear();
    if crate::cinema::show_movies(world, &input.commands, output) {
        return;
    }
    world.clock.advance();
    world.campaign.count_step();
    effect::fade(world);
    let mut machine = Machine::new(content.game());
    let mut ctx = Ctx::new(world, content, output, &mut machine);
    for command in &input.commands {
        obey(&mut ctx, command);
    }
    crate::flight::settle(&mut ctx);
    movement::before_turns(&mut ctx, input);
    crate::dialogue::update(&mut ctx);
    crate::minigame::step(&mut ctx, input);
    combat::recover(&mut ctx);
    map::explore(ctx.world, content);
    turn::run(&mut ctx);
    turn::run_module(&mut ctx);
    crate::cinema::advance(&mut ctx);
    door::settle(&mut ctx);
    let now = ctx.world.clock.now();
    ctx.world.ghosts.settle(now);
    ctx.world.messages.settle(now);
    module::finish_opening(ctx.world, content, ctx.output);
    target::choose(&mut ctx);
    animation::advance(&mut ctx);
    effect::sound(&mut ctx);
    party::summary::tell(ctx.world);
    party::summary::follow(&mut ctx);
    module::leave(&mut ctx);
    crate::cinema::hand_over(ctx.world);
}

fn obey(ctx: &mut Ctx<'_>, command: &Command) {
    match command {
        Command::SetGlobalNumber { name, value } => {
            // Like a script, it keeps only the lowest byte.
            ctx.world.globals.set(name, Global::Number(*value as i8));
        }
        Command::SetGlobalBoolean { name, value } => ctx.world.globals.set(name, Global::Boolean(*value)),
        Command::GoToModule { module, waypoint } => {
            let waypoint = waypoint.as_str().into();
            ctx.world.destination = Some(Destination { waypoint, ..Destination::entry(*module) });
        }
        Command::Lead { member } => party::lead(ctx, *member),
        Command::NextLeader => party::lead_next_living(ctx),
        Command::SetSolo { solo } => party::order_solo(ctx, *solo),
        Command::EndLesson(lesson) => {
            if !ctx.world.party.lessons.contains(lesson) {
                ctx.world.party.lessons.push(*lesson);
            }
        }
        Command::ChooseReply { index } => crate::dialogue::answer(ctx.world, *index),
        Command::SkipLine => crate::dialogue::skip(ctx.world),
        Command::SkipMovie => crate::cinema::skip(ctx),
        Command::RunScript { script, object } => {
            ctx.run(*script, *object);
        }
        Command::Minigame(button) => crate::minigame::ride::press(ctx, *button),
        Command::Pazaak(play) => pazaak::obey(ctx, *play),
        Command::SetPaused(paused) => clock::pause(ctx.world, *paused),
        Command::SetDifficulty(difficulty) => ctx.world.combat.difficulty = *difficulty,
        Command::SetWalkingInFights(walks) => ctx.world.combat.is_leader_bound = !walks,
        Command::Party(command) => party::obey(ctx, command),
        Command::Planet(command) => party::galaxy::obey(ctx, command),
        Command::Item(command) => item::obey(ctx, command),
        Command::Act { action, target } => act(ctx, *action, *target),
        Command::SetTarget(object) => ctx.world.target.set(*object),
        Command::NextTarget { backwards } => target::go_on(ctx.world, ctx.content, *backwards),
        Command::TakeBackAction => combat::take_back(ctx.world),
        Command::Disengage => combat::disengage(ctx),
        Command::SetHiding(hides) => party::stealth::order(ctx, *hides),
        Command::Flourish => animation::flourish(ctx, ctx.world.party.leader()),
        Command::NewCharacter => creation::begin(ctx),
        Command::LevelUp(creature) => creation::begin_level(ctx, *creature),
        Command::Creation(command) => creation::obey(ctx, command),
        Command::SetFreeLook(looks) => movement::look_around(ctx.world, *looks),
        Command::ShowPage(page) => {
            movement::look_around(ctx.world, false);
            campaign::show_page(ctx, *page);
        }
    }
}

/// The leader does what the player wants.
fn act(ctx: &mut Ctx<'_>, action: PlayerAction, target: ObjectId) {
    match action {
        PlayerAction::Talk => crate::dialogue::click(ctx.world, target),
        PlayerAction::Attack | PlayerAction::Bash => combat::command_attack(ctx, target, None),
        PlayerAction::Feat(feat) => combat::command_attack(ctx, target, Some(FeatId(feat))),
        PlayerAction::Open | PlayerAction::Use | PlayerAction::Unlock => target::act(ctx, action, target),
        PlayerAction::Item(item) => item::command_use(ctx, item, target),
        PlayerAction::DisableMine | PlayerAction::RecoverMine => trap::command(ctx, action, target),
        PlayerAction::CutOpen => target::act(ctx, action, target),
        PlayerAction::Power(id) => power::command(ctx, PowerId(id), target),
        PlayerAction::Implant(number) => power::switch_implant(ctx, number),
        PlayerAction::SwitchWeapons => item::switch_weapons(ctx),
        PlayerAction::Style(style) => {
            party::obey(ctx, &PartyCommand::SetStyle { creature: ctx.world.party.leader(), style });
        }
    }
}
