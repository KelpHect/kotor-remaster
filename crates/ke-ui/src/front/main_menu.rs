use ke_frame::{FigureView, ProgramCommand, Stage, StageCamera, StageClip, StageModel, TitleView};

use crate::front::{Movies, Music, Options, Saves};
use crate::{Both, Look, Screen, Ui};

/// The first screen of the game (K1 0x0067c4c0, K2 0x00880740).
#[derive(Debug, Default)]
pub struct MainMenu {
    /// For how long the model behind the menu has been moving.
    seconds: f32,
}

const LOGO: &str = "LBL_GAMELOGO";

/// Whom K2 shows, by the number that the story gives: Darth Sion, Darth Traya, Darth Nihilus, Kreia, and then the player's own
/// character.
const LORDS: [&str; 5] = ["mainmenu01", "mainmenu02", "mainmenu03", "mainmenu04", "mainmenu05"];

impl Screen for MainMenu {
    fn look(&self) -> Look {
        Look {
            layout: "mainmenu",
            first: "BTN_NEWGAME",
            unused: &[
                // The list and the button to go to any module are for the makers, the label for content that never came.
                "LB_MODULES",
                "BTN_WARP",
                "LBL_NEWCONTENT",
                "LBL_BW",
                "LBL_LUCAS",
                // Nothing in the program of K2 names these.
                "BTN_MOREGAMES",
                "BTN_TSLRCM",
            ],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        self.seconds += ui.seconds;
        let view = &ui.program.title;
        let stage = ui.of_game(Both(stage("mainmenu", self.seconds), k2_stage(view, self.seconds)));
        ui.stage("LBL_3DVIEW", stage);
        ui.keep_shape(LOGO);
        if ui.pressed("BTN_NEWGAME") {
            ui.send(ProgramCommand::NewGame);
        }
        if ui.pressed("BTN_LOADGAME") {
            ui.open(Saves::to_load());
        }
        if ui.pressed("BTN_MOVIES") {
            ui.open(Movies);
        }
        if ui.has("BTN_MUSIC") && ui.pressed("BTN_MUSIC") {
            ui.open(Music::default());
        }
        if ui.pressed("BTN_OPTIONS") {
            ui.open(Options::main());
        }
        if ui.pressed("BTN_EXIT") {
            ui.send(ProgramCommand::Quit);
        }
    }
}

fn looping(name: &str, seconds: f32) -> Vec<StageClip> {
    vec![StageClip { name: name.into(), seconds, looping: true, ..StageClip::default() }]
}

/// The model behind the menu, seen from the camera that hangs on it.
fn stage(model: &str, seconds: f32) -> Stage {
    Stage {
        models: vec![StageModel { model: model.into(), clips: looping("default", seconds), ..StageModel::default() }],
        camera: StageCamera {
            node: "camerahook".into(),
            field_of_view: f32::from_bits(0x41b5_ced9),
            ..StageCamera::default()
        },
    }
}

/// The scene behind the menu of K2. The last one is empty, for the character of the last game that was finished.
fn k2_stage(title: &TitleView, seconds: f32) -> Stage {
    let lord = usize::from(title.lord);
    let mut stage = stage(LORDS.get(lord).unwrap_or(&LORDS[0]), seconds);
    if let (4, Some(FigureView { model, texture, attachments })) = (lord, &title.hero) {
        stage.models.push(StageModel {
            model: model.to_string(),
            texture: *texture,
            attachments: attachments.clone(),
            turn: 180.0,
            clips: looping("evil", seconds),
            ..StageModel::default()
        });
    }
    stage
}
