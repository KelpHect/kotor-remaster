use ke_frame::{ProgramCommand, Stage, StageCamera, StageClip, StageModel};

use crate::front::{Movies, Options, Saves};
use crate::{Look, Screen, Ui};

/// The first screen of the game (K1 0x0067c4c0).
#[derive(Debug, Default)]
pub struct MainMenu {
    /// For how long the model behind the menu has been moving.
    seconds: f32,
}

impl Screen for MainMenu {
    fn look(&self) -> Look {
        Look {
            layout: "mainmenu",
            first: "BTN_NEWGAME",
            // The list and the button to go to any module are for the makers, the label for content that never came.
            unused: &["LB_MODULES", "BTN_WARP", "LBL_NEWCONTENT", "LBL_BW", "LBL_LUCAS"],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        self.seconds += ui.seconds;
        ui.stage("LBL_3DVIEW", stage(self.seconds));
        if ui.pressed("BTN_NEWGAME") {
            ui.send(ProgramCommand::NewGame);
        }
        if ui.pressed("BTN_LOADGAME") {
            ui.open(Saves::to_load());
        }
        if ui.pressed("BTN_MOVIES") {
            ui.open(Movies);
        }
        if ui.pressed("BTN_OPTIONS") {
            ui.open(Options::main());
        }
        if ui.pressed("BTN_EXIT") {
            ui.send(ProgramCommand::Quit);
        }
    }
}

/// The model behind the menu, seen from the camera that hangs on it.
fn stage(seconds: f32) -> Stage {
    let clip = StageClip { name: "default".into(), seconds, looping: true, ..StageClip::default() };
    Stage {
        models: vec![StageModel { model: "mainmenu".into(), clips: vec![clip], ..StageModel::default() }],
        camera: StageCamera {
            node: "camerahook".into(),
            field_of_view: f32::from_bits(0x41b5_ced9),
            ..StageCamera::default()
        },
    }
}
