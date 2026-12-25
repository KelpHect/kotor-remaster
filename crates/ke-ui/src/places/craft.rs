use super::k2_workbench::turn_page;
use super::leaves;
use super::workbench::bench;
use crate::{Adjust, Answer, ItemState, Look, PadButton, Row, Screen, Sound, Ui, color, item};
use ke_frame::{Command, CraftView, ItemCommand, ItemView, ObjectId, RecipeView, ScrapPages, ScrapView, VisitView};

/// K2: where things are made of components or, in a lab, of chemicals, and broken up into them (K2 0x008d1020, 0x008d6b90).
#[derive(Debug)]
pub(super) struct Craft {
    station: Station,
    /// Whether the player breaks things up. At first he makes some.
    breaks: bool,
    /// Which of the pages with new things he is at, and which kind of old ones he sees, both by the place of their button.
    page: usize,
    kind: usize,
    /// What he is asked about.
    asked: Option<ItemCommand>,
}

/// The two of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Station {
    Workbench,
    Lab,
}

/// What differs between the stations.
struct Words {
    /// The buttons for the pages with new things, by the numbers of the pages.
    pages: &'static [&'static str],
    /// The buttons for the kinds of old ones, the first for all of them.
    kinds: &'static [&'static str],
    /// What the price of something new is called, and what one gets for an old thing.
    cost: u32,
    gain: u32,
    /// The party has too little for it.
    too_little: u32,
    /// Questions before the player spends or gets much. They name the number from which on they are asked.
    really_make: u32,
    really_break: u32,
}

const WORKBENCH: Words = Words {
    pages: &["BTN_CREATE_ARMOR", "BTN_CREATE_RANGED", "BTN_CREATE_MELEE", "BTN_CREATE_LIGHTSABER", "BTN_CREATE_MISC"],
    kinds: &["BTN_BREAK_ALL", "BTN_BREAK_WEAPONS", "BTN_BREAK_ARMOR", "BTN_BREAK_USEABLE", "BTN_BREAK_MISC"],
    cost: 48376,
    gain: 115_427,
    too_little: 116_297,
    really_make: 124_113,
    really_break: 124_115,
};
const LAB: Words = Words {
    pages: &["BTN_CREATE_HEALTH", "BTN_CREATE_STIMS", "BTN_CREATE_MINES", "BTN_CREATE_GRENADES"],
    kinds: &[],
    cost: 48434,
    gain: 115_432,
    too_little: 116_298,
    really_make: 124_114,
    really_break: 124_116,
};

/// The title, and what the button and the one for the other side say, while the player makes things and while he breaks
/// them up.
const MAKING: [u32; 3] = [111_574, 48379, 48373];
const BREAKING: [u32; 3] = [115_425, 48380, 48375];

/// "Skill required to create", and that the player's character has too little of it.
const SKILL_NEEDED: u32 = 115_429;
const TOO_LITTLE_SKILL: u32 = 116_292;
/// There are parts in it.
const HAS_PARTS: u32 = 124_119;

/// What the button says that leads back, and what it says when there is nothing to go back to.
const BACK: u32 = 219;
const CLOSE: u32 = 1582;

const NEW: &str = "LB_SHOPITEMS";
const OLD: &str = "LB_INVITEMS";
const ACCEPT: &str = "BTN_Accept";
const SWITCH: &str = "BTN_Examine";
const LEAVE: &str = "BTN_Cancel";
const SKILL: &str = "LBL_RELATEDSKILL";

/// What is only there while things are made, and what only while they are broken up.
const OF_NEW: [&str; 5] = [NEW, "LB_DESCRIPTION", SKILL, "LBL_BAR2", "LBL_BAR3"];
const OF_OLD: [&str; 2] = [OLD, "LB_DESCRIPTIONINV"];

impl Craft {
    /// A workbench begins with the page for everything that has none of its own, the last one.
    pub(super) fn at(station: Station) -> Self {
        let page = match station {
            Station::Workbench => WORKBENCH.pages.len() - 1,
            Station::Lab => 0,
        };
        Self { station, breaks: false, page, kind: 0, asked: None }
    }

