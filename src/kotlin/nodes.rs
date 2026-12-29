//! What is on a stage, as widgets of egui's over its image,
//! for plays, snapshots and screen readers to find.

use super::wire::{Area, Node, Role, Toggled};

/// Where a stage's nodes are, and what their widgets go by.
#[derive(Clone, Copy)]
pub(super) struct Over {
    pub(super) stage: egui::Id,
    pub(super) image: egui::Rect,
}

/// The widget of the node `id` on `stage`.
pub(super) fn widget(stage: egui::Id, id: i32) -> egui::Id {
    stage.with(id)
}

/// The one of `nodes` on `stage`, or of what is in them,
/// whose widget is `focused`.
pub(super) fn of(stage: egui::Id, nodes: &[Node], focused: egui::Id) -> Option<i32> {
    nodes.iter().find_map(|node| {
        let is_it = widget(stage, node.id) == focused;
        is_it
            .then_some(node.id)
            .or_else(|| of(stage, &node.children, focused))
    })
}

impl Over {
    /// Have each of `nodes` be a widget under the image's own.
    /// They sense no pointer: that is the image's to tell of.
    pub(super) fn add(self, ui: &mut egui::Ui, nodes: &[Node]) {
        let clip = ui.clip_rect().intersect(self.image);
        // Always the one child, so that what the scene
        // draws next is the same whatever is on the stage.
        self.add_under(ui, self.stage, clip, nodes);
    }

    fn add_under(self, ui: &mut egui::Ui, parent: egui::Id, clip: egui::Rect, nodes: &[Node]) {
        let builder = egui::UiBuilder::new()
            .max_rect(self.image)
            .accessibility_parent(parent);
        let mut ui = ui.new_child(builder);
        for node in nodes {
            let sense = if node.focusable && !node.disabled {
                egui::Sense::focusable_noninteractive()
            } else {
                egui::Sense::hover()
            };
            let id = widget(self.stage, node.id);
            // A play aims at the part of a widget inside its clip.
            ui.set_clip_rect(self.points(&ui, node.shown).intersect(clip));
            let bounds = self.points(&ui, node.bounds);
            let widget = ui.interact(bounds, id, sense);
            describe(&widget, node);
            if !node.children.is_empty() {
                self.add_under(&mut ui, id, clip, &node.children);
            }
        }
    }

    #[expect(clippy::cast_precision_loss, reason = "pixels of a texture")]
    fn points(self, ui: &egui::Ui, area: Area) -> egui::Rect {
        let at = |x: i32, y: i32| {
            self.image.min + egui::vec2(x as f32, y as f32) / ui.pixels_per_point()
        };
        egui::Rect::from_min_max(at(area.left, area.top), at(area.right, area.bottom))
    }
}

fn describe(widget: &egui::Response, node: &Node) {
    widget.widget_info(|| egui::WidgetInfo {
        label: node.label.clone(),
        current_text_value: node.value.clone(),
        value: node.range.map(|range| f64::from(range.value)),
        enabled: widget.enabled() && !node.disabled,
        ..egui::WidgetInfo::new(node.role.into())
    });
    widget.ctx.accesskit_node_builder(widget.id, |it| {
        if let Some(description) = &node.description {
            it.set_description(description.clone());
        }
        if let Some(range) = node.range {
            it.set_min_numeric_value(range.min.into());
            it.set_max_numeric_value(range.max.into());
        }
        if let Some(toggled) = node.toggled {
            it.set_toggled(toggled.into());
        }
        if let Some(selected) = node.selected {
            it.set_selected(selected);
        }
        if node.fixed {
            it.set_read_only();
        }
    });
}

impl From<Role> for egui::Role {
    fn from(role: Role) -> Self {
        match role {
            Role::Button => Self::Button,
            Role::CheckBox => Self::CheckBox,
            Role::ComboBox => Self::ComboBox,
            Role::Dialog => Self::Dialog,
            Role::Group => Self::Group,
            Role::Heading => Self::Heading,
            Role::Image => Self::Image,
            Role::Label => Self::Label,
            Role::Link => Self::Link,
            Role::PasswordInput => Self::PasswordInput,
            Role::ProgressIndicator => Self::ProgressIndicator,
            Role::RadioButton => Self::RadioButton,
            Role::Slider => Self::Slider,
            Role::Switch => Self::Switch,
            Role::Tab => Self::Tab,
            Role::TextInput => Self::TextInput,
        }
    }
}

impl From<Toggled> for egui::accesskit::Toggled {
    fn from(toggled: Toggled) -> Self {
        match toggled {
            Toggled::On => Self::True,
            Toggled::Off => Self::False,
            Toggled::Mixed => Self::Mixed,
        }
    }
}
