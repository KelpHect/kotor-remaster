use ke_frame::{Command, Lesson};

use crate::message_box::Message;
use crate::{Adjust, Alignment, Both, Look, Screen, Ui};

/// What a lesson says, one page after the other (K1 0x006aa100, 0x006aa670).
#[derive(Debug)]
struct LessonBox {
    lesson: Lesson,
    page: usize,
    message: Option<Message>,
}

/// The columns of `tutorial.2da` with the texts of the pages. K2 has others for the version with a controller.
const PAGES: Both<[&str; 3]> =
    Both(["message0", "message1", "message2"], ["message_pc0", "message_pc1", "message_pc2"]);

/// What the button says when there is another page.
const GO_ON: u32 = 38623;

/// The text of a page, by its place in the table of all texts.
fn page(ui: &mut Ui, lesson: Lesson, page: usize) -> Option<u32> {
    let table = ui.table("tutorial")?;
    let text = table.int(lesson.0.into(), table.column(ui.of_game(PAGES).get(page)?))?;
    u32::try_from(text).ok()
}

impl Ui<'_> {
    /// Explains something in a box, if the player hasn't had this lesson yet and wants lessons. The game waits until the box
    /// has gone. Says whether it came (K1 0x0062f420, 0x0062f4a0).
    pub fn teach(&mut self, lesson: Lesson) -> bool {
        let had = self.game.playing.lessons.checked_shr(lesson.0.into()).is_none_or(|lessons| lessons & 1 == 1);
        // The game knows of a lesson only after its next step.
        let is_told = self.output.commands.contains(&Command::EndLesson(lesson));
        if had || is_told || !self.program.settings.feedback.tutorials || page(self, lesson, 0).is_none() {
            return false;
        }
        self.command(Command::EndLesson(lesson));
        self.open(LessonBox { lesson, page: 0, message: None });
        true
    }
}

impl Screen for LessonBox {
    fn look(&self) -> Look {
        Look { layout: "confirm", first: "BTN_OK", stops_game: true, ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.row_text("LB_MESSAGE", "fnt_d16x16", Alignment::TOP);
    }

    fn update(&mut self, ui: &mut Ui) {
        if self.message.is_none() {
            let Some(text) = page(ui, self.lesson, self.page) else { return ui.close() };
            let text = ui.string(text);
            let mut message = Message::new(ui.with_keys(&text));
            message.accept = page(ui, self.lesson, self.page + 1).map(|_| ui.string(GO_ON));
            let table = ui.table("tutorial");
            let icon = table.and_then(|table| Some(table.text(self.lesson.0.into(), table.column("icon"))?.into()));
            // The buttons of a controller aren't shown here (K2 0x00899630).
            message.icon = icon.filter(|icon: &String| !icon.starts_with("uibut_"));
            self.message = Some(message);
        }
        if let Some(message) = &mut self.message {
            message.show(ui);
        }
        if ui.goes_back("BTN_OK") || ui.accepts() {
            self.page += 1;
            self.message = None;
            // What comes next is there in the same frame.
            if page(ui, self.lesson, self.page).is_none() {
                ui.close();
            }
        }
    }
}
