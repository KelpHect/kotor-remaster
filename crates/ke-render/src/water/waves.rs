use ke_gpu::{
    ComputeDesc, Device, Format, Pipeline, Shader, Texture, TextureDesc, TextureUsage, ViewIndex, shader_data,
};
use ke_graph::{Extent, Frame, TextureId};
use ke_math::{Vec2, Vec4};

use super::spectrum::{Cascade, PERIOD, Spectrum};
use super::store::{Store, Stored};
use crate::RenderError;
use crate::shaders::water::{EVOLVE_CS, HALVE_CS, SURFACE_MAPS_CS, TRANSFORM_CS};

/// Makes the waves of an area on the graphics card: pictures that repeat, of how the surface moves and how steep it is.
///
/// They depend on the clock alone, never on the frames before.
#[derive(Debug)]
pub(super) struct Waves {
    device: Device,
    evolve: Pipeline,
    transform: Pipeline,
    surface_maps: Pipeline,
    halve: Pipeline,
    sea: Option<Sea>,
}

/// The waves of the area that was entered last.
#[derive(Debug)]
struct Sea {
    spectrum: Spectrum,
    cascades: &'static [Cascade],
    amplitudes: Stored,
    /// How the surface moved in the last two frames.
    moves: [Texture; 2],
    /// Counts the frames.
    turn: usize,
    /// See [`Cascade::lost_slopes`].
    lost_slopes: Vec<[f32; Cascade::LEVELS]>,
}

/// The waves of a frame, for the passes that draw the water.
#[derive(Clone, Copy, Debug)]
pub(super) struct WavePictures<'f> {
    /// X, Y and Z of the way that each point moves, in the axes of the square and in metres, and foam from 0 to 1.
    pub(super) moves: TextureId<'f>,
    /// The same in the last frame.
    pub(super) moves_before: TextureId<'f>,
    /// The slope along X and Y of the square, foam from 0 to 1, and the height.
    pub(super) slopes: TextureId<'f>,
}

shader_data! {
    /// `Cascade` in waves.hlsli.
    pub(super) struct CascadeRow {
        pub(super) axis: Vec2,
        pub(super) per_metre: f32,
        height: f32,
    }

    struct Evolve {
        amplitudes: ViewIndex,
        first: ViewIndex,
        second: ViewIndex,
        cascades: u32,
        clock: f32,
        period: f32,
        depth: f32,
        padding: u32,
        sizes: Vec4,
    }

    struct Transform { first: ViewIndex, second: ViewIndex, is_column: bool }

    struct SurfaceMaps {
        first: ViewIndex,
        second: ViewIndex,
        moves: ViewIndex,
        slopes: ViewIndex,
        speed_x: Vec4,
        speed_y: Vec4,
        life: Vec4,
    }

    struct Halve { sizes: [u32; 4], more_sizes: [u32; 3] }
}

const POINTS: u32 = Cascade::POINTS as u32;
const SQUARE: Extent = Extent::new(POINTS, POINTS);
const LEVELS: u16 = Cascade::LEVELS as u16;

