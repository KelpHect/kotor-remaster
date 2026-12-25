use std::sync::Arc;

use crate::{Ability, AbilityState, Row, RowLook, Ui};

/// Something that a character learns, by its row in the table of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Learned {
    /// A row of `skills.2da`.
    Skill(u16),
    /// A row of `feat.2da`.
    Feat(u16),
    /// A row of `spells.2da`.
    Power(u16),
    /// A power of K2 that nobody has told the player of, but that there is one (K2 0x0089af30, 0x008a49d0).
    Secret,
}

/// What is said about a secret, by the places in the table of all texts, and its picture.
const SECRET: [u32; 2] = [125_555, 125_556];
const SECRET_ICON: &str = "ip_secret";

/// What the tables say about something [`Learned`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    /// What it is called.
    pub name: Arc<str>,
    /// What it does.
    pub description: Arc<str>,
    /// The name of its picture.
    pub icon: String,
}

impl Ui<'_> {
    /// What the tables say about something that a character learns.
    pub fn about(&mut self, learned: Learned) -> About {
        let (table, row, columns) = match learned {
            Learned::Skill(row) => ("skills", row, ["name", "description", "icon"]),
            Learned::Feat(row) => ("feat", row, ["name", "description", "icon"]),
            Learned::Power(row) => ("spells", row, ["name", "spelldesc", "iconresref"]),
            Learned::Secret => {
                let [name, description] = SECRET.map(|text| self.string(text));
                return About { name, description, icon: SECRET_ICON.into() };
            }
        };
        let table = self.table(table);
        let [name, description] = [columns[0], columns[1]].map(|column| {
            let strref = table.as_ref().and_then(|table| table.int(row.into(), table.column(column)));
            strref.map_or_else(|| "".into(), |strref| self.string(strref as u32))
        });
        let icon = table.as_ref().and_then(|table| table.text(row.into(), table.column(columns[2])));
        About { name, description, icon: icon.unwrap_or_default().to_owned() }
    }

    /// A row with up to three feats or powers that build on each other, and how far the character is with each.
    pub fn chain(&mut self, chain: impl IntoIterator<Item = (Learned, AbilityState)>) -> Row {
        let ability = |(learned, state)| {
            let About { name, icon, .. } = self.about(learned);
            Ability { name: name.to_string(), icon, state }
        };
        Row::default().looking(RowLook::Chain(chain.into_iter().map(ability).collect()))
    }
}
