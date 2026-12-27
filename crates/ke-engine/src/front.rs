use std::sync::mpsc::SyncSender;
use std::time::Duration;

use ke_graph::Capture;
use ke_jobs::Background;
use ke_render::RemasterSettings;

use crate::pace::Pace;
use crate::pacing::Timeline;
use crate::screens::Screens;

/// The part of the program in front of the player, as far as tools reach it: the screens, and what is known of their pictures.
#[derive(Debug)]
pub struct Front {
    pub screens: Screens,
    /// Somebody wants a copy of the next picture.
    pub wants_picture: Option<SyncSender<Capture>>,
    /// How evenly the pictures come.
    pub timeline: Timeline,
    /// Width and height of the display in pixels.
    pub size: [u32; 2],
    /// How the Remaster looks.
    pub remaster: RemasterSettings,
}

impl Front {
    pub fn new(pace: Pace, workers: Background, size: [u32; 2]) -> Self {
        Self {
            screens: Screens::new(pace, workers),
            wants_picture: None,
            timeline: Timeline::default(),
            size,
            remaster: RemasterSettings::default(),
        }
    }
}

/// How long the program waits at most for an answer from the render thread.
pub const LONGEST_WAIT: Duration = Duration::from_secs(5);
