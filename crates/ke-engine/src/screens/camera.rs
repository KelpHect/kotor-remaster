use ke_formats::area::Are;
use ke_formats::{ResId, ResRef, ResType};
use ke_frame::{Camera, EffectLook, EffectTarget, Instance, ObjectId, VisualEffect};
use ke_game::Content;
use ke_math::{Segment, Vec2, Vec3};
use ke_render::Renderer;

use super::steering::Steering;
use super::walls::Walls;

/// The camera behind the leader, which the player turns. It lives between the pictures and not in the game, so it answers at
/// once (K1 0x0063bcb0).
#[derive(Debug, Default)]
pub struct FreeCamera {
    /// The area that it is in.
    area: ResRef,
    /// Which way it looks, in radians against the clock from +X.
    heading: f32,
    /// How fast it turns, in degrees per second against the clock.
    speed: f32,
    /// How far the player has tilted it up from where the area has it, in degrees. Only in K2.
    tilt: f32,
    /// Where it was in the last picture.
    eye: Option<Vec3>,
    dash: Option<Dash>,
    /// It is where the eyes of the leader are.
    has_own_eyes: bool,
}

/// The leader has begun to run with the Force. For a moment the view gets very wide, and the camera comes so near that the
/// leader stays as big as before (K1 0x006a4580, 0x0063bcb0, K2 0x00875d50).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dash {
    /// The number of the visual effect that does it.
    effect: u32,
    leader: ObjectId,
    /// The step in which it began.
    since: u64,
    is_over: bool,
}

/// Where the camera is: a row of `camerastyle.2da`, which the area names.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Style {
    /// How far it is behind the leader, in metres.
    distance: f32,
    /// How far it is above the leader's head.
    height: f32,
    /// How far it looks down, in degrees.
    down: f32,
    field_of_view: f32,
    eyes: Eyes,
}

/// How the player looks around with the leader's own eyes, by the same table.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Eyes {
    /// How far the view turns and tilts when the mouse would turn the usual camera by a degree. In the original it depends on
    /// how many pictures there are: this is for 60 in a second (K1 0x00639d00, 0x0063fe10).
    turning: f32,
    tilting: f32,
    /// How far it goes up and down, in degrees.
    up: f32,
    down: f32,
}

/// What the camera follows.
#[derive(Clone, Copy, Debug)]
pub struct Followed<'a> {
    pub area: ResRef,
    pub content: &'a Content,
    pub walls: &'a Walls,
    /// Whoever has drawn the last picture knows the doors in it, and how far they were open.
    pub renderer: Option<&'a Renderer>,
    /// How the leader is drawn, if it is.
    pub leader: Option<&'a Instance>,
    /// Where the leader stands in this picture.
    pub place: Vec3,
    /// Where others stand, and how near the camera comes to them.
    pub crowd: &'a [(Vec3, f32)],
    /// How high the leader's head is.
    pub head: f32,
    /// Where the leader's eyes are, seen from where it stands, when the player looks through them.
    pub eyes: Option<Vec3>,
    pub effects: &'a [VisualEffect],
    /// The step that this picture shows, with the part of the way to the next one.
    pub step: f64,
    pub is_paused: bool,
}

impl Followed<'_> {
    /// Where a line ends at a wall, at a door or at another thing that keeps the camera out.
    fn end(&self, line: Segment) -> Option<Vec3> {
        let wall = self.walls.end(line);
        let line = Segment { to: wall.unwrap_or(line.to), ..line };
        self.renderer.and_then(|renderer| renderer.end(line)).or(wall)
    }
}

/// How fast the keys turn the camera at most, in degrees per second, how fast it gets there, and how fast it stops (K1
/// 0x0061d9e0).
const FASTEST: f32 = 200.0;
const ACCELERATION: f32 = 500.0;
const DECELERATION: f32 = 2000.0;

/// How fast the stick tilts the camera, in degrees per second, and how far it goes up and down (K2 0x007e08a0).
const TILTING: f32 = 50.0;
const MOST_TILT: f32 = 30.0;

impl FreeCamera {
    /// Which way it looks, in radians against the clock from +X.
    pub fn heading(&self) -> f32 {
        self.heading
    }

