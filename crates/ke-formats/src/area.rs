//! Areas: what an area is like (ARE) and what is in it (GIT).
//!
//! K1's readers are at 0x00508c50 and 0x0050dd80, K2's at 0x00523870 and 0x00525c60. Fields marked with K2 are read by the
//! second game only.

use ke_math::{Vec2, Vec3};

use crate::gff::{LocString, Struct};
use crate::objects::{Link, NO_OBJECT, Source, Utc, Utd, Ute, Uti, Utm, Utp, Uts, Utt, Utw, tweak_color};
use crate::state::ObjectState;
use crate::variables::Variables;
use crate::view::{
    Rgb, View, direction, field, field_or, fields, inner, inner_or_default, list, numbered, optional, part, vec2, vec3,
    view,
};
use crate::{CodePage, ResRef};

view! {
    /// An area (ARE): weather, light, rooms and rules, without the objects in it.
    pub struct Are {
        tag: String = field("Tag"),
        name: LocString = field("Name"),
        flags: u32 = field("Flags"),
        /// A row of `loadscreens.2da`.
        load_screen: u16 = field("LoadScreenID"),
        /// A row of `camerastyle.2da`.
        camera_style: i32 = field("CameraStyle"),
        /// What shiny surfaces reflect when their texture asks for the area's surroundings.
        environment_map: ResRef = field("DefaultEnvMap"),
        /// The player can't leave with the party selection or the map.
        unescapable: bool = field("Unescapable"),
        /// Turning it on ends all sneaking (K1 0x00506b90). Otherwise only scripts ask for it.
        restrict_mode: bool = field("RestrictMode"),
        no_rest: bool = field("NoRest"),
        /// K2: the party can't travel from here on the map.
        disable_transit: bool = field("DisableTransit"),
        scripts: AreaScripts = part(),
        weather: Weather = part(),
        light: AreaLight = part(),
        grass: Grass = part(),
        /// Pixels with less alpha than this aren't drawn.
        alpha_test: f32 = field_or("AlphaTest", 0.2),
        rooms: Vec<AreaRoom> = list("Rooms"),
        map: Option<AreaMap> = inner("Map"),
        stealth: Stealth = part(),
        /// Correction of attempts to see and to hear.
        spot_modifier: i32 = field("ModSpotCheck"),
        listen_modifier: i32 = field("ModListenCheck"),
        minigame: Option<MiniGame> = inner("MiniGame"),
        /// K2: the dirt on surfaces, in three layers.
        dirt: [Dirt; 3] = dirt,
    }

    /// The scripts of an area.
    pub struct AreaScripts {
        on_enter: ResRef = field("OnEnter"),
        on_exit: ResRef = field("OnExit"),
        on_heartbeat: ResRef = field("OnHeartbeat"),
        on_user_defined: ResRef = field("OnUserDefined"),
    }

    /// The chances of weather, in hundredths, and the wind.
    pub struct Weather {
        chance_of_rain: i32 = field("ChanceRain"),
        chance_of_snow: i32 = field("ChanceSnow"),
        chance_of_fog: i32 = field("ChanceFog"),
        chance_of_lightning: i32 = field("ChanceLightning"),
        /// 0 none, 1 weak, 2 strong.
        wind: i32 = field("WindPower"),
    }

    /// The light of an area.
    pub struct AreaLight {
        sun: SkyLight = sky_light(["SunAmbientColor", "SunDiffuseColor", "SunFogColor"], ["SunFogNear", "SunFogFar"], ["SunFogOn", "SunShadows"]),
        moon: SkyLight = sky_light(["MoonAmbientColor", "MoonDiffuseColor", "MoonFogColor"], ["MoonFogNear", "MoonFogFar"], ["MoonFogOn", "MoonShadows"]),
        /// Day and night take turns, else `is_night` says which it is.
        day_night_cycle: bool = field("DayNightCycle"),
        is_night: bool = field("IsNight"),
        /// The light on creatures and other things that move.
        dynamic_ambient: Rgb = field("DynAmbientColor"),
        shadow_opacity: Option<u8> = optional("ShadowOpacity"),
        scheme: u8 = field("LightingScheme"),
    }

    /// The grass on faces of the ground whose surface has it.
    pub struct Grass {
        texture: ResRef = field("Grass_TexName"),
        density: f32 = field("Grass_Density"),
        size: f32 = field("Grass_QuadSize"),
        ambient: Rgb = field("Grass_Ambient"),
        diffuse: Rgb = field("Grass_Diffuse"),
        /// K2.
        emissive: Rgb = field("Grass_Emissive"),
        /// How often each quarter of the texture is used: lower left, lower right, upper left, upper right.
        chances: [f32; 4] = fields(["Grass_Prob_LL", "Grass_Prob_LR", "Grass_Prob_UL", "Grass_Prob_UR"]),
    }

    /// The sound of a room.
    pub struct AreaRoom {
        /// The model of the room.
        name: String = field("RoomName"),
        /// The echo.
        reverb: i32 = field("EnvAudio"),
        ambient_scale: f32 = field("AmbientScale"),
        /// K2: how the Force is with those in it.
        force_rating: i32 = field("ForceRating"),
        /// K2: it doesn't rain inside.
        disable_weather: bool = field("DisableWeather"),
        sounds: Vec<RoomSound> = list("PartSounds"),
    }

    /// A sound that the animation of a room starts.
    pub struct RoomSound {
        sound: ResRef = field("Sound"),
        is_looping: bool = field("Looping"),
        /// The node of the room's model it comes from.
        node: String = field("ModelPart"),
        /// The event in the animation that starts it.
        event: String = field("OmenEvent"),
    }

    /// Experience for sneaking through an area.
    pub struct Stealth {
        is_enabled: bool = field("StealthXPEnabled"),
        max: u32 = field("StealthXPMax"),
        current: u32 = field("StealthXPCurrent"),
        /// How much is lost when the player is noticed.
        loss: u32 = field("StealthXPLoss"),
    }

    /// How the map texture lies on the area.
    pub struct AreaMap {
        /// In how many columns the player explores it.
        columns: i32 = field("MapResX"),
        /// How the area is turned on the map: 0 not at all, 1 by half a turn, 2 with y to the right, 3 with y to the left (K1
        /// 0x00578c60).
        rotation: i32 = field("NorthAxis"),
        zoom: i32 = field_or("MapZoom", 1),
        /// Two points on the map, from 0 to 1. The original rounds them to pixels: K1 has 440 by 256, K2 588 by 294.
        map_points: [Vec2; 2] = map_points,
        /// The same two points in the area.
        world_points: [Vec2; 2] = |from: &Struct, page| {
            [vec2(["WorldPt1X", "WorldPt1Y"])(from, page), vec2(["WorldPt2X", "WorldPt2Y"])(from, page)]
        },
    }
}

