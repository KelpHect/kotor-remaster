use ke_formats::gff::Gender;
use ke_frame::{
    CreationCommand, FigureView, RaiseAxis, Stage, StageCamera, StageClip, StageModel, StageRaise, StepView,
};

use super::idle::{Idle, POSING};
use crate::hints;
use crate::{Look, PadButton, Screen, Sound, Ui, figure, keys};

/// The page on which the player chooses a face (K1 0x006f9430).
#[derive(Debug, Default)]
pub(super) struct Portrait {
    /// The position of the face that is shown.
    face: Option<usize>,
    idle: Option<Idle>,
    /// For how long the page has been open.
    seconds: f32,
}

impl Portrait {
    /// The figure, seen from the camera for men or women, which is as high as its face.
    fn stage(&mut self, figure: &FigureView, gender: Gender, seconds: f32) -> Stage {
        self.seconds += seconds;
        let idle = self.idle.get_or_insert_with(|| Idle::new(&POSING, figure));
        idle.advance(seconds);
        let light = StageClip { name: "default".into(), seconds: self.seconds, looping: true, ..StageClip::default() };
        let room = StageModel { model: "cghead_light".into(), clips: vec![light], ..StageModel::default() };
        let node = if gender == Gender::Female { "camerahookf" } else { "camerahookm" };
        let raise = Some(StageRaise { by: 1, along: RaiseAxis::Picture });
        let camera = StageCamera { model: 0, node: node.into(), field_of_view: figure::FIELD_OF_VIEW, raise };
        Stage { models: vec![room, figure::body(figure, idle.clips(), 0.0)], camera }
    }
}

impl Screen for Portrait {
    fn look(&self) -> Look {
        Look {
            layout: "portcust",
            fleeting: &["BTN_ARRL", "BTN_ARRR", "BTN_ACCEPT", "BTN_BACK"],
            backdrop: Some("back"),
            // Nothing on the page is chosen with the keys but the face.
            takes_keys: true,
            ..Look::default()
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let (Some(StepView::Portrait(faces, now)), Some(draft)) = (ui.step_choice(), ui.draft()) else {
            return ui.close();
        };
        let mut number = self.face.unwrap_or(*now);
        for (button, text) in [(PadButton::A, hints::SELECT), (PadButton::B, hints::BACK)] {
            let text = ui.string(text);
            ui.hint(button, text);
        }
        let key = ui.key();
        let is_wanted = |ui: &mut Ui, tag: &str, keys: &[u8], button| {
            ui.pressed(tag) || key.is_some_and(|key| keys.contains(&key)) || ui.pad_pressed(button)
        };
        let goes_left = is_wanted(ui, "BTN_ARRL", &[keys::LEFT], PadButton::Left);
        let goes_right = is_wanted(ui, "BTN_ARRR", &[keys::RIGHT], PadButton::Right);
        let accepts = is_wanted(ui, "BTN_ACCEPT", &[keys::ENTER, keys::PAD_ENTER], PadButton::A);
        if goes_left || goes_right {
            // After the last face comes the first one again.
            let step = if goes_right { 1 } else { faces.len().saturating_sub(1) };
            number = (number + step) % faces.len().max(1);
            ui.play(Sound::ENTER);
            self.idle.iter_mut().for_each(Idle::rest);
        }
        self.face = Some(number);
        let Some(face) = faces.get(number) else { return ui.close() };
        ui.picture("LBL_PORTRAIT", face.picture.as_str());
        ui.stage("LBL_HEAD", self.stage(&face.figure, draft.gender, ui.seconds));
        if accepts {
            ui.create(CreationCommand::TakePortrait(face.portrait));
            ui.close();
        }
        if ui.cancels("BTN_BACK") || ui.pad_pressed(PadButton::B) {
            ui.close();
        }
    }
}