    fn words(&self) -> &'static Words {
        match self.station {
            Station::Workbench => &WORKBENCH,
            Station::Lab => &LAB,
        }
    }

    /// What the game says about the station, and whether it is all that the player came for.
    fn view<'a>(&self, ui: &Ui<'a>) -> Option<(&'a CraftView, bool)> {
        if self.station == Station::Workbench {
            let bench = bench(ui)?;
            return Some((bench.craft.as_ref()?, bench.only_crafts));
        }
        if let Some(VisitView::Lab(craft)) = ui.game.visit.as_deref() { Some((craft, true)) } else { None }
    }

    /// Shows the buttons of the side at which the player is, and lets him turn its pages (K2 0x008d44c0, 0x008d4510).
    fn turn_pages(&mut self, ui: &mut Ui) {
        let Words { pages, kinds, .. } = self.words();
        let (shown, hidden) = if self.breaks { (kinds, pages) } else { (pages, kinds) };
        hidden.iter().for_each(|button| ui.hide(button));
        let page = if self.breaks { &mut self.kind } else { &mut self.page };
        for (number, button) in shown.iter().enumerate() {
            if ui.pressed(button) {
                *page = number;
            }
        }
        *page = turn_page(ui, *page, shown.len().max(1));
        if let Some(button) = shown.get(*page) {
            ui.mark(button);
        }
    }

    /// What can be made (K2 0x008d36d0, 0x008d3900, 0x008d50e0).
    fn show_new(&mut self, ui: &mut Ui, craft: &CraftView) {
        let recipes: Vec<&RecipeView> = craft.recipes.iter().filter(|it| it.page == self.page as i32).collect();
        let row = |recipe: &&RecipeView| {
            let state = if recipe.is_possible { ItemState::Usual } else { ItemState::Unfit };
            item::row(ui, &ItemView { count: 1, ..recipe.item.clone() }, state)
        };
        let rows: Vec<Row> = recipes.iter().map(row).collect();
        let mut pressed = ui.list(NEW, &rows);
        let chosen = ui.chosen(NEW);
        let recipe = chosen.and_then(|row| recipes.get(row));
        let [mut cost, mut stock, mut rank, mut text] = [const { String::new() }; 4];
        if let Some(recipe) = recipe {
            (cost, stock) = (recipe.cost.to_string(), recipe.item.count.to_string());
            let skill = self.skill(ui, recipe.skill);
            let own = ui.game.menu.people.first().and_then(|leader| leader.skills.get(usize::from(recipe.skill)));
            rank = format!("{skill} ({})", own.map_or(0, |own| own.rank + own.bonus));
            ui.color(SKILL, if recipe.is_possible { color::BLUE } else { color::REFUSED });
            let needed = ui.string(SKILL_NEEDED);
            text = format!("{needed}\n{skill} ({})\n{}", recipe.rank, item::text(ui, &recipe.item));
        }
        ui.text(SKILL, rank);
        self.describe(ui, craft, [cost, stock]);
        ui.description("LB_DESCRIPTION", text);
        if ui.pressed(ACCEPT) {
            pressed = chosen;
        }
        if let Some(recipe) = pressed.and_then(|row| recipes.get(row)) {
            self.make(ui, craft, recipe);
        }
    }

    /// What can be broken up (K2 0x008d2ff0, 0x008d8530).
    fn show_old(&mut self, ui: &mut Ui, craft: &CraftView) {
        let kind = self.kind;
        let is_shown = |pages: &ScrapPages| match kind {
            1 => pages.weapons,
            2 => pages.clothes,
            3 => pages.tools,
            4 => pages.rest,
            _ => true,
        };
        let items = &ui.game.menu.items;
        let find = |object: ObjectId| items.iter().find(|item| item.object == object);
        let scraps = craft.scraps.iter().filter(|scrap| is_shown(&scrap.pages));
        let scraps: Vec<(&ScrapView, &ItemView)> =
            scraps.filter_map(|scrap| Some((scrap, find(scrap.item)?))).collect();
        let rows: Vec<Row> = scraps.iter().map(|(_, item)| item::row(ui, item, ItemState::Usual)).collect();
        let mut pressed = ui.list(OLD, &rows);
        let chosen = ui.chosen(OLD);
        let (mut numbers, mut text) = ([const { String::new() }; 2], String::new());
        if let Some((scrap, item)) = chosen.and_then(|row| scraps.get(row)) {
            numbers = [scrap.gain, item.count].map(|number| number.to_string());
            text = item::text(ui, item);
        }
        self.describe(ui, craft, numbers);
        ui.description("LB_DESCRIPTIONINV", text);
        if ui.pressed(ACCEPT) {
            pressed = chosen;
        }
        if let Some((scrap, _)) = pressed.and_then(|row| scraps.get(row)) {
            self.break_up(ui, craft, scrap);
        }
    }

    fn skill(&self, ui: &mut Ui, skill: u8) -> String {
        let table = ui.table("skills");
        let name = table.and_then(|table| table.int(skill.into(), table.column("name")));
        name.map(|name| ui.string(name as u32).to_string()).unwrap_or_default()
    }

    /// What the chosen thing costs or gives, how many of it the party has, and how much there is to work with.
    fn describe(&self, ui: &mut Ui, craft: &CraftView, [price, count]: [String; 2]) {
        let words = self.words();
        let name = ui.string(if self.breaks { words.gain } else { words.cost });
        ui.text("LBL_COST", name);
        ui.text("LBL_COST_VALUE", price);
        ui.text("LBL_STOCK_VALUE", count);
        ui.text("LBL_CREDITS_VALUE", craft.stock.to_string());
    }

    /// Makes something, or asks first (K2 0x008d4ac0, 0x008d98f0).
    fn make(&mut self, ui: &mut Ui, craft: &CraftView, recipe: &RecipeView) {
        let words = self.words();
        let refusal = match () {
            () if !recipe.is_possible => TOO_LITTLE_SKILL,
            () if recipe.cost > craft.stock => words.too_little,
            () => {
                let question = (recipe.cost > craft.free_cost).then_some((words.really_make, craft.free_cost));
                return self.do_or_ask(ui, ItemCommand::Make(recipe.row), question);
            }
        };
        let text = ui.string(refusal);
        ui.tell(text);
    }

    /// Breaks something up, or asks first (K2 0x008d4680, 0x008d95e0).
    fn break_up(&mut self, ui: &mut Ui, craft: &CraftView, scrap: &ScrapView) {
        if scrap.has_parts {
            let text = ui.string(HAS_PARTS);
            return ui.tell(text);
        }
        let question = (scrap.gain > craft.free_gain).then_some((self.words().really_break, craft.free_gain));
        self.do_or_ask(ui, ItemCommand::BreakUp(scrap.item), question);
    }

    fn do_or_ask(&mut self, ui: &mut Ui, command: ItemCommand, question: Option<(u32, u32)>) {
        let Some((text, number)) = question else { return ui.command(Command::Item(command)) };
        self.asked = Some(command);
        let question = ui.phrase(text, &[&number.to_string()]);
        ui.ask(question);
    }
}

