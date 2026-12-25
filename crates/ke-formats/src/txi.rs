use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;

use crate::{CodePage, ResRef, scan};

/// How a texture is used, from its TXI file or from the text at the end of its TPC file.
///
/// Every line is a name and a value. The defaults are those of the original (K1 0x00423150, 0x0047b290); it skips names it
/// doesn't know, and so does this.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Txi {
    /// How it is mixed with what is behind it.
    pub blending: Blending,
    /// Drawn on top of another surface.
    pub decal: bool,
    /// Six pictures below each other, the sides of a cube.
    pub cube: bool,
    /// Has smaller versions for the distance.
    pub mipmap: bool,
    /// Smooth between its pixels.
    pub filter: bool,
    /// Whether it ends at its edge instead of repeating, sideways and upwards.
    pub clamp: [bool; 2],
    /// The mean of its alpha, when the file says it.
    pub alpha_mean: Option<f32>,
    /// How opaque a surface with an environment map is.
    pub water_alpha: f32,
    /// The picture of the surroundings, shown where alpha is low. The name `default` means the area's.
    pub environment: Option<ResRef>,
    /// The same for a surface with a bump map.
    pub bumpy_shiny: Option<ResRef>,
    /// The bump map that goes with it.
    pub bump_map: Option<ResRef>,
    /// Is a bump map itself.
    pub is_bump_map: bool,
    /// How steep a bump map made from heights gets.
    pub bump_scale: f32,
    /// The bump map changes the diffuse light.
    pub diffuse_bump: bool,
    /// The bump map changes the highlights.
    pub specular_bump: bool,
    /// The colour of the highlights of a bump map.
    pub specular_color: Vec3,
    /// How many frames of an animation lie beside and below each other.
    pub frames: [i32; 2],
    /// The size of a texture that is computed.
    pub default_size: [i32; 2],
    /// How it changes with time.
    pub procedure: Option<Procedure>,
    /// The letters of a font.
    pub font: Option<Font>,
}

/// How a surface is mixed with what is behind it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum Blending {
    /// By its alpha.
    #[default]
    Alpha,
    /// Added to it.
    Additive,
    /// Not at all: there are holes where alpha is low.
    PunchThrough,
}

/// How a texture changes with time (K1 0x00462b00, defaults 0x00462a70).
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Procedure {
    /// What happens.
    pub kind: ProcedureKind,
    /// Whether the waves push the pixels of the texture's own picture about. Otherwise they are what it shows.
    pub distort: i32,
    /// Whether they push them in a circle, and not along the diagonal.
    pub distort_angle: i32,
    /// How many pixels far.
    pub distortion: f32,
    /// How fast it goes.
    pub speed: f32,
    /// One factor per layer.
    pub channel_scale: Vec<f32>,
    /// One speed per layer.
    pub channel_translate: Vec<f32>,
}

/// What a texture that changes with time does.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub enum ProcedureKind {
    /// Shows its frames in turn.
    Cycle {
        /// Frames per second.
        fps: f32,
    },
    /// Shows its frames in a random order.
    Random,
    /// Computed waves on a grid.
    Water {
        /// Columns of the grid.
        width: i32,
        /// Rows of the grid.
        height: i32,
    },
    /// Computed plasma on a grid.
    Arturo {
        /// Columns of the grid.
        width: i32,
        /// Rows of the grid.
        height: i32,
    },
    /// Rings that the original bends the whole picture with.
    RingDistortion,
    /// Of the program, but no texture has it: `life`, `perlin` and `wave`.
    Other,
}

/// Where the letters of a font are (K1 0x00422210).
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Font {
    /// The height of a letter.
    pub height: f32,
    /// How far below the top letters stand.
    pub baseline: f32,
    /// The width of the texture in the same unit.
    pub texture_width: f32,
    /// The space to the right of a letter.
    pub spacing_right: f32,
    /// The space below a line.
    pub spacing_bottom: f32,
    /// The upper left corner of every letter in the texture, by its byte in the game's code page.
    pub upper_left: Vec<Vec2>,
    /// The lower right corners.
    pub lower_right: Vec<Vec2>,
}

impl Default for Txi {
    fn default() -> Self {
        Self {
            blending: Blending::Alpha,
            decal: false,
            cube: false,
            mipmap: true,
            filter: true,
            clamp: [false; 2],
            alpha_mean: None,
            water_alpha: 1.0,
            environment: None,
            bumpy_shiny: None,
            bump_map: None,
            is_bump_map: false,
            bump_scale: 1.0,
            diffuse_bump: true,
            specular_bump: true,
            specular_color: Vec3::ONE,
            frames: [1; 2],
            default_size: [2; 2],
            procedure: None,
            font: None,
        }
    }
}

