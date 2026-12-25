use ke_frame::{Command, InterfaceView, ItemCommand, ItemView, ObjectId, StoreView, VisitView};

use super::leaves;
use crate::{Adjust, Answer, ItemState, Look, PadButton, Row, Screen, Sound, Ui, item};

/// A shop (K1 0x006c1c00).
#[derive(Debug, Default)]
pub struct Store {
    /// Which shop it is.
    object: ObjectId,
    /// Whether the player sells. At first he buys.
    sells: bool,
    /// What the player is asked about.
    asked: Option<ObjectId>,
}

/// Something that can be bought or sold.
struct Ware<'a> {
    item: &'a ItemView,
    /// What one of it costs, or what the shop pays for it.
    price: u32,
    /// Whether there is always more of it.
    is_endless: bool,
}

/// What the headline and the button say, what the button for the other side says, and what the price is called.
const BUYING: [u32; 3] = [32132, 41938, 41943];
const SELLING: [u32; 3] = [32130, 41937, 41945];

/// Instead of a number, for goods that never run out.
const ENDLESS: u32 = 41951;
/// The player has too little money.
const TOO_EXPENSIVE: u32 = 41950;
/// Questions before the player spends or gets much. They name the price from which on they are asked.
const REALLY_BUY: u32 = 42020;
const REALLY_SELL: u32 = 41985;

/// How much money is much, for each level of the player (K1 0x006c1130).
const MUCH_PER_LEVEL: u32 = 50;
/// When he sells something it is never more than this (K1 0x006c0f40).
const MUCH_FOR_SALE: u32 = 250;

