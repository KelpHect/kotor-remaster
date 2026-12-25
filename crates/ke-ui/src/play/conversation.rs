use ke_frame::{Command, ConversationView};
use ke_math::Vec3;

use super::{actions, veil};
use crate::{Adjust, Color, Cursor, Extent, Look, Row, RowLook, Screen, Spot, Ui, color};

/// A conversation: two black bands leave a picture as wide as in a cinema, and the texts stand on them (K1 0x006a8b40).
///
/// While somebody speaks, the words are in the lower band. When the player has to answer, they go to the upper one, and the
/// replies take their place.
#[derive(Debug, Default)]
pub(super) struct Conversation {
    /// How far the bands have come in, from 0 to 1.
    inside: f32,
    /// How tall the upper band was for the last words that stood there.
    upper: Option<i32>,
}

const WORDS: &str = "LBL_MESSAGE";
const REPLIES: &str = "LB_REPLIES";

/// The side of the picture between the bands, as a part of its width, and how long the bands take to come in (K1 0x006a74b0,
/// 0x006a7680).
const PICTURE: f32 = 3.0 / 7.0;
const SLIDE: f32 = 0.5;
/// How far the texts stay from the edges of the display (K1 0x00409ee0), and from the picture (0x006a7ae0).
const SIDE: i32 = 48;
const TOP: i32 = 36;
const GAP: i32 = 5;

/// Goes on when the player doesn't want to hear all of a line. Nothing else ends a line before its time.
pub(super) fn skip(ui: &mut Ui, talk: &ConversationView, words: &str) {
    let is_clicked = ui.clicked_beside() || ui.pressed(words);
    if talk.can_skip && (is_clicked || ui.accepts()) {
        ui.command(Command::SkipLine);
    }
}

/// Shows the replies in a list and hears which one the player chooses, with the pointer, the arrows or the number keys (K1
/// 0x006a86a0, 0x006a7230).
pub(super) fn ask(ui: &mut Ui, talk: &ConversationView, list: &str, plain: Color) {
    let row = |(number, reply): (usize, &ke_frame::ReplyView)| {
        let number = if number < 9 { format!("{}. ", number + 1) } else { "-. ".into() };
        let color = Some(if reply.is_open { plain } else { color::DISABLED });
        Row { color, ..Row::fitting(number + &reply.text).looking(RowLook::Reply) }
    };
    let rows: Vec<Row> = talk.replies.iter().enumerate().map(row).collect();
    let by_key = (0..9).find(|number| ui.action(actions::REPLY + number));
    let chosen = ui.list(list, &rows).or(by_key);
    if let Some(chosen) = chosen
        && talk.replies.get(chosen).is_some_and(|reply| reply.is_open)
    {
        ui.command(Command::ChooseReply { index: chosen as u8 });
    }
}

impl Screen for Conversation {
    fn look(&self) -> Look {
        Look { layout: "dialog", first: REPLIES, ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.uneven(REPLIES);
        layout.hide_idle_bar(REPLIES);
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(talk) = ui.game.conversation.as_ref().filter(|talk| talk.computer.is_none()) else {
            return ui.close();
        };
        let [width, height] = ui.display;
        ui.put([0, 0]);
        ui.resize([width, height]);
        let words = ui.home(WORDS);
        // On a display that is as wide as the picture itself, the texts still need their room.
        let band = ((height - (width as f32 * PICTURE) as i32) / 2).max(words.height);
        self.inside = (self.inside + ui.seconds.min(SLIDE) / SLIDE).min(1.0);
        let is_asked = !talk.is_spoken && !talk.replies.is_empty();
        let mut lower = band;
        let mut place = Extent { left: SIDE, width: width - 2 * SIDE, ..words };
        ui.place(WORDS, place);
        ui.text(WORDS, &*talk.line);
        ui.color(WORDS, color::PLAIN);
        let needed = ui.text_height(WORDS, &talk.line);
        if is_asked {
            // K1 0x006a7ae0.
            let room = (band - TOP - GAP).max(needed);
            self.upper = Some(room + TOP);
            place = Extent { top: TOP + room - needed, height: needed, ..place };
        } else {
            // Words that need more room make the band taller (K1 0x006a7d30).
            place.height = place.height.max(needed);
            lower += place.height - words.height;
            place.top = height - lower;
        }
        ui.place(WORDS, place);

        let is_in = self.inside >= 1.0;
        let may_hide = talk.is_voiced && !ui.program.settings.feedback.subtitles;
        if !is_in || (may_hide && !is_asked) {
            ui.hide(WORDS);
        }
        if is_in && is_asked {
            // Only whole lines of the replies are shown (K1 0x006a8de0).
            let list = ui.home(REPLIES);
            let line = ui.row_line_height(REPLIES).max(1);
            let list = Extent { height: list.height - list.height % line, top: height - band, ..place };
            ui.place(REPLIES, list);
            ask(ui, talk, REPLIES, color::PLAIN);
        } else {
            ui.hide(REPLIES);
            ui.cursor(Cursor::Hidden);
            skip(ui, talk, WORDS);
        }

        let upper = self.upper.unwrap_or(band);
        let [upper, lower] = [upper, lower].map(|band| (self.inside * band as f32) as i32);
        for band in [Extent::new(0, 0, width, upper), Extent::new(0, height - lower, width, lower)] {
            ui.fill(Spot { color: Vec3::ZERO.into(), level: super::BELOW, ..band.into() });
        }
        if let Some(fade) = &talk.fade {
            veil(ui, fade.color, fade.opacity, super::BELOW - 1);
        }
        if let Some(fade) = &ui.game.fade {
            veil(ui, fade.color, fade.opacity, super::OVER_ALL);
        }
    }
}