impl Txi {
    /// Reads the text. What isn't understood is left out, so there are no errors.
    pub fn read(bytes: &[u8]) -> Self {
        let text = CodePage::Western.decode(bytes);
        let mut lines = text.lines().map(str::trim_ascii_start);
        let mut txi = Self::default();
        while let Some(line) = lines.next() {
            let (name, value) = line.split_once(|letter: char| letter.is_ascii_whitespace()).unwrap_or((line, ""));
            txi.set(&name.to_ascii_lowercase(), value.trim_ascii_start(), &mut lines);
        }
        txi
    }

    fn set<'a>(&mut self, name: &str, value: &str, lines: &mut impl Iterator<Item = &'a str>) {
        match name {
            "blending" => match first_word(value) {
                "additive" => self.blending = Blending::Additive,
                "punchthrough" => self.blending = Blending::PunchThrough,
                _ => {}
            },
            "decal" => set_flag(&mut self.decal, value),
            "cube" => set_flag(&mut self.cube, value),
            "mipmap" => set_flag(&mut self.mipmap, value),
            "filter" => set_flag(&mut self.filter, value),
            "clamp" => self.clamp = [1, 2].map(|bit| scan::int(value) & bit != 0),
            "alphamean" => self.alpha_mean = Some(scan::float(value)),
            "wateralpha" => self.water_alpha = scan::float(value),
            "envmaptexture" => self.environment = ResRef::new(first_word(value)),
            "bumpyshinytexture" => self.bumpy_shiny = ResRef::new(first_word(value)),
            "bumpmaptexture" => self.bump_map = ResRef::new(first_word(value)),
            "isbumpmap" => self.is_bump_map = int(value) != 0,
            "bumpmapscaling" => self.bump_scale = scan::float(value),
            "isdiffusebumpmap" => set_flag(&mut self.diffuse_bump, value),
            "isspecularbumpmap" => set_flag(&mut self.specular_bump, value),
            "specularcolor" => {
                self.specular_color = Vec3::from_array(scan::floats(&mut value.split_ascii_whitespace()));
            }
            "numx" => self.frames[0] = scan::int(value),
            "numy" => self.frames[1] = scan::int(value),
            "defaultwidth" => self.default_size[0] = scan::int(value),
            "defaultheight" => self.default_size[1] = scan::int(value),
            "proceduretype" => {
                if let Some(kind) = ProcedureKind::new(first_word(value)) {
                    self.procedure = Some(Procedure::new(kind));
                }
            }
            "fontheight" => self.font().height = scan::float(value),
            "baselineheight" => self.font().baseline = scan::float(value),
            "texturewidth" => self.font().texture_width = scan::float(value),
            "spacingr" => self.font().spacing_right = scan::float(value),
            "spacingb" => self.font().spacing_bottom = scan::float(value),
            "upperleftcoords" => self.font().upper_left = list(value, lines, corner),
            "lowerrightcoords" => self.font().lower_right = list(value, lines, corner),
            // Lines about a procedure count only below the one that names it.
            _ => {
                if let Some(procedure) = &mut self.procedure {
                    procedure.set(name, value, lines);
                }
            }
        }
    }

    fn font(&mut self) -> &mut Font {
        self.font.get_or_insert_default()
    }
}

impl ProcedureKind {
    fn new(name: &str) -> Option<Self> {
        Some(match name {
            "cycle" => Self::Cycle { fps: 1.0 },
            "random" => Self::Random,
            "water" => Self::Water { width: 31, height: 31 },
            "arturo" => Self::Arturo { width: 15, height: 15 },
            "ringtexdistort" => Self::RingDistortion,
            "life" | "perlin" | "wave" => Self::Other,
            _ => return None,
        })
    }
}

impl Procedure {
    fn new(kind: ProcedureKind) -> Self {
        Self {
            kind,
            distort: 0,
            distort_angle: 1,
            distortion: 5.0,
            speed: 1.0,
            channel_scale: Vec::new(),
            channel_translate: Vec::new(),
        }
    }

    fn set<'a>(&mut self, name: &str, value: &str, lines: &mut impl Iterator<Item = &'a str>) {
        match (name, &mut self.kind) {
            ("distort", _) => self.distort = int(value),
            ("distortangle", _) => self.distort_angle = int(value),
            ("distortionamplitude", _) => self.distortion = scan::float(value),
            ("speed", _) => self.speed = scan::float(value),
            ("channelscale", _) => self.channel_scale = list(value, lines, scan::float),
            ("channeltranslate", _) => self.channel_translate = list(value, lines, scan::float),
            ("fps", ProcedureKind::Cycle { fps }) => *fps = scan::float(value),
            ("waterwidth", ProcedureKind::Water { width, .. }) => *width = int(value),
            ("waterheight", ProcedureKind::Water { height, .. }) => *height = int(value),
            ("arturowidth", ProcedureKind::Arturo { width, .. }) => *width = int(value),
            ("arturoheight", ProcedureKind::Arturo { height, .. }) => *height = int(value),
            _ => {}
        }
    }
}

