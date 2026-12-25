use ke_frame::Rect;
use ke_math::Vec2;

use crate::control::{Control, Kind};
use crate::face::FaceKind;
use crate::{Extent, RowLook};

/// A control in words, for screen readers.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Its tag in the layout, by which tests and tools find it. Rows have that of their list.
    pub tag: String,
    /// What it is.
    pub role: Role,
    /// What it is called.
    pub name: String,
    /// What it is set to.
    pub value: Option<String>,
    /// More about it, which others see when the pointer rests on it.
    pub help: Option<String>,
    /// Whether it is on, for things that can be.
    pub is_on: Option<bool>,
    /// Whether the keys act on it.
    pub is_active: bool,
    /// Whether it can't be used now.
    pub is_disabled: bool,
    /// The pixels of the display that it covers.
    pub place: Rect,
}

/// What a [`Node`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "nothing to add")]
pub enum Role {
    Text,
    Button,
    Toggle,
    Slider,
    Progress,
    List,
    Row,
    TextBox,
    Picture,
}

impl Control {
    /// Describes it and its rows. Decoration without a name is left out.
    pub(crate) fn describe(&self, is_active: bool, origin: Vec2, scale: f32, nodes: &mut Vec<Node>) {
        let place = |[left, top, width, height]: [i32; 4]| {
            let min = origin + scale * Vec2::new(left as f32, top as f32);
            Rect::new(min, min + scale * Vec2::new(width as f32, height as f32))
        };
        let extent = self.extent();
        let text = self.wish.text.as_ref().unwrap_or(&self.own_text);
        let mut value = None;
        let role = match &self.kind {
            Kind::Face(face) => match face.kind {
                FaceKind::Label | FaceKind::LabelHilight => Role::Text,
                FaceKind::Button => Role::Button,
                FaceKind::Toggle | FaceKind::Check => Role::Toggle,
            },
            Kind::Slider(slider) => {
                value = Some(format!("{} / {}", slider.value, slider.max));
                Role::Slider
            }
            Kind::Progress(progress) => {
                value = Some(format!("{} / {}", progress.value, progress.max));
                Role::Progress
            }
            Kind::List(_) => Role::List,
            Kind::Edit(_) => {
                // The caret isn't part of the text.
                value = Some(text.strip_suffix('_').filter(|_| is_active).unwrap_or(text).to_owned());
                Role::TextBox
            }
            Kind::Stage(..) => Role::Picture,
        };
        let name = self.wish.name.as_ref().unwrap_or(text).to_string();
        if name.is_empty() && matches!(role, Role::Text | Role::Picture) {
            return;
        }
        nodes.push(Node {
            tag: self.tag.to_string(),
            role,
            name,
            value,
            help: self.wish.tooltip.as_deref().map(str::to_owned),
            // Buttons that choose something say so only while it is chosen.
            is_on: (role == Role::Toggle || self.wish.on).then_some(self.wish.on),
            is_active,
            is_disabled: self.wish.disabled,
            place: place([extent.left, extent.top, extent.width, extent.height]),
        });
        let Kind::List(list) = &self.kind else { return };
        let inside = list.list.inside();
        for (row, (content, extent)) in list.content.iter().zip(list.list.rows()).enumerate() {
            let is_active = is_active && list.list.selected == Some(row);
            let mut push = |name: &str, is_active, extent: Extent| {
                nodes.push(Node {
                    tag: self.tag.to_string(),
                    role: Role::Row,
                    name: name.to_owned(),
                    value: None,
                    help: None,
                    is_on: (list.face.kind.is_toggle()).then_some(content.on),
                    is_active,
                    is_disabled: self.wish.disabled,
                    place: place([inside.left + extent.left, inside.top + extent.top, extent.width, extent.height]),
                });
            };
            if let RowLook::Chain(_) = content.look {
                for (column, (ability, extent)) in content.abilities(*extent).enumerate() {
                    push(&ability.name, is_active && list.column == column, extent);
                }
            } else {
                push(&content.text, is_active, *extent);
            }
        }
    }
}