/// The light of the sun or the moon, and the fog in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyLight {
    /// The light from everywhere.
    pub ambient: Rgb,
    /// The light from above.
    pub diffuse: Rgb,
    /// It throws shadows.
    pub shadows: bool,
    /// There is fog.
    pub fog: bool,
    /// Its colour.
    pub fog_color: Rgb,
    /// Where it begins, and where nothing is visible any more.
    pub fog_range: [f32; 2],
}

fn sky_light(
    [ambient, diffuse, fog_color]: [&str; 3],
    fog_range: [&str; 2],
    [fog, shadows]: [&str; 2],
) -> impl Fn(&Struct, CodePage) -> SkyLight {
    move |from, page| SkyLight {
        ambient: field(ambient)(from, page),
        diffuse: field(diffuse)(from, page),
        shadows: field(shadows)(from, page),
        fog: field(fog)(from, page),
        fog_color: field(fog_color)(from, page),
        fog_range: fog_range.map(|label| from.f32(label).unwrap_or(10_000.0)),
    }
}

/// A layer of dirt on surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dirt {
    /// Alpha, red, green and blue.
    pub color: i32,
    /// Its size.
    pub size: i32,
    /// How it is made.
    pub formula: i32,
    /// How it is mixed with the surface.
    pub function: i32,
}

fn dirt(from: &Struct, _: CodePage) -> [Dirt; 3] {
    let layer = |[color, size, formula, function]: [&str; 4]| Dirt {
        color: from.i32(color).unwrap_or(0),
        size: from.i32(size).unwrap_or(16),
        formula: from.i32(formula).unwrap_or(1),
        function: from.i32(function).unwrap_or(0),
    };
    [
        layer(["DirtyARGBOne", "DirtySizeOne", "DirtyFormulaOne", "DirtyFuncOne"]),
        layer(["DirtyARGBTwo", "DirtySizeTwo", "DirtyFormulaTwo", "DirtyFuncTwo"]),
        layer(["DirtyARGBThree", "DirtySizeThree", "DirtyFormulaThree", "DirtyFuncThree"]),
    ]
}

