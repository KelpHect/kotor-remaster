use ke_frame::{ProgramCommand, Stage, StageCamera, StageClip, StageModel};

use crate::{Look, Screen, Ui};

/// The first screen of the game (K1 0x0067c4c0).
#[derive(Debug, Default)]
pub struct MainMenu;

impl Screen for MainMenu {
    fn look(&self) -> Look {
        Look {
            layout: "mainmenu",
            first: "BTN_NEWGAME",
            // The list and the button to go to any module are for the makers, the label for content that never came.
            unused: &["LB_MODULES", "BTN_WARP", "LBL_NEWCONTENT", "LBL_BW", "LBL_LUCAS"],
            covers: true,
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        ui.stage("LBL_3DVIEW", stage());
        if ui.pressed("BTN_NEWGAME") {
            ui.send(ProgramCommand::NewGame);
        }
        if ui.pressed("BTN_EXIT") {
            ui.send(ProgramCommand::Quit);
        }
    }
}

/// The model behind the menu, seen from the camera that hangs on it.
fn stage() -> Stage {
    let clip = StageClip { name: "default".into(), seconds: 0.0, looping: true };
    Stage {
        models: vec![StageModel { model: "mainmenu".into(), clips: vec![clip] }],
        camera: StageCamera { model: 0, node: "camerahook".into(), field_of_view: f32::from_bits(0x41b5_ced9) },
    }
}
