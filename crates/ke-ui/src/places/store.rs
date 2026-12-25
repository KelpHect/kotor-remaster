use ke_formats::Game;
use ke_frame::{Command, GoodsView, InterfaceView, ItemCommand, ItemView, ObjectId, PlaceView, StoreView, VisitView};

use super::leaves;
use crate::{Adjust, Answer, Both, ItemState, Look, PadButton, Row, Screen, Sound, Ui, color, item};

/// A shop (K1 0x006c1c00, K2 0x008b4270).
#[derive(Debug, Default)]
pub struct Store {
    /// Which shop it is.
    object: ObjectId,
    /// Whether the player sells. At first he buys.
    sells: bool,
    /// What the player is asked about.
    asked: Option<ObjectId>,
    /// K2: which kind of goods the list shows, by its place in [`KINDS`].
    kind: usize,
}

/// The buttons that K2 has for the kinds of goods: everything, weapons, what is worn besides, and what nobody can wear.
const KINDS: [&str; 4] = ["BTN_ALL", "BTN_WEAPONS", "BTN_ARMOR", "BTN_MISC"];

/// Whether something that goes into these places, as bits, is of a kind (K2 0x008b81a0).
fn is_of_kind(kind: usize, places: i32) -> bool {
    match kind {
        1 => places & 0x30 != 0,
        2 => places & 0x78B != 0,
        3 => places == 0,
        _ => true,
    }
}

/// Something that can be bought or sold.
struct Ware<'a> {
    item: &'a ItemView,
    /// What one of it costs, or what the shop pays for it.
    price: u32,
    /// Whether there is always more of it.
    is_endless: bool,
    /// K2: whether the leader wears it, and whether it can't take it off.
    worn: Option<bool>,
}

/// What the headline and the button say, what the button for the other side says, and what the price is called.
const BUYING: [Both<u32>; 4] = [Both(32132, 32132), Both(32132, 125_552), Both(41938, 41938), Both(41943, 41943)];
const SELLING: [Both<u32>; 4] = [Both(32130, 32130), Both(32130, 125_553), Both(41937, 41937), Both(41945, 41945)];