fn first_word(value: &str) -> &str {
    value.split_ascii_whitespace().next().unwrap_or_default()
}

/// Anything but these four words leaves the flag as it is (K1 0x00463680).
fn set_flag(flag: &mut bool, value: &str) {
    match first_word(value).to_ascii_lowercase().as_str() {
        "1" | "true" => *flag = true,
        "0" | "false" => *flag = false,
        _ => {}
    }
}

/// K1 0x004635e0.
fn int(value: &str) -> i32 {
    if first_word(value).eq_ignore_ascii_case("true") { 1 } else { scan::int(value) }
}

fn corner(line: &str) -> Vec2 {
    Vec2::from_array(scan::floats(&mut line.split_ascii_whitespace()))
}

/// The lines after `name count`, or after `name` up to `endlist` (K1 0x004628c0).
fn list<'a, T>(count: &str, lines: &mut impl Iterator<Item = &'a str>, item: fn(&str) -> T) -> Vec<T> {
    if first_word(count).starts_with(|letter: char| letter.is_ascii_digit()) {
        lines.take(scan::int(count).max(0) as usize).map(item).collect()
    } else {
        lines.take_while(|line| !line.starts_with("endlist")).map(item).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::damage;

    #[test]
    fn a_surface() {
        let txi = Txi::read(
            b"mipmap 0\r\n  EnvMapTexture CM_Bright\r\nblending additive\r\ndecal TRUE\r\nspecularcolor .5 .25 1\r\n\
              wateralpha 0.4\r\nunknown 3\r\ncube maybe\r\nisbumpmap 1",
        );
        assert_eq!(txi.environment, ResRef::new("cm_bright"));
        assert_eq!((txi.mipmap, txi.filter, txi.decal, txi.cube, txi.is_bump_map), (false, true, true, false, true));
        assert_eq!((txi.blending, txi.water_alpha), (Blending::Additive, 0.4));
        assert_eq!(txi.specular_color, Vec3::new(0.5, 0.25, 1.0));
        assert_eq!(Txi::read(b""), Txi::default());
        assert_eq!(Txi::read(b"blending Additive").blending, Blending::Alpha, "the original compares the case here");
    }

    #[test]
    fn a_procedure() {
        let txi = Txi::read(
            b"fps 5\nproceduretype cycle\nnumx 4\nnumy 2\nfps 16\nwaterwidth 7\nchannelscale 2\n0.5\n1.5\nspeed 3",
        );
        let procedure = txi.procedure.expect("the file names one");
        assert_eq!((procedure.kind, txi.frames), (ProcedureKind::Cycle { fps: 16.0 }, [4, 2]));
        assert_eq!((procedure.channel_scale.as_slice(), procedure.speed), (&[0.5, 1.5][..], 3.0));
        assert_eq!((procedure.distort_angle, procedure.distortion), (1, 5.0), "the defaults");
        assert_eq!(
            Txi::read(b"proceduretype water").procedure.map(|p| p.kind),
            Some(ProcedureKind::Water { width: 31, height: 31 })
        );
    }

    #[test]
    fn a_font() {
        let text = b"numchars 2\nfontheight 0.16\nbaselineheight 0.14\ntexturewidth 2.56\nspacingR 0.02\nspacingB 0\n\
                     upperleftcoords 2\n0.0 0.5 0\n0.1 0.5 0\nlowerrightcoords\n0.1 0.4 0\n0.2 0.4 0\nendlist\ncube 1";
        let txi = Txi::read(text);
        let font = txi.font.expect("the file has one");
        assert_eq!((font.height, font.baseline, font.texture_width, font.spacing_right), (0.16, 0.14, 2.56, 0.02));
        assert_eq!(font.upper_left, [Vec2::new(0.0, 0.5), Vec2::new(0.1, 0.5)]);
        assert_eq!(font.lower_right, [Vec2::new(0.1, 0.4), Vec2::new(0.2, 0.4)], "a list without a count");
        assert!(txi.cube, "the lines after a list");
    }

    #[test]
    fn survives_damage() {
        let text = b"proceduretype water\nchannelscale 2\n1\n2\nenvmaptexture CM_Bright\nupperleftcoords 3\n0 1 0\n1 1 0\n2 1 0\nclamp 3";
        damage(text, |bytes| {
            let txi = Txi::read(bytes);
            let lists = txi.procedure.map_or(0, |procedure| procedure.channel_scale.len());
            Some(1 + 4 * lists + 8 * txi.font.map_or(0, |font| font.upper_left.len()))
        });
    }
}