impl Screen for Craft {
    fn look(&self) -> Look {
        Look {
            layout: match self.station {
                Station::Workbench => "component",
                Station::Lab => "chemical",
            },
            first: NEW,
            fleeting: &[ACCEPT, SWITCH, LEAVE],
            backdrop: Some("back"),
            boxes: Some(color::BLUE_FRAME),
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        for list in [NEW, OLD] {
            layout.choose_by_click(list);
            layout.stay(list);
        }
        layout.rows_like("LB_DESCRIPTIONINV", "LB_DESCRIPTION");
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some((craft, is_alone)) = self.view(ui) else { return ui.close() };
        let has_switched = ui.pressed(SWITCH) || ui.pad_pressed(PadButton::X);
        if ui.pad_pressed(PadButton::X) {
            ui.play(Sound::CLICK);
        }
        self.breaks ^= has_switched;
        let list = if self.breaks { OLD } else { NEW };
        if ui.is_first || has_switched {
            ui.choose(list, 0);
            ui.activate(list);
        }
        // K2 0x008d65d0, 0x008d6850.
        let (texts, hidden): (_, &[&str]) = if self.breaks { (BREAKING, &OF_NEW) } else { (MAKING, &OF_OLD) };
        hidden.iter().for_each(|tag| ui.hide(tag));
        for (tag, text) in ["LBL_TITLE", ACCEPT, SWITCH].into_iter().zip(texts) {
            let text = ui.string(text);
            ui.text(tag, text);
        }
        let leave = ui.string(if is_alone { CLOSE } else { BACK });
        ui.text(LEAVE, leave);

        self.turn_pages(ui);
        if self.breaks {
            self.show_old(ui, craft);
        } else {
            self.show_new(ui, craft);
        }
        if let Some(answer) = ui.answer()
            && let Some(command) = self.asked.take()
            && answer == Answer::Yes
        {
            ui.command(Command::Item(command));
        }
        if leaves(ui, Some(LEAVE)) {
            if is_alone {
                ui.command(Command::Item(ItemCommand::Close));
            } else {
                ui.close();
            }
        }
    }
}