/// Instead of a number, for goods that never run out.
const ENDLESS: u32 = 41951;
/// The player has too little money.
const TOO_EXPENSIVE: u32 = 41950;
/// Questions before the player spends or gets much. They name the price from which on they are asked.
const REALLY_BUY: u32 = 42020;
const REALLY_SELL: u32 = 41985;
/// K2: the question before the leader sells what it wears, and what is said about something that it can't take off.
const REALLY_SELL_WORN: u32 = 105_896;
const NOT_FOR_SALE: u32 = 125_628;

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
            boxes: Some(color::GOLD_FRAME),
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
            *self = Self { object: store.object, sells: !store.sells, ..Self::default() };
        }
        // K1 0x006c1b00.
        let has_switched = store.sells && store.buys && (ui.pressed("BTN_Examine") || ui.pad_pressed(PadButton::X));
        if ui.pad_pressed(PadButton::X) {
            ui.play(Sound::CLICK);
        }
        self.sells ^= has_switched;
        if ui.game() == Game::K2 {
            self.choose_kind(ui);
        }

        // K1 0x006c1a50, 0x006c13c0, K2 0x008b7da0, 0x008b7ed0.
        let (list, other_list) =
            if self.sells { ("LB_INVITEMS", "LB_SHOPITEMS") } else { ("LB_SHOPITEMS", "LB_INVITEMS") };
        ui.hide(other_list);
        let texts = if self.sells { SELLING } else { BUYING };
        for (tag, text) in ["LBL_BUYSELL", "BTN_Accept", "BTN_Examine", "LBL_COST"].into_iter().zip(texts) {
            let text = ui.string(text);
            ui.text(tag, text);
        }
        if !(store.sells && store.buys) {
            ui.hide("BTN_Examine");
        }
        ui.text("LBL_CREDITS_VALUE", ui.game.menu.credits.to_string());

        let wares = self.wares(ui, store);
        let row = |ware: &Ware| match ware.worn {
            Some(_) => item::worn_row(ui, ware.item, ItemState::Usual),
            None => item::row(ui, ware.item, ItemState::Usual),
        };
        let rows: Vec<Row> = wares.iter().map(row).collect();
        let mut pressed = ui.list(list, &rows);
        if has_switched || is_other {
            ui.choose(list, 0);
            ui.activate(list);
        }
        if let Some(ware) = ui.hovered_row(list).and_then(|row| wares.get(row)) {
            compare(ui, list, ware.item);
        }
        let chosen = ui.chosen(list);
        describe(ui, store, chosen.and_then(|row| wares.get(row)));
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
    /// Lets the player choose which kind of goods the list shows (K2 0x008b80e0, 0x008b6010).
    fn choose_kind(&mut self, ui: &mut Ui) {
        for (kind, button) in KINDS.into_iter().enumerate() {
            if ui.pressed(button) {
                self.kind = kind;
            }
        }
        if ui.pad_pressed(PadButton::LeftShoulder) {
            self.kind = self.kind.saturating_sub(1);
        } else if ui.pad_pressed(PadButton::RightShoulder) {
            self.kind = (self.kind + 1).min(KINDS.len() - 1);
        } else if ui.pad_pressed(PadButton::Y) {
            self.kind = (self.kind + 1) % KINDS.len();
        }
        ui.mark(KINDS[self.kind]);
    }

    /// What is in the list, by `storepanelsort` in `baseitems.2da` (K1 0x006c1840, 0x006c0850). In K2 what the leader wears
    /// comes first.
    fn wares<'a>(&self, ui: &mut Ui<'a>, store: &'a StoreView) -> Vec<Ware<'a>> {
        let game: &'a InterfaceView = ui.game;
        let mut wares: Vec<Ware> = if self.sells {
            let offers = game.menu.items.iter().zip(&store.offers);
            offers.map(|(item, price)| Ware { item, price: *price, is_endless: false, worn: None }).collect()
        } else {
            let ware = |goods: &'a GoodsView| Ware {
                item: &goods.item,
                price: goods.price,
                is_endless: goods.is_endless,
                worn: None,
            };
            store.goods.iter().map(ware).collect()
        };
        let mut worn = Vec::new();
        if self.sells {
            let places = game.menu.people.first().map_or(&[][..], |leader| &leader.places);
            let is_locked = |object| {
                let is_it = |place: &&PlaceView| place.worn.as_ref().is_some_and(|item| item.object == object);
                places.iter().find(is_it).is_some_and(|place| place.is_locked)
            };
            worn.extend(store.worn.iter().map(|GoodsView { item, price, .. }| Ware {
                item,
                price: *price,
                is_endless: false,
                worn: Some(is_locked(item.object)),
            }));
        }
        if let Some(table) = ui.table("baseitems") {
            let [order, places] = ["storepanelsort", "equipableslots"].map(|column| table.column(column));
            let number = |ware: &Ware, column| table.int(ware.item.base.into(), column).unwrap_or(0);
            wares.sort_by_key(|ware| number(ware, order));
            wares = worn.into_iter().chain(wares).filter(|ware| is_of_kind(self.kind, number(ware, places))).collect();
        }
        // Nobody can buy or sell what the story needs.
        wares.retain(|ware| !ware.item.is_plot);
        wares
    }

    /// Buys or sells one, or asks first (K1 0x006c1130, 0x006c0f40, K2 0x008b6930, 0x008b61c0).
    fn trade(&mut self, ui: &mut Ui, ware: &Ware) {
        let menu = &ui.game.menu;
        if !self.sells && i64::from(ware.price) > i64::from(menu.credits) {
            let text = ui.string(TOO_EXPENSIVE);
            return ui.tell(text);
        }
        if ware.worn == Some(true) {
            let text = ui.string(NOT_FOR_SALE);
            return ui.tell(text);
        }
        if ware.worn.is_some() {
            self.asked = Some(ware.item.object);
            let question = ui.string(REALLY_SELL_WORN);
            return ui.ask(question);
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

/// Shows what the chosen one costs, how many there are and what it is (K1 0x006c0aa0). K2 says how many the shop has, also when
/// the player sells, and how many the party has with what its members wear (K2 0x008b6e90).
fn describe(ui: &mut Ui, store: &StoreView, ware: Option<&Ware>) {
    let (mut price, mut stock, mut own, mut text) = (String::new(), "".into(), String::new(), String::new());
    if let Some(ware) = ware {
        price = ware.price.to_string();
        let (mut count, mut is_endless) = (ware.item.count, ware.is_endless);
        if ui.game() == Game::K2 {
            let is_like = |item: &&ItemView| item::are_alike(item, ware.item);
            let goods = store.goods.iter().filter(|goods| is_like(&&goods.item));
            (count, is_endless) = goods.fold((0, false), |(count, is_endless), goods| {
                (count + goods.item.count, is_endless || goods.is_endless)
            });
            let menu = &ui.game.menu;
            let worn = menu.people.iter().flat_map(|person| &person.places).filter_map(|place| place.worn.as_ref());
            let all: u32 = menu.items.iter().chain(worn).filter(is_like).map(|item| item.count).sum();
            own = all.to_string();
        }
        stock = if is_endless { ui.string(ENDLESS) } else { count.to_string().into() };
        text = item::text(ui, ware.item);
    }
    ui.text("LBL_COST_VALUE", price);
    ui.text("LBL_STOCK_VALUE", stock);
    if ui.game() == Game::K2 {
        ui.text("LBL_ONHAND_VALUE", own);
    }
    ui.description("LB_DESCRIPTION", text);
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
