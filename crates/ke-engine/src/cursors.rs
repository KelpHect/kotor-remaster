use std::collections::HashMap;

use ke_formats::texture::Texture;
use ke_formats::{ResRef, Resources};
use ke_platform::{Cursor, CursorImage, Pointer, WindowHandle};

/// The pictures of the pointer in the open game, by their names.
#[derive(Debug, Default)]
pub struct Cursors(HashMap<&'static str, Cursor>);

/// Every look that the pointer can have.
const LOOKS: [ke_ui::Cursor; 10] = [
    ke_ui::Cursor::Arrow,
    ke_ui::Cursor::Select,
    ke_ui::Cursor::Talk,
    ke_ui::Cursor::Attack,
    ke_ui::Cursor::Open,
    ke_ui::Cursor::Use,
    ke_ui::Cursor::Bash,
    ke_ui::Cursor::DisableMine,
    ke_ui::Cursor::RecoverMine,
    ke_ui::Cursor::Refused,
];

/// How the pointer looks now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub cursor: ke_ui::Cursor,
    /// The main button of the mouse is down.
    pub is_pressed: bool,
    /// The mouse turns the camera, and the pointer stays where it is.
    pub is_looking: bool,
}

impl Cursors {
    /// Reads the pictures. Where one is missing the pointer keeps its look.
    pub fn read(resources: &Resources) -> Self {
        let names = LOOKS.into_iter().filter_map(ke_ui::Cursor::pictures).flatten();
        let read = |name: &'static str| match read(resources, name) {
            Ok(cursor) => Some((name, cursor)),
            Err(problem) => {
                ke_log::warn!("the pointer {name}: {problem}");
                None
            }
        };
        Self(names.filter_map(read).collect())
    }

    /// Gives the pointer of a window another look.
    pub fn show(&self, window: WindowHandle, look: Look) {
        let pictures = look.cursor.pictures();
        window.set_pointer(match pictures {
            _ if look.is_looking => Pointer::Held,
            Some(_) => Pointer::Free,
            None => Pointer::Hidden,
        });
        if let Some(cursor) = pictures.and_then(|names| self.0.get(names[usize::from(look.is_pressed)])) {
            window.set_cursor(cursor);
        }
    }
}

fn read(resources: &Resources, name: &str) -> Result<Cursor, String> {
    let file = ResRef::new(name).and_then(|name| resources.find_texture(name)).ok_or("there is none")?;
    let bytes = file.read().map_err(|error| error.to_string())?;
    let texture = Texture::read(file.id().kind, &bytes).map_err(|error| error.to_string())?;
    // The first row of a texture is the lowest one of the picture.
    let rows = texture.decode(0, 0);
    let pixels = rows.chunks(texture.width as usize).rev().flatten().copied().collect();
    let image = CursorImage { size: [texture.width, texture.height], tip: [0, 0], pixels };
    Cursor::new(&image).map_err(|error| error.to_string())
}
