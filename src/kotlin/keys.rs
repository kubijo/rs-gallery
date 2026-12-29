//! The keyboard, as a stage that has the keys is told of it.

use super::wire::{Held, Keyed, Press};

/// What the frame has for a stage with the keys.
pub(super) fn typed(ui: &egui::Ui) -> Vec<Keyed> {
    ui.input(|input| input.events.iter().filter_map(keyed).collect())
}

/// Leave the frame without those of its keys that were `taken`.
pub(super) fn take(ui: &egui::Ui, taken: &[bool]) {
    let mut taken = taken.iter().copied();
    ui.input_mut(|input| {
        let events = &mut input.events;
        events.retain(|event| keyed(event).is_none() || !taken.next().unwrap_or(false));
    });
}

/// How a key that the composable left moves the focus off it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Leaving {
    Next,
    Previous,
    /// By Escape, to nothing.
    Dropped,
}

/// How the first of the keys still in the frame
/// that would move the focus does.
///
/// A Tab is used up by that: it also changes the scene.
/// It may be held with Ctrl, as a field that types
/// the plain one is left by. An Escape stays,
/// as it does for a field of egui's.
pub(super) fn leaving(ui: &egui::Ui) -> Option<Leaving> {
    ui.input_mut(|input| {
        let mut first = None;
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            let leaving = match key {
                egui::Key::Tab if modifiers.shift => Leaving::Previous,
                egui::Key::Tab => Leaving::Next,
                egui::Key::Escape => Leaving::Dropped,
                _ => return true,
            };
            first.get_or_insert(leaving);
            leaving == Leaving::Dropped
        });
        first
    })
}

fn keyed(event: &egui::Event) -> Option<Keyed> {
    Some(match event {
        egui::Event::Key {
            key,
            pressed,
            modifiers,
            ..
        } => {
            let press = Press {
                key: key.name().to_owned(),
                held: held(*modifiers, cfg!(target_os = "macos")),
            };
            if *pressed {
                Keyed::Down(press)
            } else {
                Keyed::Up(press)
            }
        }
        egui::Event::Text(text) => Keyed::Typed(text.clone()),
        egui::Event::Copy => Keyed::Copy,
        egui::Event::Cut => Keyed::Cut,
        egui::Event::Paste(text) => Keyed::Paste(text.clone()),
        _ => return None,
    })
}

/// A shortcut's key is egui's `command`: Ctrl, or ⌘ `on_mac`.
/// A play holds `ctrl` along with it on either.
fn held(modifiers: egui::Modifiers, on_mac: bool) -> Vec<Held> {
    let egui::Modifiers {
        alt,
        ctrl,
        shift,
        mac_cmd,
        command,
    } = modifiers;
    let (ctrl, meta) = if on_mac {
        (ctrl && (mac_cmd || !command), command)
    } else {
        (ctrl || command, false)
    };
    let held = [
        (ctrl, Held::Ctrl),
        (meta, Held::Meta),
        (alt, Held::Alt),
        (shift, Held::Shift),
    ];
    held.into_iter()
        .filter_map(|(is_held, key)| is_held.then_some(key))
        .collect()
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;

    use super::*;

    #[test]
    fn a_shortcut_is_held_by_the_platforms_own_key() {
        let real_mac = Modifiers::MAC_CMD | Modifiers::COMMAND;
        let of_a_play = Modifiers::CTRL | Modifiers::COMMAND;
        for (modifiers, on_mac, expected) in [
            (of_a_play, false, vec![Held::Ctrl]),
            (Modifiers::COMMAND, false, vec![Held::Ctrl]),
            (of_a_play, true, vec![Held::Meta]),
            (Modifiers::COMMAND, true, vec![Held::Meta]),
            (real_mac, true, vec![Held::Meta]),
            (Modifiers::CTRL, true, vec![Held::Ctrl]),
            (
                real_mac | Modifiers::CTRL | Modifiers::SHIFT,
                true,
                vec![Held::Ctrl, Held::Meta, Held::Shift],
            ),
            (Modifiers::ALT, false, vec![Held::Alt]),
        ] {
            assert_eq!(held(modifiers, on_mac), expected, "{modifiers:?}");
        }
    }
}