impl Screen for Store {
    fn look(&self) -> Look {
        Look {
            layout: "store",
            first: "LB_SHOPITEMS",
            fleeting: &["BTN_Cancel", "BTN_Examine", "BTN_Accept"],
            backdrop: Some("store"),
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        for list in ["LB_SHOPITEMS", "LB_INVITEMS"] {
            layout.choose_by_click(list);
            layout.stay(list);
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(VisitView::Store(store)) = ui.game.visit.as_deref() else {
            // K1 0x0062e4a0.
            ui.play(Sound::CLOSE);
            return ui.close();
        };
        if ui.is_first {
            // K1 0x0062e310.
            ui.play(Sound::OPEN);
        }
        let is_other = store.object != self.object;
        if is_other {
            *self = Self { object: store.object, sells: !store.sells, asked: None };
        }
        // K1 0x006c1b00.
        let has_switched = store.sells && store.buys && (ui.pressed("BTN_Examine") || ui.pad_pressed(PadButton::X));
        if ui.pad_pressed(PadButton::X) {
            ui.play(Sound::CLICK);
        }
        self.sells ^= has_switched;

        // K1 0x006c1a50, 0x006c13c0.
        let (list, other_list) =
            if self.sells { ("LB_INVITEMS", "LB_SHOPITEMS") } else { ("LB_SHOPITEMS", "LB_INVITEMS") };
        ui.hide(other_list);
        let [headline, other_side, price] = if self.sells { SELLING } else { BUYING };
        for (tag, text) in
            [("LBL_BUYSELL", headline), ("BTN_Accept", headline), ("BTN_Examine", other_side), ("LBL_COST", price)]
        {
            let text = ui.string(text);
            ui.text(tag, text);
        }
        if !(store.sells && store.buys) {
            ui.hide("BTN_Examine");
        }
        ui.text("LBL_CREDITS_VALUE", ui.game.menu.credits.to_string());

        let wares = self.wares(ui, store);
        let rows: Vec<Row> = wares.iter().map(|ware| item::row(ui, ware.item, ItemState::Usual)).collect();
        let mut pressed = ui.list(list, &rows);
        if has_switched || is_other {
            ui.choose(list, 0);
            ui.activate(list);
        }
        if let Some(ware) = ui.hovered_row(list).and_then(|row| wares.get(row)) {
            compare(ui, list, ware.item);
        }
        let chosen = ui.chosen(list);
        self.describe(ui, chosen.and_then(|row| wares.get(row)));
        if ui.pressed("BTN_Accept") {
            pressed = chosen;
        }
        if let Some(ware) = pressed.and_then(|row| wares.get(row)) {
            self.trade(ui, ware);
        }
        if let Some(answer) = ui.answer()
            && let Some(item) = self.asked.take()
            && answer == Answer::Yes
        {
            ui.command(self.command(item));
        }
        if leaves(ui, Some("BTN_Cancel")) {
            ui.command(Command::Item(ItemCommand::Close));
        }
    }
}

impl Store {
    /// What is in the list, by `storepanelsort` in `baseitems.2da` (K1 0x006c1840, 0x006c0850).
    fn wares<'a>(&self, ui: &mut Ui<'a>, store: &'a StoreView) -> Vec<Ware<'a>> {
        let game: &'a InterfaceView = ui.game;
        let mut wares: Vec<Ware> = if self.sells {
            let offers = game.menu.items.iter().zip(&store.offers);
            offers.map(|(item, price)| Ware { item, price: *price, is_endless: false }).collect()
        } else {
            let goods = store.goods.iter();
            goods.map(|goods| Ware { item: &goods.item, price: goods.price, is_endless: goods.is_endless }).collect()
        };
        // Nobody can buy or sell what the story needs.
        wares.retain(|ware| !ware.item.is_plot);
        if let Some(table) = ui.table("baseitems") {
            let column = table.column("storepanelsort");
            wares.sort_by_key(|ware| table.int(ware.item.base.into(), column).unwrap_or(0));
        }
        wares
    }

    /// Shows what the chosen one costs, how many there are and what it is (K1 0x006c0aa0).
    fn describe(&self, ui: &mut Ui, ware: Option<&Ware>) {
        let (mut price, mut stock, mut text) = (String::new(), "".into(), String::new());
        if let Some(ware) = ware {
            price = ware.price.to_string();
            stock = if ware.is_endless { ui.string(ENDLESS) } else { ware.item.count.to_string().into() };
            text = item::text(ui, ware.item);
        }
        ui.text("LBL_COST_VALUE", price);
        ui.text("LBL_STOCK_VALUE", stock);
        ui.description("LB_DESCRIPTION", text);
    }

    /// Buys or sells one, or asks first (K1 0x006c1130, 0x006c0f40).
    fn trade(&mut self, ui: &mut Ui, ware: &Ware) {
        let menu = &ui.game.menu;
        if !self.sells && i64::from(ware.price) > i64::from(menu.credits) {
            let text = ui.string(TOO_EXPENSIVE);
            return ui.tell(text);
        }
        let classes = menu.people.first().map_or(&[][..], |leader| &leader.classes);
        let level: u32 = classes.iter().map(|class| u32::from(class.level)).sum();
        let mut much = MUCH_PER_LEVEL * level;
        if self.sells {
            much = much.min(MUCH_FOR_SALE);
        }
        if ware.price <= much {
            return ui.command(self.command(ware.item.object));
        }
        self.asked = Some(ware.item.object);
        let question = ui.phrase(if self.sells { REALLY_SELL } else { REALLY_BUY }, &[&much.to_string()]);
        ui.ask(question);
    }

    fn command(&self, item: ObjectId) -> Command {
        Command::Item(if self.sells { ItemCommand::Sell(item) } else { ItemCommand::Buy(item) })
    }
}

/// Explains what the leader wears where this item goes. The original leaves that to the memory of the player.
fn compare(ui: &mut Ui, list: &str, item: &ItemView) {
    let Some(table) = ui.table("baseitems") else { return };
    let places = table.int(item.base.into(), table.column("equipableslots")).unwrap_or(0);
    let mut texts = Vec::new();
    for place in ui.game.menu.people.first().map_or(&[][..], |leader| &leader.places) {
        if let Some(worn) = place.worn.as_ref().filter(|_| places & 1 << place.slot != 0) {
            let name = item::worn_row(ui, worn, ItemState::Usual).text;
            texts.push(format!("{name}\n{}", item::facts(ui, worn).trim_end()));
        }
    }
    if !texts.is_empty() {
        ui.tooltip(list, texts.join("\n\n"));
    }
}
