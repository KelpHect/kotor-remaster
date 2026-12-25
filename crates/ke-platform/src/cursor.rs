use std::ffi::c_void;
use std::sync::Arc;

use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HBITMAP, HGDIOBJ};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HCURSOR, HICON, ICONINFO};

use crate::Result;
use crate::error::Context;

/// What the pointer of the mouse looks like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorImage {
    /// Width and height in pixels of the display.
    pub size: [u32; 2],
    /// The pixel that points.
    pub tip: [u32; 2],
    /// Red, green, blue and alpha of every pixel, in rows from the top.
    pub pixels: Vec<[u8; 4]>,
}

/// A picture for the pointer, ready for [`WindowHandle::set_cursor`](crate::WindowHandle::set_cursor). Clones share it.
#[derive(Clone, Debug)]
pub struct Cursor(Arc<Icon>);

#[derive(Debug)]
struct Icon(HICON);

// SAFETY: an icon belongs to the program, not to a thread. Every thread may show it and give it back.
unsafe impl Send for Icon {}
// SAFETY: as above.
unsafe impl Sync for Icon {}

/// A bitmap that is deleted at the end.
struct Bitmap(HBITMAP);

impl Cursor {
    /// Hands a picture to Windows.
    ///
    /// # Errors
    ///
    /// Fails when Windows has no room for more pictures.
    ///
    /// # Panics
    ///
    /// Panics when there are not as many pixels as the size says.
    pub fn new(image: &CursorImage) -> Result<Self> {
        let [width, height] = image.size;
        assert_eq!(image.pixels.len(), (width * height) as usize, "a picture of {width} x {height}");
        let pixels: Vec<u32> = image
            .pixels
            .iter()
            .map(|[red, green, blue, alpha]| u32::from_le_bytes([*blue, *green, *red, *alpha]))
            .collect();
        let bitmap = |bits, content: Option<*const c_void>| {
            // SAFETY: the content has as many pixels as the size says, of 32 bits each and without gaps between the rows.
            Bitmap(unsafe { CreateBitmap(width as i32, height as i32, 1, bits, content) })
        };
        let color = bitmap(32, Some(pixels.as_ptr().cast()));
        // A mask has to be there. Windows doesn't look at it when the colours have an alpha.
        let mask = bitmap(1, None);
        let icon = ICONINFO {
            fIcon: false.into(),
            xHotspot: image.tip[0],
            yHotspot: image.tip[1],
            hbmMask: mask.0,
            hbmColor: color.0,
        };
        // SAFETY: both bitmaps live until after the call, which copies them.
        let icon = unsafe { CreateIconIndirect(&icon) }.during("CreateIconIndirect")?;
        Ok(Self(Arc::new(Icon(icon))))
    }

    pub(crate) fn raw(&self) -> HCURSOR {
        HCURSOR(self.0.0.0)
    }

    /// For the way through a message. The pointer has to come back through [`from_message`](Self::from_message) once.
    pub(crate) fn into_message(self) -> *const () {
        Arc::into_raw(self.0).cast()
    }

    /// # Safety
    ///
    /// `pointer` comes from [`into_message`](Self::into_message) and is used here for the first time.
    pub(crate) unsafe fn from_message(pointer: *const ()) -> Self {
        // SAFETY: the caller promises it.
        Self(unsafe { Arc::from_raw(pointer.cast()) })
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the bitmap is ours, and nothing uses it any more.
        let _ = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: the icon is ours. A window that shows it holds a clone.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::GetIconInfo;

    use super::*;

    #[test]
    fn a_picture_becomes_a_cursor_with_its_tip() {
        let image = CursorImage { size: [32, 16], tip: [3, 5], pixels: vec![[255, 128, 0, 200]; 32 * 16] };
        let cursor = Cursor::new(&image).expect("room for a picture");
        let mut info = ICONINFO::default();
        // SAFETY: the cursor is alive and `info` valid for the call.
        unsafe { GetIconInfo(cursor.0.0, &mut info) }.expect("what is known about it");
        // Both are copies that belong to us.
        let _copies = [Bitmap(info.hbmMask), Bitmap(info.hbmColor)];
        assert_eq!((info.xHotspot, info.yHotspot, info.fIcon.as_bool()), (3, 5, false));
        assert!(!info.hbmColor.is_invalid(), "it has colours");
        // SAFETY: this is the pointer that was just made, and it comes back once.
        let back = unsafe { Cursor::from_message(cursor.clone().into_message()) };
        assert_eq!(back.raw(), cursor.raw());
        assert_eq!(Arc::strong_count(&cursor.0), 2);
    }
}
