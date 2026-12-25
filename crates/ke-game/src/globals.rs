use std::collections::BTreeMap;
use std::sync::Arc;

use ke_reflect::Reflect;
use ke_script::{Action, Location, Text};

use crate::script::{Ctx, Table};

/// The variables of the whole campaign.
///
/// Only those that the game declares in `globalcat.2da` exist. A script that writes another name, or one of another
/// type, changes nothing, and reading it gives 0 or nothing (K1 0x00529030). Shipped scripts do both.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Globals {
    values: BTreeMap<String, Global>,
}

/// The value of a global variable.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum Global {
    /// Yes or no.
    Boolean(bool),
    /// A number of one byte.
    Number(i8),
    /// A string.
    String(Text),
    /// A place and a direction.
    Location(Location),
}

impl Globals {
    /// Declares a variable with its first value. The name counts without regard to case.
    pub fn declare(&mut self, name: &str, value: Global) {
        self.values.insert(name.to_ascii_lowercase(), value);
    }

    /// The value of a variable.
    pub fn get(&self, name: &str) -> Option<&Global> {
        self.values.get(&name.to_ascii_lowercase())
    }

    /// Changes a variable, if it is declared with this type.
    pub fn set(&mut self, name: &str, value: Global) {
        if let Some(old) = self.values.get_mut(&name.to_ascii_lowercase())
            && std::mem::discriminant(old) == std::mem::discriminant(&value)
        {
            *old = value;
        }
    }

    /// All variables, ordered by their names.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Global)> {
        self.values.iter().map(|(name, value)| (name.as_str(), value))
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetGlobalBoolean, |ctx: &mut Ctx<'_>, name: Text| {
        matches!(ctx.world.globals.get(&name.to_string()), Some(Global::Boolean(true)))
    });
    table.add(Action::GetGlobalNumber, |ctx: &mut Ctx<'_>, name: Text| {
        if let Some(Global::Number(number)) = ctx.world.globals.get(&name.to_string()) { i32::from(*number) } else { 0 }
    });
    table.add(Action::GetGlobalString, |ctx: &mut Ctx<'_>, name: Text| {
        if let Some(Global::String(text)) = ctx.world.globals.get(&name.to_string()) {
            Some(text.clone())
        } else {
            None
        }
    });
    table.add(Action::GetGlobalLocation, |ctx: &mut Ctx<'_>, name: Text| {
        if let Some(Global::Location(place)) = ctx.world.globals.get(&name.to_string()) {
            *place
        } else {
            Location::default()
        }
    });
    table.add(Action::SetGlobalBoolean, |ctx: &mut Ctx<'_>, name: Text, value: bool| {
        ctx.world.globals.set(&name.to_string(), Global::Boolean(value));
    });
    // Only the lowest byte of the number is kept (K1 0x00542b60).
    table.add(Action::SetGlobalNumber, |ctx: &mut Ctx<'_>, name: Text, value: i32| {
        ctx.world.globals.set(&name.to_string(), Global::Number(value as i8));
    });
    // Only the end that the change points to is watched (K2 0x0068d410).
    table.k2(Action::IncrementGlobalNumber, |ctx: &mut Ctx<'_>, name: Text, amount: i32| {
        change(ctx, &name, |number| number.wrapping_add(amount).min(i8::MAX.into()));
    });
    table.k2(Action::DecrementGlobalNumber, |ctx: &mut Ctx<'_>, name: Text, amount: i32| {
        change(ctx, &name, |number| number.wrapping_sub(amount).max(i8::MIN.into()));
    });
    table.add(Action::SetGlobalString, |ctx: &mut Ctx<'_>, name: Text, value: Text| {
        ctx.world.globals.set(&name.to_string(), Global::String(value));
    });
    table.add(Action::SetGlobalLocation, |ctx: &mut Ctx<'_>, name: Text, value: Arc<Location>| {
        ctx.world.globals.set(&name.to_string(), Global::Location(*value));
    });
}

fn change(ctx: &mut Ctx<'_>, name: &Text, change: impl FnOnce(i32) -> i32) {
    let name = name.to_string();
    if let Some(Global::Number(number)) = ctx.world.globals.get(&name) {
        let number = change((*number).into()) as i8;
        ctx.world.globals.set(&name, Global::Number(number));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_declared_names_of_the_same_type_change() {
        let mut globals = Globals::default();
        globals.declare("K_STAR_MAP", Global::Number(0));
        globals.set("k_star_map", Global::Number(30));
        globals.set("K_STAR_MAP", Global::Boolean(true));
        globals.set("NOBODY_KNOWS_ME", Global::Number(1));
        assert_eq!(globals.get("K_Star_Map"), Some(&Global::Number(30)));
        assert_eq!(globals.get("NOBODY_KNOWS_ME"), None);
    }
}