impl Waves {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = |shader: &Shader| device.create_compute_pipeline(&ComputeDesc { name: shader.name, shader });
        Ok(Self {
            device: device.clone(),
            evolve: pipeline(&EVOLVE_CS)?,
            transform: pipeline(&TRANSFORM_CS)?,
            surface_maps: pipeline(&SURFACE_MAPS_CS)?,
            halve: pipeline(&HALVE_CS)?,
            sea: None,
        })
    }

    /// Takes the waves of another area, or other waves for the same one. Areas without open water get by with short waves,
    /// which cost half as much.
    pub(super) fn set(&mut self, store: &Store, spectrum: Spectrum, has_sea: bool) -> Result<(), RenderError> {
        let cascades: &[Cascade] = if has_sea { &Cascade::SEA } else { &Cascade::POND };
        if self.sea.as_ref().is_some_and(|sea| sea.spectrum == spectrum && sea.cascades == cascades) {
            return Ok(());
        }
        let numbers = cascades.iter().zip(1..).flat_map(|(cascade, seed)| cascade.amplitudes(&spectrum, seed));
        let numbers: Vec<[f32; 4]> = numbers.collect();
        let moves = || {
            self.device.create_texture(&TextureDesc {
                name: "water: how the surface moves",
                format: Format::Rgba16Float,
                width: POINTS,
                height: POINTS,
                layers: cascades.len() as u16,
                mips: LEVELS,
                usage: TextureUsage::SAMPLED | TextureUsage::STORAGE,
                ..Default::default()
            })
        };
        self.sea = Some(Sea {
            spectrum,
            cascades,
            amplitudes: store.picture("water: amplitudes", Format::Rgba32Float, [Cascade::POINTS; 2], &numbers)?,
            moves: [moves()?, moves()?],
            turn: 0,
            lost_slopes: cascades.iter().map(|cascade| cascade.lost_slopes(&spectrum)).collect(),
        });
        Ok(())
    }

    /// The squares of the area, for shaders. Those it doesn't have are empty.
    pub(super) fn cascades(&self) -> [CascadeRow; 4] {
        let cascades = self.sea.as_ref().map_or(&[][..], |sea| sea.cascades);
        std::array::from_fn(|index| match cascades.get(index) {
            Some(cascade) => CascadeRow { axis: cascade.axis(), per_metre: 1.0 / cascade.size, height: 0.0 },
            None => CascadeRow { axis: Vec2::X, per_metre: 0.0, height: 0.0 },
        })
    }

    /// Adds the passes that make the waves of the moment `seconds`. `None` before [`set`](Self::set).
    pub(super) fn add<'f>(&mut self, frame: &mut Frame<'f>, store: &Store, seconds: f64) -> Option<WavePictures<'f>> {
        let sea = self.sea.as_mut()?;
        let count = sea.cascades.len() as u32;
        let shape = |mips| ke_graph::Shape { size: SQUARE, mips, layers: count as u16, cube: false };
        let every = |side: u32| [POINTS / side, POINTS / side, count];
        let numbers = |of: &dyn Fn(&Cascade) -> f32| {
            Vec4::from_array(std::array::from_fn(|index| sea.cascades.get(index).map_or(0.0, of)))
        };

        let amplitudes = store.send(frame, "water: amplitudes", &mut sea.amplitudes);
        let first = frame.texture("water: movement and height", Format::Rgba32Float, shape(1));
        let second = frame.texture("water: slopes", Format::Rgba32Float, shape(1));
        let mut pass = frame.pass("water: waves of now");
        pass.prefer_compute_queue();
        let push = Evolve {
            amplitudes: pass.read(amplitudes),
            first: pass.write(first),
            second: pass.write(second),
            cascades: count,
            clock: (seconds / f64::from(PERIOD)).rem_euclid(1.0) as f32,
            period: PERIOD,
            depth: sea.spectrum.depth,
            padding: 0,
            sizes: numbers(&|cascade| cascade.size),
        };
        pass.dispatch(&self.evolve, &push, every(8));

        for (name, is_column) in [("water: along the rows", false), ("water: along the columns", true)] {
            let mut pass = frame.pass(name);
            pass.prefer_compute_queue();
            let push = Transform { first: pass.modify(first), second: pass.modify(second), is_column };
            pass.dispatch(&self.transform, &push, [POINTS, count, 1]);
        }

        let [now, before] = [sea.turn % 2, (sea.turn + 1) % 2];
        let moves = frame.import_texture("water: how the surface moves", &sea.moves[now]);
        let is_first = !sea.moves[before].rest().filled;
        let moves_before =
            if is_first { moves } else { frame.import_texture("water: how it moved", &sea.moves[before]) };
        let slopes = frame.texture("water: slopes and foam", Format::Rgba16Float, shape(LEVELS));
        sea.turn += 1;
        let mut pass = frame.pass("water: surface");
        pass.prefer_compute_queue();
        let speed = |axis: usize| numbers(&|cascade| cascade.speed(&sea.spectrum)[axis]);
        let push = SurfaceMaps {
            first: pass.modify(first),
            second: pass.modify(second),
            moves: pass.write(moves),
            slopes: pass.write(slopes),
            speed_x: speed(0),
            speed_y: speed(1),
            life: numbers(&Cascade::foam_life),
        };
        pass.dispatch(&self.surface_maps, &push, every(8));
        for texture in [moves, slopes] {
            let mut pass = frame.pass("water: smaller sizes");
            pass.prefer_compute_queue();
            let _ = pass.modify(texture);
            let [a, b, c, d, more_sizes @ ..] =
                std::array::from_fn::<u32, 7, _>(|mip| pass.mip(texture, mip as u16).raw());
            pass.dispatch(&self.halve, &Halve { sizes: [a, b, c, d], more_sizes }, every(64));
        }
        Some(WavePictures { moves, moves_before, slopes })
    }

    /// The mean square of the slopes that each size of each square no longer shows.
    pub(super) fn lost_slopes(&self) -> &[[f32; Cascade::LEVELS]] {
        self.sea.as_ref().map_or(&[], |sea| &sea.lost_slopes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::water::testing::{Bench, Layers};
    use crate::water::{Swell, Wind};

    fn sea() -> Spectrum {
        let wind = Wind { speed: 6.0, direction: 25.0, fetch: 200.0 };
        Spectrum { wind, swell: Some(Swell { height: 0.5, length: 60.0, direction: 60.0 }), depth: 50.0 }
    }

    /// The waves of [`sea`], ready to be made.
    fn waves(bench: &Bench) -> (Store, Waves) {
        let store = Store::new(&bench.device).expect("the driver takes the shader");
        let mut waves = Waves::new(&bench.device).expect("the driver takes the shaders");
        waves.set(&store, sea(), true).expect("memory is left");
        (store, waves)
    }

    /// How the surface moves at a moment, and its slopes.
    fn at(bench: &mut Bench, store: &Store, waves: &mut Waves, seconds: f64) -> [Layers; 2] {
        bench.look(|frame| {
            let pictures = waves.add(frame, store, seconds).expect("waves were set");
            [pictures.moves, pictures.slopes]
        })
    }

    /// The height and the slopes at a point, as the sum of all waves.
    fn by_hand(
        cascade: &Cascade,
        amplitudes: &[[f32; 4]],
        spectrum: &Spectrum,
        seconds: f64,
        point: [usize; 2],
    ) -> [f64; 3] {
        let points = Cascade::POINTS;
        let mut sum = [0.0; 3];
        for (index, [a, b, ..]) in amplitudes.iter().enumerate() {
            if *a == 0.0 && *b == 0.0 {
                continue;
            }
            let signed = |i: usize| if i < points / 2 { i as f64 } else { i as f64 - points as f64 };
            let step = std::f64::consts::TAU / f64::from(cascade.size);
            let k = [signed(index % points) * step, signed(index / points) * step];
            let period = f64::from(PERIOD);
            let turns = (spectrum.frequency(k[0].hypot(k[1])) * period / std::f64::consts::TAU).round();
            let metres = f64::from(cascade.size) / points as f64;
            let phase = (k[0] * point[0] as f64 + k[1] * point[1] as f64) * metres
                - turns * (seconds / period).fract() * std::f64::consts::TAU;
            // The wave and its mirror image together are twice the real part.
            let (sin, cos) = phase.sin_cos();
            sum[0] += 2.0 * (f64::from(*a) * cos - f64::from(*b) * sin);
            let slope = -2.0 * (f64::from(*a) * sin + f64::from(*b) * cos);
            sum[1] += slope * k[0];
            sum[2] += slope * k[1];
        }
        sum
    }

    #[test]
    fn the_card_makes_the_waves_of_the_spectrum() {
        let mut bench = Bench::new();
        let (store, mut waves) = waves(&bench);
        let seconds = 37.25;
        let [moves, slopes] = at(&mut bench, &store, &mut waves, seconds);
        for (number, cascade) in Cascade::SEA.iter().enumerate() {
            let amplitudes = cascade.amplitudes(&sea(), number as u32 + 1);
            let (moves, slopes) = (&moves[number], &slopes[number]);
            let deviation =
                (moves.iter().map(|move_| f64::from(move_[2]).powi(2)).sum::<f64>() / moves.len() as f64).sqrt();
            for point in [[0, 0], [17, 3], [200, 131], [255, 255]] {
                let [height, slope_x, _] = by_hand(cascade, &amplitudes, &sea(), seconds, point);
                let there = point[1] * Cascade::POINTS + point[0];
                let error = (f64::from(moves[there][2]) - height).abs();
                assert!(
                    error < 0.01 * deviation,
                    "cascade {number} at {point:?}: {} instead of {height}",
                    moves[there][2]
                );
                let same_way = f64::from(slopes[there][0]) * slope_x > 0.0 || slope_x.abs() < 0.02;
                assert!(same_way, "cascade {number} at {point:?}: slope {} instead of {slope_x}", slopes[there][0]);
            }
            // The mean square of the heights is the energy that the spectrum has given to these waves.
            let energy: f64 = amplitudes.iter().flatten().map(|part| f64::from(*part).powi(2)).sum();
            assert!((deviation * deviation / energy - 1.0).abs() < 0.2, "cascade {number}: {deviation} from {energy}");
        }
        bench.assert_clean();
    }

    /// How alike the sea is to itself `apart` metres away: 1 the same, 0 unrelated.
    fn likeness(heights: &[Vec<[f32; 4]>], apart: Vec2) -> f64 {
        let at = |place: Vec2| -> f64 {
            let of_one = |(cascade, heights): (&Cascade, &Vec<[f32; 4]>)| {
                let axis = cascade.axis();
                let points = Cascade::POINTS as f32;
                let along = |way: Vec2| {
                    (place.dot(way) / cascade.size * points).round().rem_euclid(points) as usize % Cascade::POINTS
                };
                f64::from(heights[along(axis.perp()) * Cascade::POINTS + along(axis)][2])
            };
            Cascade::SEA.iter().zip(heights).map(of_one).sum()
        };
        let places = (0..1000).map(|i| Vec2::new((i % 32) as f32 * 14.31, (i / 32) as f32 * 14.77));
        let (mut product, mut squares) = (0.0, 0.0);
        for place in places {
            let (here, there) = (at(place), at(place + apart));
            product += here * there;
            squares += 0.5 * (here * here + there * there);
        }
        product / squares
    }

    #[test]
    fn the_sea_depends_on_the_clock_alone_and_does_not_repeat_within_600_metres() {
        let mut bench = Bench::new();
        let (store, mut waves) = waves(&bench);
        let mut heights = |seconds: f64| at(&mut bench, &store, &mut waves, seconds)[0].clone();
        let now = heights(100.0);
        assert!(heights(101.5) != now, "it moves");
        assert!(heights(100.0) == now, "and whatever was drawn in between, the same moment looks the same");
        assert!(heights(100.0 + f64::from(PERIOD)) == now, "also after hours");

        assert!((likeness(&now, Vec2::ZERO) - 1.0).abs() < 1e-9);
        let mut most = (0.0, Vec2::ZERO);
        for direction in 0..18 {
            for step in 0..54 {
                let apart = Vec2::from_angle(direction as f32 * 0.1745) * (60.0 + step as f32 * 10.0);
                let likeness = likeness(&now, apart);
                if likeness > most.0 {
                    most = (likeness, apart);
                }
            }
        }
        assert!(most.0 < 0.5, "the sea looks the same {:?} away: {}", most.1, most.0);
        bench.assert_clean();
    }
}