/// Files of an older version have whole numbers: pixels of a map of 440 by 256.
fn map_points(from: &Struct, _: CodePage) -> [Vec2; 2] {
    let axis = |label, size: f32| from.f32(label).or(from.i32(label).map(|pixel| pixel as f32 / size)).unwrap_or(0.0);
    let point = |x, y| Vec2::new(axis(x, 440.0), axis(y, 256.0));
    [point("MapPt1X", "MapPt1Y"), point("MapPt2X", "MapPt2Y")]
}

/// An object in an area: what it is, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed<T, P> {
    /// Its number, in a saved game.
    pub object: u32,
    /// What it is.
    pub source: Source<T>,
    /// What goes on with it, in a saved game.
    pub state: ObjectState,
    /// Where it is. For some kinds this also says what is special about it in this place.
    pub place: P,
}

/// The structs with this number in a list. The file says whether they name templates or are objects as a whole; an object
/// from a template can still name it.
fn placed<T: View, P: View>(label: &str, id: u32, template: &str) -> impl Fn(&Struct, CodePage) -> Vec<Placed<T, P>> {
    move |from, page| {
        let uses_templates = from.u8("UseTemplates").unwrap_or(0) != 0;
        let object = |object: &Struct| {
            let source = if uses_templates {
                Source::Template(object.resref(template)?)
            } else {
                Source::Here(Box::new(T::view(object, page)))
            };
            let number = object.u32("ObjectId").unwrap_or(NO_OBJECT);
            let state = ObjectState::read(object, page);
            Some(Placed { object: number, source, state, place: P::view(object, page) })
        };
        from.list(label).iter().filter(|object| object.id == id).filter_map(object).collect()
    }
}