    /// Follows the leader, `seconds` after the last picture.
    pub fn follow(&mut self, followed: &Followed, steering: &Steering, seconds: f32) -> Camera {
        if self.area != followed.area
            && let Some(leader) = followed.leader
        {
            // Whoever arrives somewhere is seen from behind.
            let ahead = leader.place.turn * Vec3::Y;
            (self.area, self.speed, self.heading) = (followed.area, 0.0, ahead.y.atan2(ahead.x));
            (self.tilt, self.eye) = (0.0, None);
        }
        let style = Style::of(followed.area, followed.content);
        if self.has_own_eyes != followed.eyes.is_some() {
            self.has_own_eyes = followed.eyes.is_some();
            // It begins with what the leader looks at, and ends behind the leader (K1 0x006413c0).
            let ahead = followed.leader.map(|leader| leader.place.turn * Vec3::Y);
            self.heading = ahead.map_or(self.heading, |ahead| ahead.y.atan2(ahead.x));
            (self.tilt, self.speed, self.eye) = (0.0, 0.0, None);
        }
        if let Some(eyes) = followed.eyes {
            return self.look_around(followed.place, eyes, style, steering, seconds);
        }
        self.turn(steering, seconds);
        self.dash = self.dash_now(followed);
        let style = self.dash.map_or(style, |dash| dash.widen(style, followed.step));
        let ahead = Vec3::new(self.heading.cos(), self.heading.sin(), 0.0);
        let head = followed.place + Vec3::Z * followed.head;
        // Where something has pushed it nearer, it goes back bit by bit: half of the way in a sixtieth of a second (K1
        // 0x006398f0).
        let distance = self.eye.map_or(style.distance, |eye| {
            let last = (eye - head).truncate().length();
            style.distance + (last - style.distance) * 0.5_f32.powf(seconds * 60.0)
        });
        let eye = head - ahead * distance + Vec3::Z * style.height;
        let eye = keep_clear(head, pass_by(head, eye, followed.crowd), |line| followed.end(line));
        self.eye = Some(eye);
        let (sin, cos) = (style.down - self.tilt).to_radians().sin_cos();
        Camera {
            eye,
            forward: ahead * cos - Vec3::Z * sin,
            up: ahead * sin + Vec3::Z * cos,
            field_of_view: style.field_of_view,
            ..Camera::default()
        }
    }

    /// Looks from the eyes of the leader, who turns with the view.
    fn look_around(&mut self, place: Vec3, eyes: Vec3, style: Style, steering: &Steering, seconds: f32) -> Camera {
        let Eyes { turning, tilting, up, down } = style.eyes;
        let mouse = steering.mouse * turning;
        // The keys tilt it as far in a second as it goes.
        let mouse_tilt = steering.tilt * up.max(down) * seconds + steering.mouse_tilt * tilting;
        let tilt = (self.tilt + mouse_tilt).clamp(-down, up);
        self.turn(&Steering { mouse, tilt: 0.0, mouse_tilt: 0.0, ..*steering }, seconds);
        self.tilt = tilt;
        let ahead = Vec3::new(self.heading.cos(), self.heading.sin(), 0.0);
        let right = ahead.cross(Vec3::Z);
        let (sin, cos) = tilt.to_radians().sin_cos();
        Camera {
            eye: place + right * eyes.x + ahead * eyes.y + Vec3::Z * eyes.z,
            forward: ahead * cos + Vec3::Z * sin,
            up: Vec3::Z * cos - ahead * sin,
            field_of_view: style.field_of_view,
            ..Camera::default()
        }
    }

    /// The dash of the leader, if there is one. A pause ends it, and so does another leader (K1 0x006a4e70).
    fn dash_now(&self, followed: &Followed) -> Option<Dash> {
        let leader = followed.leader?.object;
        let is_new = |effect: &&VisualEffect| {
            effect.on == EffectTarget::Object(leader) && self.dash.is_none_or(|dash| dash.effect < effect.id)
        };
        let new = followed.effects.iter().filter(is_new).filter(|effect| widens(effect, followed.content));
        let new = new.map(|effect| Dash { effect: effect.id, leader, since: effect.since, is_over: false }).last();
        let dash = new.or(self.dash)?;
        Some(Dash { is_over: dash.is_over || followed.is_paused || dash.leader != leader, ..dash })
    }

