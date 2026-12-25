//! The plain data that the threads of the engine exchange.
//!
//! Input and commands go to the game; snapshots, interface views and sound events come out. No logic lives here, so
//! that the game, the renderer, the interface and the audio don't depend on each other.

#![forbid(unsafe_code)]

mod command;
mod craft;
mod creation;
mod dialogue;
mod draw;
mod flight;
mod input;
mod item;
mod menu;
mod minigame;
mod object;
mod party;
mod pazaak;
mod playing;
mod program;
mod settings;
mod snapshot;
mod sound;
mod view;
mod visit;
mod words;

pub use command::Command;
pub use craft::{CraftView, RecipeView, ScrapPages, ScrapView};
pub use creation::{
    CandidateView, CreationCommand, CreationView, DraftNumbers, DraftView, FaceView, LearnableView, LearningView,
    Progress, RankView, Refusal, ScoreView, Step, StepView, Way,
};
pub use dialogue::{
    BarkView, ComputerView, ConversationView, CreditsView, EndingView, FadeView, MovieRequest, ReplyView,
};
pub use draw::{
    Blend, DrawItem, DrawList, Filter, ImageId, Quad, RaiseAxis, Rect, Stage, StageCamera, StageClip, StageHook,
    StageModel, StageRaise, StageView,
};
pub use flight::{Flight, FlightEnd, FlightStart, Leg};
pub use input::StepInput;
pub use item::{ItemCommand, SwoopFitting};
pub use menu::{
    AbilityView, ChoiceOfParty, ChoiceView, ClassView, CompanionView, FigureView, Fit, HandView, ItemView, MapNoteView,
    MapView, MenuView, NoticeView, NumberView, PersonView, PlaceView, PowerView, PropertyView, QuestList, QuestOrder,
    QuestView, SkillView, TalkView,
};
pub use minigame::{MinigameButton, MinigameGun, MinigameKind, MinigameObstacle, MinigameRider, MinigameView};
pub use object::ObjectId;
pub use party::PartyCommand;
pub use pazaak::{
    HandCard, PazaakCard, PazaakHelp, PazaakMove, PazaakSide, PazaakSideDeck, PazaakSpot, PazaakStage, PazaakTable,
    PazaakTurn, PazaakView, ShownCard,
};
pub use playing::{
    ActionView, Alert, FightNews, FightView, Hindrance, Lesson, NearbyKind, NearbyView, Notice, PlayerAction,
    PlayingView, RisingText, TargetView, WayOutView,
};
pub use program::{Activity, LoadingView, MovieView, ProgramCommand, ProgramView, SaveView, TitleView};
pub use settings::{
    AutoPauseSettings, FeedbackSettings, GameplaySettings, GraphicsSettings, KeySetting, MouseSettings, Settings,
    SoundSettings,
};
pub use snapshot::{
    AreaSettings, Attachment, Camera, EffectLook, EffectTarget, Flash, Fog, Follow, Instance, Light, Look, Motion,
    Place, Precipitation, Room, Snapshot, Speech, VideoEffect, VisualEffect, Weather,
};
pub use sound::{
    AmbienceChange, AreaAmbience, AreaMusic, AreaSound, Bark, Footstep, Listener, Maker, MusicChange, Reach, Role,
    RoomSound, Sound, SoundChange, SoundEvent, SoundGroup, SoundId, SoundMode, SoundObject, SoundObjectChange,
    SoundTimes, TimeOfDay, Voice,
};
pub use view::{Gains, InterfaceView, MemberMark, MemberView, SummaryView};
pub use visit::{
    BenchItem, BenchKind, BenchPart, BenchResult, BenchSlot, ContainerView, GalaxyMapView, GoodsView, PlanetCommand,
    PlanetView, StoreView, SwoopPart, SwoopSlot, SwoopWorkshopView, VisitView, WorkbenchView,
};
pub use words::Words;
