use ke_formats::Game;
use ke_frame::ObjectId;
use ke_script::{Action, Event, Text};

use super::{Order, Start, Volume, call, camera, speech, talk, words};
use crate::animation;
use crate::combat;
use crate::object::Object;
use crate::script::{Ctx, Table};
use crate::task::{self, Task};
use crate::turn::Level;
use crate::world::World;

pub(crate) fn register(table: &mut Table) {
    table.add(Action::ActionStartConversation, action_start_conversation);
    table.add(Action::BeginConversation, |ctx: &mut Ctx<'_>, file: Text, other: ObjectId| {
        call::answer(ctx, file, other)
    });
    table.add(Action::ActionPauseConversation, |ctx: &mut Ctx<'_>| talk::pause(ctx));
    table.add(Action::ActionResumeConversation, |ctx: &mut Ctx<'_>| order(ctx, Order::Resume));
    table.add(Action::EventConversation, |_: &mut Ctx<'_>| Event { kind: CONVERSATION, ..Event::default() });
    table.add(Action::ResetDialogState, |ctx: &mut Ctx<'_>| super::set_idle(ctx.world));
    table.add(Action::CancelPostDialogCharacterSwitch, |ctx: &mut Ctx<'_>| ctx.world.dialogue.stand_in = None);
    table.k2(Action::SetKeepStealthInDialog, |ctx: &mut Ctx<'_>, keeps: bool| ctx.world.dialogue.keeps_hiding = keeps);
    table.k2(Action::SetOrientOnClick, |ctx: &mut Ctx<'_>, creature: ObjectId, turns: bool| {
        if let Some(creature) = ctx.world.objects.get_mut(creature) {
            creature.talker.stays_turned = !turns;
        }
    });
    table.add(Action::GetIsConversationActive, |ctx: &mut Ctx<'_>| ctx.world.dialogue.active);
    table.add(Action::GetIsInConversation, |ctx: &mut Ctx<'_>, object: ObjectId| ctx.world.dialogue.has_part(object));
    table.add(Action::GetLastConversation, |ctx: &mut Ctx<'_>| ctx.world.dialogue.last.clone());
    table.add(Action::GetLastSpeaker, |ctx: &mut Ctx<'_>| {
        let creature = ctx.world.objects.get(ctx.caller()).filter(|object| object.creature().is_some());
        creature.map(|creature| creature.talker.heard.speaker)
    });
    table.add(Action::GetListenPatternNumber, |ctx: &mut Ctx<'_>| {
        ctx.world.objects.get(ctx.caller()).map(|object| object.talker.heard.pattern)
    });
    // K1 gives the creature that the player made, K2 the one that the player controls (K1 0x0053c9c0, K2 0x0069b7c0).
    table.k1(Action::GetPCSpeaker, |ctx: &mut Ctx<'_>| ctx.world.party.player);
    table.k2(Action::GetPCSpeaker, |ctx: &mut Ctx<'_>| ctx.world.party.leader());
    table.add(Action::SetDialogPlaceableCamera, |ctx: &mut Ctx<'_>, number: i32| {
        camera::switch(ctx.world, ctx.content, number);
    });
    table.add(Action::SetLockOrientationInDialog, |ctx: &mut Ctx<'_>, object: ObjectId, locks: bool| {
        set_member(&mut ctx.world.dialogue.still, object, locks);
    });
    table.add(Action::SetLockHeadFollowInDialog, |ctx: &mut Ctx<'_>, object: ObjectId, locks: bool| {
        set_member(&mut ctx.world.dialogue.stiff, object, locks);
        if locks {
            animation::look_at(ctx.world, object, None, 0.0);
        }
    });
    table.add(Action::SetCustomToken, set_custom_token);
    table.add(Action::NoClicksFor, |ctx: &mut Ctx<'_>, seconds: f32| {
        if seconds > 0.0 {
            ctx.world.dialogue.clicks_from = ctx.world.clock.now() + (f64::from(seconds) * 1000.0) as u64;
        }
    });
    table.add(Action::SpeakString, |ctx: &mut Ctx<'_>, words: Text, volume: i32| {
        speech::say(ctx, ctx.caller(), &words, Volume::from_number(volume));
    });
    table.add(Action::ActionSpeakString, |ctx: &mut Ctx<'_>, words: Text, volume: i32| {
        order(ctx, Order::Say(words, Volume::from_number(volume)));
    });
    table.add(Action::ActionSpeakStringByStrRef, |ctx: &mut Ctx<'_>, number: i32, volume: i32| {
        let words = ctx.content.text(number as u32, words::gender(ctx.world));
        order(ctx, Order::Say(words, Volume::from_number(volume)));
    });
    table.add(Action::TestStringAgainstPattern, |_: &mut Ctx<'_>, pattern: Text, words: Text| {
        speech::parts(&words, &pattern).is_some()
    });
    table.add(Action::BarkString, bark_string);
    table.add(Action::ActionBarkString, action_bark_string);
    // Only the developers' version showed something.
    table.add(Action::AurPostString, |_: &mut Ctx<'_>, _: Text, _: i32, _: i32, _: f32| {});
}

