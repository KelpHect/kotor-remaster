//! Items, containers and shops made in code, in a world with the made-up rules.

use ke_formats::gff::{Gff, LocString, Struct, Value};
use ke_formats::objects::{Utc, Uti, Utm, Utp};
use ke_formats::{CodePage, Game, ResId, ResType};
use ke_frame::{Command, ItemCommand, ObjectId};
use ke_game::area::Destination;
use ke_game::module;
use ke_game::object::Kind;
use ke_rules::testing::{k2_tables, sheet, table, tables};
use ke_rules::{Alignment, FeatId, Rules, Sheet};
use ke_script::Action;

use super::{Code, Play, resref};

/// Rows of the made-up `baseitems.2da`.
pub const SWORD: i32 = 0;
pub const ARMOR: i32 = 1;
pub const ROBE: i32 = 3;
pub const PISTOL: i32 = 4;
pub const STAFF: i32 = 5;
pub const GLOVES: i32 = 6;
pub const MEDPAC: i32 = 7;
pub const BLADE: i32 = 9;
pub const CREDITS: i32 = 10;
pub const CARD: i32 = 13;
pub const DECK: i32 = 14;
pub const CHEMICALS: i32 = 15;
pub const COMPONENTS: i32 = 16;
pub const NOTES: i32 = 18;
pub const VEIL: i32 = 19;

pub fn fields(fields: &[(&str, Value)]) -> Struct {
    let mut structure = Struct::new(u32::MAX);
    for (label, value) in fields {
        structure.set(label, value.clone());
    }
    structure
}

pub fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

pub fn name(name: &str) -> Value {
    Value::ResRef(name.as_bytes().to_vec())
}

/// A list of items in a template: the name of the item, the place where it is worn or 0, and whether it stays behind.
pub fn held(label: &str, items: &[(&str, u32, bool)]) -> Value {
    let entry = |(item, slot, is_left): &(&str, u32, bool)| {
        let mut entry = Struct::new(*slot);
        entry.set(label, name(item));
        entry.set("Dropable", Value::U8(u8::from(*is_left)));
        entry
    };
    Value::List(items.iter().map(entry).collect())
}

/// Something that an item does: a row of `itempropdef.2da` with its subtype and the table and row of its amount.
pub fn property(name: u16, subtype: u16, table: u8, value: u16) -> Struct {
    fields(&[
        ("PropertyName", Value::U16(name)),
        ("Subtype", Value::U16(subtype)),
        ("CostTable", Value::U8(table)),
        ("CostValue", Value::U16(value)),
    ])
}

/// Someone who can use every weapon and armor for humans.
pub fn fighter() -> Sheet {
    Sheet { feats: vec![FeatId(1)], alignment: Alignment::new(80), ..sheet(0, 3) }
}

impl Play {
    /// An empty area in which the made-up rules hold.
    pub fn with_rules(game: Game) -> Self {
        let mut play = Self::new(game);
        let find = if game == Game::K1 { tables } else { k2_tables };
        let mut asked = Vec::new();
        Rules::load(game, |name| {
            let table = find(name)?;
            asked.push((resref(name), table.clone()));
            Some(table)
        })
        .expect("the made-up tables are whole");
        for (name, table) in asked {
            play.content.insert(ResId::new(name, ResType::TWO_DA), table);
        }
        play
    }

    /// Adds the template of an item. Its tag and its name are those of the template.
    pub fn uti(&mut self, template: &str, base: i32, more: &[(&str, Value)]) {
        let words = LocString { strref: None, texts: vec![(0, template.as_bytes().to_vec())] };
        let own = [
            ("Tag", text(template)),
            ("LocalizedName", Value::LocString(words)),
            ("BaseItem", Value::I32(base)),
            ("AddCost", Value::U32(100)),
        ];
        let structure = with(&own, more);
        self.content.insert(ResId::new(resref(template), ResType::UTI), Uti::read(&structure, CodePage::Western));
    }

    /// Someone who can fight.
    pub fn fighter(&mut self, tag: &str, x: f32) -> ObjectId {
        let id = self.creature(tag, x);
        self.object(id).creature_mut().expect("a creature").sheet = fighter();
        (self.object(id).hit_points, self.object(id).max_hit_points) = (10, 10);
        id
    }

    /// The player's character, who can fight.
    pub fn hero(&mut self) -> ObjectId {
        let id = self.player(0.0);
        self.object(id).creature_mut().expect("a creature").sheet = fighter();
        (self.object(id).hit_points, self.object(id).max_hit_points) = (10, 10);
        id
    }