    /// The keys turn it with some momentum: the speed gets closer to the wanted one the faster, the farther it is from it (K1
    /// 0x006d10d0). The mouse turns it at once.
    fn turn(&mut self, steering: &Steering, seconds: f32) {
        let wanted = steering.turn * FASTEST;
        let rate = if steering.turn == 0.0 { DECELERATION } else { ACCELERATION } / FASTEST;
        let left = (-rate * seconds).exp();
        // The way that a speed makes which changes like this.
        let turned = wanted * seconds + (self.speed - wanted) * (1.0 - left) / rate;
        self.speed = wanted + (self.speed - wanted) * left;
        if steering.turn == 0.0 && self.speed.abs() < 0.1 {
            self.speed = 0.0;
        }
        let tilted = steering.tilt * TILTING * seconds + steering.mouse_tilt;
        self.tilt = (self.tilt + tilted).clamp(-MOST_TILT, MOST_TILT);
        self.heading = (self.heading + (turned + steering.mouse).to_radians()).rem_euclid(std::f32::consts::TAU);
    }
}

/// Whether an effect widens the view of whoever it runs on.
fn widens(effect: &VisualEffect, content: &Content) -> bool {
    /// The number of the program in `visualeffects.2da`.
    const PROGRAM: i32 = 1500;
    let EffectLook::Row(label) = effect.look else { return false };
    content.table("visualeffects").is_some_and(|table| {
        let program = table.row(&label.to_string()).and_then(|row| table.int(row, table.column("progfx_impact")));
        program == Some(PROGRAM)
    })
}

impl Dash {
    /// The style of the camera at a step.
    fn widen(self, style: Style, step: f64) -> Style {
        /// The widest view, in degrees, and how many seconds it takes to get there and back.
        const WIDEST: f32 = 135.0;
        const THERE: f32 = 0.75;
        const BACK: f32 = 4.0;
        let passed = ((step - self.since as f64) / 60.0) as f32;
        let share = (passed / THERE).min(1.0 - (passed - THERE) / BACK);
        if self.is_over || share <= 0.0 {
            return style;
        }
        let field_of_view = style.field_of_view + (WIDEST - style.field_of_view) * share;
        let size = |angle: f32| (angle.to_radians() / 2.0).tan();
        let distance = style.distance * size(style.field_of_view) / size(field_of_view);
        Style { field_of_view, distance, ..style }
    }
}

/// How much room the camera needs on each side, in metres (K1 0x007a241c).
const SPACE: f32 = 0.35;

/// Brings the camera in front of somebody who stands where it would be (K1 0x004bf650). `crowd` says who stands where, and
/// how near it comes to them.
fn pass_by(head: Vec3, eye: Vec3, crowd: &[(Vec3, f32)]) -> Vec3 {
    let (from, way) = (head.truncate(), (eye - head).truncate());
    let mut end = eye;
    // In front of one it may stand in another. Each round brings it nearer, and a few are enough for a crowd.
    for _ in 0..8 {
        let is_inside = |point: Vec2, (place, space): (Vec3, f32)| point.distance(place.truncate()) < space;
        let other = crowd.iter().find(|other| is_inside(end.truncate(), **other) && !is_inside(from, **other));
        let Some((place, space)) = other else { break };
        // Where the way from the head enters the circle around the other.
        let to = from - place.truncate();
        let (a, b, c) = (way.length_squared(), to.dot(way), to.length_squared() - space * space);
        let share = (-b - (b * b - a * c).max(0.0).sqrt()) / a - 0.001 / a.sqrt();
        if !(0.0..1.0).contains(&share) {
            break;
        }
        end = (from + way * share).extend(head.z + (eye.z - head.z) * share * share - 0.01);
    }
    end
}

