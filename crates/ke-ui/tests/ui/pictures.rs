//! Paints screens for a person to look at.

use std::env;
use std::path::PathBuf;

use ke_frame::ProgramView;
use ke_ui::front::MainMenu;
use ke_ui::{Input, Interface, Screen};

use crate::painter::{Picture, paint};
use crate::shipped::Shipped;

/// Shows a screen after some inputs and writes the picture into the folder in `KE_UI_PICTURES`.
fn picture(name: &str, screen: impl Screen + 'static, size: [u32; 2], inputs: &[Input]) {
    let folder = env::var_os("KE_UI_PICTURES").map(PathBuf::from).expect("KE_UI_PICTURES names a folder");
    let shipped = Shipped::k1();
    let mut interface = Interface::new(shipped.clone());
    interface.open(screen);
    let (list, _) = interface.frame(&ProgramView::default(), inputs, 0.0, size);
    let pictures = shipped.pictures.borrow();
    let mut target = Picture::new(size, [0, 0, 0, 255]);
    paint(&mut target, &list, |id| &pictures[id.0 as usize]);
    target.save(&folder.join(format!("{name}-{}x{}.png", size[0], size[1]))).expect("a writable folder");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn main_menu() {
    for size in [[800, 600], [1024, 768], [1920, 1080], [2560, 1440]] {
        picture("main-menu", MainMenu, size, &[]);
    }
}