    /// A container with nothing in it.
    pub fn chest(&mut self, tag: &str, x: f32) -> ObjectId {
        let id = self.place(Kind::Placeable(Box::default()), tag, x);
        self.object(id).placeable_mut().expect("a placeable").contents.is_container = true;
        id
    }

    /// A shop that sells everything for twice its price and pays half of it.
    pub fn shop(&mut self, tag: &str) -> ObjectId {
        let id = self.place(Kind::Store(Box::default()), tag, 50.0);
        let store = self.object(id).store_mut().expect("a shop");
        (store.mark_up, store.mark_down, store.sells, store.buys) = (200, 50, true, true);
        id
    }

    /// The code that puts an object on the stack: it finds it by its tag.
    pub fn the(&self, id: ObjectId) -> Code {
        let tag = self.world.objects.get(id).expect("it is there").tag();
        let same = self.world.objects.by_tag(tag.as_bytes());
        let number = same.iter().position(|other| *other == id).expect("it is listed");
        Code::new().int(number as i32).string(&tag.to_string()).call(Action::GetObjectByTag)
    }

    /// Makes items for somebody with a script, and gives back what that gives.
    pub fn give(&mut self, who: ObjectId, template: &str, count: i32) -> ObjectId {
        let code = Code::new().int(count).with_call(self.the(who)).string(template);
        self.answer(who, code.call(Action::CreateItemOnObject))
    }

    /// Runs a script that leaves an object on the stack, and gives back the object.
    pub fn answer(&mut self, who: ObjectId, code: Code) -> ObjectId {
        let printed = self.printed(who, code.call(Action::ObjectToString).call(Action::PrintString));
        ObjectId::new(u32::from_str_radix(&printed[0], 16).expect("a number"))
    }

    /// What a script finds when it goes through the inventory of somebody: tags and how many there are.
    pub fn inventory(&mut self, who: ObjectId) -> Vec<(String, i32)> {
        let mut found = Vec::new();
        let mut action = Action::GetFirstItemInInventory;
        loop {
            let item = self.answer(who, self.the(who).call(action));
            let Some(object) = self.world.objects.get(item) else { return found };
            found.push((object.tag().to_string(), object.item().expect("an item").count));
            action = Action::GetNextItemInInventory;
        }
    }

    /// The tag of what somebody wears in a place, by its number.
    pub fn worn(&mut self, who: ObjectId, slot: i32) -> String {
        let code = self.the(who).int(slot).call(Action::GetItemInSlot);
        self.printed(who, code.call(Action::GetTag).call(Action::PrintString)).remove(0)
    }

    /// Lets somebody put on an item in the place with this number, by a script.
    pub fn put_on(&mut self, who: ObjectId, item: ObjectId, slot: i32) {
        let code = Code::new().int(0).int(slot).with_call(self.the(item));
        self.printed(who, code.call(Action::ActionEquipItem));
        self.step();
    }

    /// Lets everybody walk two metres a second and run four. The bodies for clothes and armor are those of K2: some are
    /// models, and some another appearance.
    pub fn add_people(&mut self) {
        let people =
            "moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk modela modeld
0 PLAYER 0.3 0.5 0.25 1.8 50 5 1.5 P_a P_d
1 PLAYER 0.3 0.5 0.25 1.8 50 5 1.5 P_a &2
2 PLAYER 0.3 0.5 0.25 1.8 50 5 1.5 &1 P_d";
        let speeds = "2daname walkrate runrate\n0 PLAYER 2 4";
        for (name, text) in [("appearance", people), ("creaturespeed", speeds)] {
            self.content.insert(ResId::new(resref(name), ResType::TWO_DA), table(text));
        }
    }

    /// Makes steps until somebody has done all that he was to do, and gives back what was printed meanwhile.
    pub fn finish(&mut self, who: ObjectId) -> Vec<String> {
        let mut printed = Vec::new();
        for _ in 0..1000 {
            let is_idle = self.object(who).tasks.is_empty();
            self.step();
            printed.append(&mut self.output.printed);
            if is_idle {
                return printed;
            }
        }
        panic!("it takes too long: {:?}", self.object(who).tasks);
    }

    /// Does something on a screen about items.
    pub fn command(&mut self, command: ItemCommand) -> Vec<(String, ObjectId)> {
        self.step_with(vec![Command::Item(command)])
    }