view! {
    /// What is in an area (GIT). In a saved game this also says what has changed there.
    pub struct Git {
        creatures: Vec<Placed<Utc, Place>> = placed("Creature List", 4, "TemplateResRef"),
        items: Vec<Placed<Uti, Place>> = placed("List", 0, "TemplateResRef"),
        doors: Vec<Placed<Utd, DoorPlace>> = placed("Door List", 8, "TemplateResRef"),
        placeables: Vec<Placed<Utp, PlaceablePlace>> = placed("Placeable List", 9, "TemplateResRef"),
        triggers: Vec<Placed<Utt, TriggerPlace>> = placed("TriggerList", 1, "TemplateResRef"),
        encounters: Vec<Placed<Ute, EncounterPlace>> = placed("Encounter List", 7, "TemplateResRef"),
        sounds: Vec<Placed<Uts, SoundPlace>> = placed("SoundList", 6, "TemplateResRef"),
        stores: Vec<Placed<Utm, StorePlace>> = placed("StoreList", 11, "ResRef"),
        waypoints: Vec<PlacedWaypoint> = numbered("WaypointList", 5),
        area_effects: Vec<AreaEffect> = numbered("AreaEffectList", 13),
        cameras: Vec<StaticCamera> = list("CameraList"),
        properties: AreaProperties = inner_or_default("AreaProperties"),
        /// What the player has seen of the map.
        explored: Option<Explored> = inner("AreaMap"),
        /// The weather in a saved game: 0 clear, 1 rain, 2 snow.
        current_weather: u8 = field("CurrentWeather"),
        weather_started: bool = field("WeatherStarted"),
        variables: Variables = part(),
    }

    /// Where a creature or item is. K1 doesn't read the orientation of items (0x00504de0).
    pub struct Place {
        position: Vec3 = vec3(["XPosition", "YPosition", "ZPosition"]),
        orientation: Vec3 = vec3(["XOrientation", "YOrientation", "ZOrientation"]),
    }

    /// Where a shop is.
    pub struct StorePlace {
        position: Vec3 = vec3(["XPosition", "YPosition", "ZPosition"]),
        orientation: Vec3 = direction(["XOrientation", "YOrientation", "ZOrientation"], Vec3::Y),
    }

    /// Where a door is.
    pub struct DoorPlace {
        position: Vec3 = vec3(["X", "Y", "Z"]),
        /// Radians, counter-clockwise from the model's own direction.
        bearing: f32 = field("Bearing"),
        /// Where it leads, in place of what the template says.
        link: Link = part(),
        /// K2: its name for scripts, in place of the template's.
        k2_tag: Option<String> = optional("Tag"),
        /// K2: a colour for its model.
        tweak_color: Option<u32> = tweak_color,
    }

    /// Where a placeable is.
    pub struct PlaceablePlace {
        position: Vec3 = vec3(["X", "Y", "Z"]),
        /// Radians, counter-clockwise from the model's own direction.
        bearing: f32 = field("Bearing"),
        /// K2: a colour for its model.
        tweak_color: Option<u32> = tweak_color,
    }

    /// Where a trigger is.
    pub struct TriggerPlace {
        position: Vec3 = vec3(["XPosition", "YPosition", "ZPosition"]),
        /// Its corners, relative to the position.
        corners: Vec<Vec3> = |from: &Struct, page| {
            let corners = from.list("Geometry").iter().filter(|corner| corner.id == 3);
            corners.map(|corner| vec3(["PointX", "PointY", "PointZ"])(corner, page)).collect()
        },
        /// Where it leads, in place of what the template says.
        link: Link = part(),
    }

    /// Where an encounter is.
    pub struct EncounterPlace {
        position: Vec3 = vec3(["XPosition", "YPosition", "ZPosition"]),
        /// Its corners, relative to the position.
        corners: Vec<Vec3> = |from: &Struct, page| {
            from.list("Geometry").iter().map(|corner| vec3(["X", "Y", "Z"])(corner, page)).collect()
        },
        /// Where creatures appear.
        spawn_points: Vec<SpawnPoint> = list("SpawnPointList"),
    }

    /// A place where an encounter creates creatures.
    pub struct SpawnPoint {
        position: Vec3 = vec3(["X", "Y", "Z"]),
        /// Radians.
        orientation: f32 = field("Orientation"),
    }

    /// Where a sound is.
    pub struct SoundPlace {
        position: Vec3 = vec3(["XPosition", "YPosition", "ZPosition"]),
        generated_type: u32 = field("GeneratedType"),
    }

    /// A waypoint in an area. These have no template.
    pub struct PlacedWaypoint {
        object: u32 = field_or("ObjectId", NO_OBJECT),
        waypoint: Utw = part(),
        state: ObjectState = part(),
    }

    /// A camera that conversations can switch to.
    pub struct StaticCamera {
        id: i32 = field_or("CameraID", -1),
        position: Vec3 = field("Position"),
        /// A rotation: w, x, y, z.
        orientation: [f32; 4] = |from: &Struct, _| from.quat("Orientation").unwrap_or([1.0, 0.0, 0.0, 0.0]),
        /// Degrees, added to the rotation.
        pitch: f32 = field("Pitch"),
        /// How high it is above `position`.
        height: f32 = field("Height"),
        /// Degrees.
        field_of_view: f32 = field_or("FieldOfView", 55.0),
        /// How far it hears.
        microphone_range: f32 = field("MicRange"),
    }

    /// Settings that replace those of the area file. K1 reads them at 0x00507490 and 0x005c95f0.
    pub struct AreaProperties {
        unescapable: Option<bool> = optional("Unescapable"),
        restrict_mode: Option<bool> = optional("RestrictMode"),
        stealth_enabled: Option<bool> = optional("StealthXPEnabled"),
        stealth_max: Option<u32> = optional("StealthXPMax"),
        stealth_current: Option<u32> = optional("StealthXPCurrent"),
        stealth_loss: Option<u32> = optional("StealthXPLoss"),
        fog_color: Option<Rgb> = optional("SunFogColor"),
        /// The party stands in a door or trigger that leads elsewhere, and the numbers of the next and of this visit.
        transition_pending: Option<bool> = optional("TransPending"),
        transition_next: Option<u8> = optional("TransPendNextID"),
        transition_current: Option<u8> = optional("TransPendCurrID"),
        /// Rows of `ambientmusic.2da`.
        music_day: i32 = field_or("MusicDay", 2),
        music_night: i32 = field_or("MusicNight", 3),
        music_battle: i32 = field_or("MusicBattle", 1),
        /// The pause between two pieces, in milliseconds.
        music_delay: i32 = field_or("MusicDelay", 5000),
        /// Rows of `ambientsound.2da`, and their volumes from 0 to 127.
        ambient_day: i32 = field_or("AmbientSndDay", 1),
        ambient_night: i32 = field_or("AmbientSndNight", 2),
        ambient_day_volume: i32 = field("AmbientSndDayVol"),
        ambient_night_volume: i32 = field("AmbientSndNitVol"),
    }

    /// Which parts of the map the player has seen.
    pub struct Explored {
        columns: i32 = field("AreaMapResX"),
        rows: i32 = field("AreaMapResY"),
        /// One bit per part, row by row.
        seen: Vec<u8> = |from: &Struct, _| from.binary("AreaMapData").unwrap_or_default().to_vec(),
    }

    /// An effect on everybody in a part of the area, in a saved game. K1 reads it at 0x00594b00, K2 at 0x0062db90.
    pub struct AreaEffect {
        object: u32 = field_or("ObjectId", NO_OBJECT),
        tag: String = field("Tag"),
        /// A row of `vfx_persistent.2da`.
        effect: i32 = field("AreaEffectId"),
        /// 0 a circle, 1 a rectangle.
        shape: u8 = field("Shape"),
        radius: f32 = field("Radius"),
        length: f32 = field("Length"),
        width: f32 = field("Width"),
        position: Vec3 = vec3(["PositionX", "PositionY", "PositionZ"]),
        orientation: Vec3 = direction(["OrientationX", "OrientationY", "OrientationZ"], Vec3::Y),
        /// A row of `spells.2da`.
        spell: u32 = field("SpellId"),
        spell_level: i32 = field("SpellLevel"),
        save_dc: i32 = field("SpellSaveDC"),
        meta_magic: u8 = field("MetaMagicType"),
        creator: u32 = field("CreatorId"),
        linked_object: u32 = field("LinkedToObject"),
        last_entered: u32 = field("LastEntered"),
        last_left: u32 = field("LastLeft"),
        duration: u32 = field("Duration"),
        /// As in the lowest bits of [`Effect::subtype`](crate::state::Effect::subtype).
        duration_kind: u8 = field("DurationType"),
        /// Day and time of day, in milliseconds.
        last_heartbeat: [u32; 2] = fields(["LastHrtbtDay", "LastHrtbtTime"]),
        state: ObjectState = part(),
    }

    /// A race or a fight with guns (K1 0x006723d0, K2 0x0083db30).
    pub struct MiniGame {
        /// 1 a race, 2 a fight with guns.
        kind: u32 = field("Type"),
        /// How far the mouse or stick moves the player, in metres per second.
        movement_per_second: f32 = field("MovementPerSec"),
        lateral_acceleration: f32 = field_or("LateralAccel", 60.0),
        bump_plane: u32 = field("Bump_Plane"),
        does_bump: bool = field("DoBumping"),
        uses_inertia: bool = field("UseInertia"),
        degrees_of_freedom: u32 = field("DOF"),
        music: ResRef = field("Music"),
        near_clip: f32 = field_or("Near_Clip", 0.1),
        far_clip: f32 = field_or("Far_Clip", 100.0),
        /// Degrees.
        view_angle: f32 = field_or("CameraViewAngle", 65.0),
        player: Option<MiniGamePlayer> = inner("Player"),
        mouse: Mouse = inner_or_default("Mouse"),
        enemies: Vec<MiniGameEnemy> = list("Enemies"),
        obstacles: Vec<MiniGameObstacle> = list("Obstacles"),
    }

    /// Which way the mouse steers.
    pub struct Mouse {
        axis_x: u32 = field("AxisX"),
        axis_y: u32 = field("AxisY"),
        flip_x: bool = field("FlipAxisX"),
        flip_y: bool = field("FlipAxisY"),
    }

    /// Something that follows a track in a minigame.
    pub struct Follower {
        models: Vec<MiniGameModel> = list("Models"),
        track: ResRef = field("Track"),
        hit_points: u32 = field("Hit_Points"),
        max_hit_points: u32 = field("Max_HPs"),
        /// The size of the sphere that is hit, or -1 for that of the model.
        radius: f32 = field_or("Sphere_Radius", -1.0),
        /// How often it goes along the track, or less than 0 for ever.
        loops: i32 = field_or("Num_Loops", -10),
        bump_damage: i32 = field("Bump_Damage"),
        /// How long nothing hurts it after a hit, in seconds.
        invincibility: f32 = field("Invince_Period"),
        guns: Vec<GunBank> = list("Gun_Banks"),
        scripts: MiniGameScripts = inner_or_default("Scripts"),
        sounds: FollowerSounds = inner_or_default("Sounds"),
    }

    /// The player in a minigame.
    pub struct MiniGamePlayer {
        follower: Follower = part(),
        camera: ResRef = field("Camera"),
        camera_rotates: bool = field("CameraRotate"),
        min_speed: f32 = field_or("Minimum_Speed", -1.0),
        max_speed: f32 = field_or("Maximum_Speed", 100.0),
        acceleration_time: f32 = field_or("Accel_Secs", -1.0),
        /// How far the player gets away from the track, along and against each axis.
        tunnel: Vec3 = vec3(["TunnelXPos", "TunnelYPos", "TunnelZPos"]),
        tunnel_back: Vec3 = vec3(["TunnelXNeg", "TunnelYNeg", "TunnelZNeg"]),
        /// Along these axes there is no limit.
        tunnel_is_infinite: Vec3 = field("TunnelInfinite"),
        start: Vec3 = vec3(["Start_Offset_X", "Start_Offset_Y", "Start_Offset_Z"]),
        target: Vec3 = vec3(["Target_Offset_X", "Target_Offset_Y", "Target_Offset_Z"]),
    }

    /// An enemy in a minigame.
    pub struct MiniGameEnemy {
        follower: Follower = part(),
        is_trigger: bool = field("Trigger"),
    }

    /// An obstacle on the track.
    pub struct MiniGameObstacle {
        name: ResRef = field("Name"),
        scripts: MiniGameScripts = inner_or_default("Scripts"),
    }

    /// A model in a minigame.
    pub struct MiniGameModel {
        model: ResRef = field("Model"),
        /// It turns with the track.
        rotates: bool = field_or("RotatingModel", true),
    }

    /// The guns of a player or enemy.
    pub struct GunBank {
        id: u32 = field_or("BankID", u32::MAX),
        model: ResRef = field("Gun_Model"),
        bullet: Option<Bullet> = inner("Bullet"),
        fire_sound: ResRef = field("Fire_Sound"),
        /// How enemies aim.
        sensing_radius: f32 = field("Sensing_Radius"),
        horizontal_spread: f32 = field("Horiz_Spread"),
        vertical_spread: f32 = field("Vert_Spread"),
        inaccuracy: f32 = field("Inaccuracy"),
    }

    /// What a gun shoots.
    pub struct Bullet {
        model: ResRef = field("Bullet_Model"),
        damage: u32 = field("Damage"),
        /// Seconds.
        lifespan: f32 = field("Lifespan"),
        /// Seconds between two shots.
        rate_of_fire: f32 = field("Rate_Of_Fire"),
        speed: f32 = field("Speed"),
        /// Whom it hits.
        target_type: u32 = field("Target_Type"),
        collision_sound: ResRef = field("Collision_Sound"),
    }

    /// The scripts in a minigame.
    pub struct MiniGameScripts {
        on_create: ResRef = field("OnCreate"),
        on_heartbeat: ResRef = field("OnHeartbeat"),
        on_animation_event: ResRef = field("OnAnimEvent"),
        on_hit_bullet: ResRef = field("OnHitBullet"),
        on_hit_follower: ResRef = field("OnHitFollower"),
        on_hit_obstacle: ResRef = field("OnHitObstacle"),
        on_hit_world: ResRef = field("OnHitWorld"),
        on_damage: ResRef = field("OnDamage"),
        on_death: ResRef = field("OnDeath"),
        on_fire: ResRef = field("OnFire"),
        on_track_loop: ResRef = field("OnTrackLoop"),
        on_accelerate: ResRef = field("OnAccelerate"),
        on_brake: ResRef = field("OnBrake"),
    }

    /// The sounds of a player or enemy.
    pub struct FollowerSounds {
        engine: ResRef = field("Engine"),
        death: ResRef = field("Death"),
    }
}
