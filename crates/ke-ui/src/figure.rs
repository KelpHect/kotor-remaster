//! Characters on the stage of the character sheet.

use ke_frame::{FigureView, RaiseAxis, Stage, StageCamera, StageClip, StageModel, StageRaise};

/// Somebody on the stage whose light shows an alignment, from 0 for dark to 100 (K1 0x006100f0).
///
/// `seconds` says for how long the stage has been there, and `turn` how many degrees the player has turned the figure
/// against the clock.
pub fn stage(figure: &FigureView, tag: &str, alignment: u8, clips: Vec<StageClip>, seconds: f32, turn: f32) -> Stage {
    let light = match alignment {
        0 => "evil".into(),
        // There is no clip for the last step before the brightest one, and the original takes that for both.
        95.. => "good".into(),
        _ => format!("align{}", alignment / 5 + 1),
    };
    // Droids and Wookiees are seen from places of their own.
    let node = match tag {
        "t3m4" | "3cfd" => "camerahookt",
        "hk47" => "camerahookh",
        "zaalbar" => "camerahookz",
        _ => "camerahook",
    };
    let room = StageModel {
        model: "charrec_light".into(),
        clips: vec![StageClip { name: light, seconds, looping: true, ..StageClip::default() }],
        ..StageModel::default()
    };
    let raise = Some(StageRaise { by: 1, along: RaiseAxis::Stage });
    let camera = StageCamera { model: 0, node: node.into(), field_of_view: FIELD_OF_VIEW, raise };
    Stage { models: vec![room, body(figure, clips, turn)], camera }
}

/// How much every stage with a figure shows, in degrees from its lower to its upper edge.
pub const FIELD_OF_VIEW: f32 = f32::from_bits(0x41b5_ced9);

/// A figure for a stage, turned by so many degrees against the clock.
pub fn body(figure: &FigureView, clips: Vec<StageClip>, turn: f32) -> StageModel {
    StageModel {
        model: figure.model.as_str().into(),
        texture: figure.texture,
        attachments: figure.attachments.clone(),
        turn: turn - 90.0,
        clips,
        ..StageModel::default()
    }
}

/// The clip that shows an alignment in the way somebody stands (K1 0x006100f0).
pub fn stance(tag: &str, alignment: u8, seconds: f32) -> StageClip {
    let name = match (tag, alignment) {
        ("t3m4" | "3cfd" | "hk47", _) => "pause1",
        (_, 0..40) => "evil",
        (_, 40..60) => "neutral",
        _ => "good",
    };
    StageClip { name: name.into(), seconds, looping: true, ..StageClip::default() }
}