    /// Adds the template of a container that holds these items.
    pub fn utp(&mut self, template: &str, items: &[&str], more: &[(&str, Value)]) {
        let items: Vec<_> = items.iter().map(|item| (*item, 0, false)).collect();
        let items = held("InventoryRes", &items);
        let own = [("Tag", text(template)), ("HasInventory", Value::U8(1)), ("ItemList", items), ("HP", Value::I16(5))];
        let structure = with(&own, more);
        self.content.insert(ResId::new(resref(template), ResType::UTP), Utp::read(&structure, CodePage::Western));
    }

    /// Adds the template of a shop with these goods, and whether it never runs out of them. It takes twice the price of an
    /// item and pays half of it.
    pub fn utm(&mut self, template: &str, goods: &[(&str, bool)]) {
        let entry = |(item, is_endless): &(&str, bool)| {
            fields(&[("InventoryRes", name(item)), ("Infinite", Value::U8(u8::from(*is_endless)))])
        };
        let goods = Value::List(goods.iter().map(entry).collect());
        let marks = [("MarkUp", Value::I32(200)), ("MarkDown", Value::I32(50))];
        let structure = with(&[("Tag", text(template)), ("ItemList", goods), ("OnOpenStore", name("opened"))], &marks);
        self.content.insert(ResId::new(resref(template), ResType::UTM), Utm::read(&structure, CodePage::Western));
    }

    /// Adds the template of a fighter who wears and carries these items.
    pub fn utc(
        &mut self,
        template: &str,
        worn: &[(&str, u32, bool)],
        carried: &[(&str, bool)],
        more: &[(&str, Value)],
    ) {
        let carried: Vec<_> = carried.iter().map(|(item, is_left)| (*item, 0, *is_left)).collect();
        let class = fields(&[("Class", Value::I32(0)), ("ClassLevel", Value::I16(1))]);
        let own = [
            ("Tag", text(template)),
            ("IsPC", Value::U8(0)),
            ("ClassList", Value::List(vec![class])),
            ("FeatList", Value::List(vec![fields(&[("Feat", Value::U16(1))])])),
            ("GoodEvil", Value::U8(80)),
            ("CurrentHitPoints", Value::I16(8)),
            ("HitPoints", Value::I16(8)),
            ("Equip_ItemList", held("EquippedRes", worn)),
            ("ItemList", held("InventoryRes", &carried)),
        ];
        let structure = with(&own, more);
        self.content.insert(ResId::new(resref(template), ResType::UTC), Utc::read(&structure, CodePage::Western));
    }

    /// Opens a module whose area has one of each of these templates, and gives back their objects.
    pub fn open(&mut self, objects: &[(&str, ResType)]) -> Vec<ObjectId> {
        let entry = |template: &str, id: u32, label: &str| {
            let mut entry = Struct::new(id);
            entry.set(label, name(template));
            entry
        };
        let list = |kind: ResType, id: u32, label: &str| {
            let of_kind = objects.iter().filter(|(_, other)| *other == kind);
            Value::List(of_kind.map(|(template, _)| entry(template, id, label)).collect())
        };
        let lists = fields(&[
            ("UseTemplates", Value::U8(1)),
            ("Creature List", list(ResType::UTC, 4, "TemplateResRef")),
            ("Placeable List", list(ResType::UTP, 9, "TemplateResRef")),
            ("StoreList", list(ResType::UTM, 11, "ResRef")),
        ]);
        let area = Value::List(vec![fields(&[("Area_Name", name("area"))])]);
        let hooks = [("Mod_OnAcquirItem", name("got")), ("Mod_OnUnAqreItem", name("lost"))];
        let information = with(&[("Mod_Area_list", area), ("Mod_Tag", text("module"))], &hooks);
        let empty = fields(&[]);
        for (name, kind, structure) in
            [("module", ResType::IFO, information), ("area", ResType::ARE, empty), ("area", ResType::GIT, lists)]
        {
            self.content.add(ResId::new(resref(name), kind), Gff::new(*b"GFF ", structure).write());
        }
        module::open(&mut self.world, &self.content, &Destination::entry(resref("module"))).expect("the module opens");
        let find = |(template, _): &(&str, ResType)| self.world.objects.by_tag(template.as_bytes())[0];
        objects.iter().map(find).collect()
    }
}

fn with(own: &[(&str, Value)], more: &[(&str, Value)]) -> Struct {
    let mut structure = fields(own);
    more.iter().for_each(|(label, value)| structure.set(label, value.clone()));
    structure
}