/// Keeps the camera out of walls and doors: four lines go from the head of the leader past it, on both sides, above and below. The one
/// that is cut off most pushes it nearer, and a little up (K1 0x0063b050).
fn keep_clear(head: Vec3, eye: Vec3, end: impl Fn(Segment) -> Option<Vec3>) -> Vec3 {
    let away = eye - head;
    let side = Vec3::new(-away.y, away.x, 0.0).normalize_or_zero();
    let cut = |aside: Vec3| {
        let to = eye + aside * SPACE;
        Some(end(Segment { from: head, to })?.distance(to))
    };
    let Some(cut) = [side, -side, Vec3::Z, -Vec3::Z].into_iter().filter_map(cut).reduce(f32::max) else { return eye };
    let share = cut / away.length();
    eye - away * share + Vec3::Z * share * (SPACE + 0.15)
}

impl Style {
    /// The first row of both games.
    const USUAL: Self = Self {
        distance: 3.2,
        height: 0.45,
        down: 7.0,
        field_of_view: 55.0,
        eyes: Eyes { turning: 25.0 / 120.0, tilting: 12.0 / 60.0, up: 15.0, down: 20.0 },
    };

    /// The style of an area (K1 0x00508c50, 0x00638070).
    fn of(area: ResRef, content: &Content) -> Self {
        let Some(table) = content.table("camerastyle") else { return Self::USUAL };
        let row = content.get::<Are>(ResId::new(area, ResType::ARE)).map_or(0, |area| area.camera_style);
        let read = |column: &str| table.float(usize::try_from(row).ok()?, table.column(column));
        // K2 has a column each for the two machines it was made for.
        let speed = |column: &str| read(&format!("fl_{column}")).or_else(|| read(&format!("fl_pc_{column}")));
        let usual = Self::USUAL.eyes;
        let eyes = Eyes {
            turning: speed("rotatespeed").map_or(usual.turning, |speed| speed / 120.0),
            tilting: speed("tiltspeed").map_or(usual.tilting, |speed| speed / 60.0),
            up: read("fl_lookup").unwrap_or(usual.up),
            down: read("fl_lookdown").unwrap_or(usual.down),
        };
        Self {
            eyes,
            distance: read("distance").unwrap_or(Self::USUAL.distance),
            height: read("height").unwrap_or(Self::USUAL.height),
            down: read("pitch").map_or(Self::USUAL.down, |pitch| 90.0 - pitch),
            field_of_view: read("viewangle").filter(|angle| *angle != 0.0).unwrap_or(Self::USUAL.field_of_view),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use ke_formats::{Game, TwoDa};
    use ke_frame::Place;
    use ke_math::Quat;

    use super::*;

    #[test]
    fn it_stands_behind_whoever_arrives_and_turns_around_it() {
        let (content, walls) = (Content::new(Game::K1), Walls::default());
        // Models look along +Y, so this one looks to the west.
        let west = Place { position: Vec3::ZERO, turn: Quat::from_rotation_z(FRAC_PI_2) };
        let leader = Instance { place: west, ..Instance::default() };
        let area = ResRef::new("yard").expect("short");
        let followed = Followed {
            area,
            content: &content,
            walls: &walls,
            renderer: None,
            leader: Some(&leader),
            place: Vec3::new(1.0, 2.0, 0.5),
            crowd: &[],
            head: 1.5,
            eyes: None,
            effects: &[],
            step: 0.0,
            is_paused: false,
        };
        let mut camera = FreeCamera::default();
        let seen = camera.follow(&followed, &Steering::default(), 0.1);
        assert!((camera.heading() - PI).abs() < 1e-5, "{}", camera.heading());
        assert!(seen.eye.distance(Vec3::new(4.2, 2.0, 2.45)) < 1e-5, "{seen:?}");
        assert!(seen.forward.x < -0.99 && seen.forward.z < -0.1 && seen.forward.dot(seen.up).abs() < 1e-6, "{seen:?}");

        // Half a turn with the mouse, whichever way the leader looks now.
        let mouse = Steering { mouse: -180.0, ..Steering::default() };
        let seen = camera.follow(&Followed { leader: None, ..followed }, &mouse, 0.1);
        assert!(seen.eye.distance(Vec3::new(-2.2, 2.0, 2.45)) < 1e-4, "{seen:?}");
    }

    #[test]
    fn the_player_looks_with_the_eyes_of_the_leader_and_comes_back_behind_it() {
        let content = Content::new(Game::K1);
        // The leader looks to the west.
        let west = Place { turn: Quat::from_rotation_z(FRAC_PI_2), ..Place::default() };
        let leader = Instance { place: west, ..Instance::default() };
        let usual = Followed {
            area: ResRef::new("yard").expect("short"),
            content: &content,
            walls: &Walls::default(),
            renderer: None,
            leader: Some(&leader),
            place: Vec3::new(1.0, 2.0, 0.0),
            crowd: &[],
            head: 1.5,
            eyes: None,
            effects: &[],
            step: 0.0,
            is_paused: false,
        };
        let looking = Followed { eyes: Some(Vec3::new(0.0, 0.1, 1.6)), ..usual };
        let mut camera = FreeCamera::default();
        // The camera has been turned away from where the leader looks.
        camera.follow(&usual, &Steering { mouse: 90.0, ..Steering::default() }, 0.1);
        let still = Steering::default();
        let seen = camera.follow(&looking, &still, 0.1);
        assert!(
            seen.eye.distance(Vec3::new(0.9, 2.0, 1.6)) < 1e-5 && seen.forward.distance(-Vec3::X) < 1e-5,
            "{seen:?}"
        );
        // The keys and the mouse tilt it, but not farther than the table says.
        let mut pitch = |tilt, mouse_tilt| {
            let seen = camera.follow(&looking, &Steering { tilt, mouse_tilt, ..still }, 0.1);
            seen.forward.z.asin().to_degrees().round()
        };
        assert_eq!([pitch(1.0, 0.0), pitch(0.0, 20.0), pitch(0.0, 100.0), pitch(0.0, -900.0)], [2.0, 6.0, 15.0, -20.0]);
        let after = camera.follow(&usual, &still, 0.1);
        assert!(after.eye.x > 4.0 && after.forward.distance(-Vec3::X) < 0.2, "{after:?}");
    }

    #[test]
    fn a_wall_behind_the_leader_pushes_it_nearer() {
        // A wall across the way to the south, 2 metres behind the leader.
        let corner = |x, z| Vec3::new(x, -2.0, z);
        let walls = Walls::new(vec![[corner(9.0, -9.0), corner(-9.0, -9.0), corner(0.0, 20.0)]]);
        let content = Content::new(Game::K1);
        let leader = Instance::default();
        let area = ResRef::new("yard").expect("short");
        let (place, head) = (Vec3::ZERO, 1.5);
        let followed = Followed {
            area,
            content: &content,
            walls: &walls,
            renderer: None,
            leader: Some(&leader),
            place,
            crowd: &[],
            head,
            eyes: None,
            effects: &[],
            step: 0.0,
            is_paused: false,
        };
        let mut camera = FreeCamera::default();
        let still = Steering::default();
        let near = (0..60).map(|_| camera.follow(&followed, &still, 1.0 / 60.0).eye).last().expect("sixty pictures");
        assert!((-2.0..-1.0).contains(&near.y) && near.z > 1.95, "{near:?}");
        // Then the leader goes away from it.
        let place = Vec3::new(0.0, 9.0, 0.0);
        let far = (0..60).map(|_| camera.follow(&Followed { place, ..followed }, &still, 1.0 / 60.0).eye).last();
        assert!(far.expect("sixty pictures").distance(Vec3::new(0.0, 5.8, 1.95)) < 0.01, "{far:?}");
    }

    #[test]
    fn the_view_gets_wide_for_a_moment_when_the_leader_begins_to_run_with_the_force() {
        let mut content = Content::new(Game::K1);
        let table = "2DA V2.0\n\nprogfx_impact\n1001 ****\n1020 1500\n";
        let name = ResId::new(ResRef::new("visualeffects").expect("short"), ResType::TWO_DA);
        content.insert(name, TwoDa::read(table.as_bytes()).expect("a table"));
        let leader = Instance { object: ObjectId::new(7), ..Instance::default() };
        let effect = |id, row, object| VisualEffect {
            id,
            look: EffectLook::Row(row),
            on: EffectTarget::Object(ObjectId::new(object)),
            source: None,
            source_node: 0,
            since: 600,
            lasts: false,
        };
        let others = [effect(1, 1001, 7), effect(2, 1020, 8)];
        let dash = [effect(3, 1020, 7)];
        let still = Followed {
            area: ResRef::new("yard").expect("short"),
            content: &content,
            walls: &Walls::default(),
            renderer: None,
            leader: Some(&leader),
            place: Vec3::ZERO,
            crowd: &[],
            head: 1.5,
            eyes: None,
            effects: &others,
            step: 645.0,
            is_paused: false,
        };
        let mut camera = FreeCamera::default();
        // After a second between two pictures the camera is where it wants to be.
        let mut look = |followed: Followed| {
            let seen = camera.follow(&followed, &Steering::default(), 1.0);
            (seen.field_of_view.round(), (-seen.eye.y * 100.0).round())
        };
        let usual = (55.0, 320.0);
        assert_eq!(look(still), usual, "neither of them does it");
        assert_eq!(look(Followed { effects: &dash, step: 600.0, ..still }), usual);
        // Three quarters of a second there, four back. By then the effect is no longer listed.
        assert_eq!(look(Followed { effects: &dash, step: 645.0, ..still }), (135.0, 69.0));
        assert_eq!(look(Followed { effects: &[], step: 765.0, ..still }), (95.0, 153.0));
        assert_eq!(look(Followed { effects: &[], step: 885.0, ..still }), usual);
        // A pause ends it for good.
        let again = [effect(4, 1020, 7)];
        assert_eq!(look(Followed { effects: &again, ..still }), (135.0, 69.0));
        assert_eq!(look(Followed { effects: &again, is_paused: true, ..still }), usual);
        assert_eq!(look(Followed { effects: &again, ..still }), usual);
    }

    #[test]
    fn it_comes_in_front_of_somebody_who_stands_behind_the_leader() {
        let (head, eye) = (Vec3::new(0.0, 0.0, 1.5), Vec3::new(0.0, -4.0, 2.0));
        assert_eq!(pass_by(head, eye, &[(Vec3::new(1.0, -4.0, 0.0), 0.5)]), eye, "beside it");
        assert_eq!(pass_by(head, eye, &[(Vec3::new(0.1, 0.0, 0.0), 0.5)]), eye, "in one with the leader");
        let near = pass_by(head, eye, &[(Vec3::new(0.0, -4.2, 0.0), 0.5), (Vec3::new(0.0, -3.5, 0.0), 0.5)]);
        assert!((near.y + 3.0).abs() < 0.01 && (1.7..1.8).contains(&near.z), "{near:?}");
    }

    #[test]
    fn it_tilts_only_so_far() {
        let mut camera = FreeCamera::default();
        let mut tilt = |tilt, mouse_tilt| {
            camera.turn(&Steering { tilt, mouse_tilt, ..Steering::default() }, 0.1);
            camera.tilt
        };
        assert_eq!([tilt(1.0, 0.0), tilt(-0.5, 0.0), tilt(0.0, 9.0), tilt(0.0, 50.0)], [5.0, 2.5, 11.5, 30.0]);
        assert_eq!(tilt(0.0, -90.0), -30.0);
    }

    #[test]
    fn keys_turn_it_the_same_way_at_every_frame_rate() {
        let turned = |frames: u32| {
            let mut camera = FreeCamera::default();
            let turn = Steering { turn: 0.5, ..Steering::default() };
            (0..frames).for_each(|_| camera.turn(&turn, 0.5 / frames as f32));
            let fast = camera.speed;
            (0..frames).for_each(|_| camera.turn(&Steering::default(), 1.0 / frames as f32));
            assert_eq!(camera.speed, 0.0, "it stands still");
            (camera.heading().to_degrees(), fast)
        };
        let (few, many) = (turned(5), turned(200));
        assert!((few.0 - many.0).abs() < 0.1 && (few.1 - many.1).abs() < 0.01, "{few:?} {many:?}");
        // Half a second is 1.25 times the time in which it gets closer by 63 %.
        assert!((few.1 - 71.35).abs() < 0.01, "{few:?}");
    }
}