/// The number of a call among the kinds of events (K1 0x005358c0).
const CONVERSATION: u16 = 7;

/// Puts an object into a list or takes it out.
fn set_member(list: &mut Vec<ObjectId>, object: ObjectId, is_member: bool) {
    list.retain(|other| *other != object);
    if is_member && object.is_valid() {
        list.push(object);
    }
}

/// Gives an order to the object that runs the script, when it takes tasks.
fn order(ctx: &mut Ctx<'_>, order: Order) {
    let caller = ctx.caller();
    if let Some(object) = ctx.world.objects.get_mut(caller).filter(|object| object.commandable) {
        object.tasks.push(Task::Dialogue(order));
    }
}

/// K1 0x0052d5b0, K2 0x0066ad10. In both games the caller never walks to the other one first, whatever the argument for that
/// says. The first member of the party stops in any case, also when nothing begins.
#[expect(clippy::too_many_arguments, reason = "the script action has them")]
fn action_start_conversation(
    ctx: &mut Ctx<'_>,
    target: ObjectId,
    file: Text,
    private: bool,
    _kind: i32,
    _ignores_range: bool,
    first: Text,
    second: Text,
    third: Text,
    fourth: Text,
    fifth: Text,
    sixth: Text,
    leader_speaks: bool,
    x: Option<i32>,
    y: Option<i32>,
    keeps_tasks: Option<bool>,
) {
    let (caller, is_k2) = (ctx.caller(), ctx.content.game() == Game::K2);
    let dialogue = &mut ctx.world.dialogue;
    for tag in [first, second, third, fourth, fifth, sixth] {
        if !tag.is_empty() && !dialogue.dispensable.contains(&tag) {
            dialogue.dispensable.push(tag);
        }
    }
    dialogue.leader_speaks = leader_speaks;
    dialogue.bubble = place(x, y);
    let leader = ctx.world.party.leader();
    task::clear(ctx.world, leader);

    let is_out = |world: &World, member: &ObjectId| combat::is_out(world, *member);
    let members = ctx.world.party.members().to_vec();
    let is_lost = is_k2 && !members.is_empty() && members.iter().all(|member| is_out(ctx.world, member));
    let takes_tasks = ctx.world.objects.get(caller).is_some_and(|object| object.commandable);
    if ctx.world.dialogue.active || is_lost || !takes_tasks {
        return;
    }
    if is_k2 {
        // Whoever lies on the ground gets up for it.
        for member in members {
            if is_out(ctx.world, &member) {
                combat::resurrect(ctx.world, member, 2);
            }
        }
    }
    let least = if is_k2 { Level::Party } else { Level::Awake };
    if ctx.world.turns.level(caller) < Some(least) {
        ctx.world.turns.set(caller, least);
    }
    ctx.world.dialogue.active = true;
    if is_k2 && keeps_tasks != Some(true) {
        task::clear(ctx.world, caller);
    }
    order(ctx, Order::Start(Start { private, from_afar: true, ..Start::new(target, file) }));
}

/// Where a script of K2 wants the bubble. Without it the numbers are -1.
fn place(x: Option<i32>, y: Option<i32>) -> Option<[i32; 2]> {
    Some([x?, y?]).filter(|place| *place != [-1, -1])
}

/// The words for tokens such as `<CUSTOM10>`. The first ten numbers belong to the game itself (K1 0x0054b090).
fn set_custom_token(ctx: &mut Ctx<'_>, number: i32, words: Text) {
    if number > 9 {
        ctx.world.dialogue.tokens.insert(number, words);
    }
}

/// K1 0x00548900, K2 0x0066dd30. Nobody barks during a conversation.
fn bark_string(ctx: &mut Ctx<'_>, speaker: ObjectId, number: i32, x: Option<i32>, y: Option<i32>) {
    ctx.world.dialogue.bubble = place(x, y);
    if !ctx.world.dialogue.active {
        speech::bark_text(ctx, speaker, number);
    }
}

/// K1 0x0052c6a0. Only creatures do it.
fn action_bark_string(ctx: &mut Ctx<'_>, number: i32) {
    let is_creature = ctx.world.objects.get(ctx.caller()).and_then(Object::creature).is_some();
    if is_creature && !ctx.world.dialogue.active {
        order(ctx, Order::Bark(number));
    }
}
