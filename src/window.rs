//! Gallery-owned native-window chrome: title-bar controls and borderless resize hit targets.

use crate::{
    Icons, theme,
    theme::space::{INLINE, INSET, ITEM},
};

pub(crate) const TITLE_BAR_H: f32 = theme::size::TITLE_BAR;
const ACTION_W: f32 = 32.0;
const ACTIONS_W: f32 = ACTION_W * 3.0;
const TITLE_ICON_SIZE: f32 = 16.0;
const TITLE_ICON_GAP: f32 = 6.0;
/// How wide [`type_scale`] is at most, its sides counted.
const TYPE_SCALE_W: f32 = 212.0;
/// The least of a title the bar keeps, and so the least it is dragged by.
const TITLE_LEAST: f32 = 48.0;
/// The narrowest a window holds its icon, that much of its title,
/// its type scale and its buttons whole.
pub(crate) const MIN_WIDTH: f32 =
    ITEM + TITLE_ICON_SIZE + TITLE_ICON_GAP + TITLE_LEAST + INSET + TYPE_SCALE_W + ITEM + ACTIONS_W;
/// The least a window is, in points.
pub(crate) const MIN_SIZE: egui::Vec2 = egui::vec2(MIN_WIDTH, 4.0 * TITLE_BAR_H);
#[cfg(any(test, not(target_os = "macos")))]
const EDGE_W: f32 = 6.0;
#[cfg(any(test, not(target_os = "macos")))]
const CORNER_W: f32 = 12.0;
const DOUBLE_CLICK_DELAY: f64 = 0.3;
const DOUBLE_CLICK_DISTANCE: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    Drag,
    ShowMenu(egui::Pos2),
    Minimize,
    ToggleMaximize,
    Close,
}

#[derive(Clone, Copy, Default)]
struct TitleClick {
    time: f64,
    position: egui::Pos2,
}

/// Draw the window title and controls into a fixed-height top panel.
pub(crate) fn title_bar(
    ui: &mut egui::Ui,
    title: &str,
    maximized: bool,
    title_icon: Option<&egui::TextureHandle>,
    icons: &Icons,
) -> Option<Action> {
    title_bar_inner(
        ui,
        title,
        maximized,
        title_icon,
        icons,
        None::<fn(&mut egui::Ui)>,
    )
}

pub(crate) fn title_bar_with(
    ui: &mut egui::Ui,
    title: &str,
    maximized: bool,
    title_icon: Option<&egui::TextureHandle>,
    icons: &Icons,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> Option<Action> {
    title_bar_inner(ui, title, maximized, title_icon, icons, Some(add_contents))
}

fn title_bar_inner(
    ui: &mut egui::Ui,
    title: &str,
    maximized: bool,
    title_icon: Option<&egui::TextureHandle>,
    icons: &Icons,
    add_contents: Option<impl FnOnce(&mut egui::Ui)>,
) -> Option<Action> {
    let rect = egui::Rect::from_min_size(
        ui.max_rect().min,
        egui::vec2(ui.max_rect().width(), TITLE_BAR_H),
    );
    ui.advance_cursor_after_rect(rect);

    // Compositors may withdraw native focus while moving decorationless windows.
    outer_border(ui.ctx());
    ui.painter()
        .rect_filled(rect, 0.0, theme::surface::TITLE_BAR);

    let controls = controls_rect(rect);
    let mut title_left = rect.left() + ITEM;
    if let Some(icon) = title_icon {
        let icon_rect = egui::Rect::from_min_size(
            egui::pos2(title_left, rect.center().y - TITLE_ICON_SIZE / 2.0),
            egui::Vec2::splat(TITLE_ICON_SIZE),
        );
        ui.painter().image(
            icon.id(),
            icon_rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        title_left = icon_rect.right() + TITLE_ICON_GAP;
    }

    let title_font = egui::FontId::new(
        theme::size::WINDOW_TITLE_TEXT,
        theme::shell_family(ui.ctx(), crate::fonts::SHELL),
    );
    let title_width = ui
        .painter()
        .layout_no_wrap(title.to_owned(), title_font.clone(), theme::text::NORMAL)
        .size()
        .x;
    // The title gives way to what the bar holds, down to a stub of it:
    // the title's place is also what the window is dragged by.
    let kept = title_width.min(TITLE_LEAST) + INSET;
    let toolbar_right = controls.left() - ITEM;
    let toolbar_left = (title_left + kept).min(toolbar_right);
    let toolbar_rect = egui::Rect::from_min_max(
        egui::pos2(toolbar_left, rect.top()),
        egui::pos2(toolbar_right, rect.bottom()),
    );
    let contents_left = if let Some(add_contents) = add_contents {
        let mut parting = ui.new_child(egui::UiBuilder::new().max_rect(
            egui::Rect::from_x_y_ranges(toolbar_right..=controls.left(), rect.y_range()),
        ));
        crate::chrome::separator(&mut parting, theme::line::SEPARATOR);
        let mut contents = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("gallery-window-toolbar")
                .max_rect(toolbar_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        contents.set_clip_rect(toolbar_rect);
        add_contents(&mut contents);
        contents
            .min_rect()
            .left()
            .clamp(toolbar_rect.left(), toolbar_rect.right())
    } else {
        controls.left()
    };

    let drag_rect = egui::Rect::from_min_max(
        rect.min,
        egui::pos2((contents_left - INLINE).max(rect.left()), rect.bottom()),
    );
    let drag = ui
        .interact(
            drag_rect,
            ui.make_persistent_id("gallery-window-drag"),
            egui::Sense::click_and_drag(),
        )
        .on_hover_and_drag_cursor(egui::CursorIcon::Grab);
    drag.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Unknown, true, "Window title bar"));

    let minimize_rect =
        egui::Rect::from_min_size(controls.min, egui::vec2(ACTION_W, rect.height()));
    let maximize_rect = minimize_rect.translate(egui::vec2(ACTION_W, 0.0));
    let close_rect = maximize_rect.translate(egui::vec2(ACTION_W, 0.0));

    let minimize = control(
        ui,
        minimize_rect,
        "gallery-window-minimize",
        "Minimize window",
        &icons.window_minimize,
        false,
    );
    let maximize = control(
        ui,
        maximize_rect,
        "gallery-window-maximize",
        if maximized {
            "Restore window"
        } else {
            "Maximize window"
        },
        if maximized {
            &icons.window_restore
        } else {
            &icons.window_maximize
        },
        false,
    );
    let close = control(
        ui,
        close_rect,
        "gallery-window-close",
        "Close window",
        &icons.close,
        true,
    );

    ui.painter()
        .with_clip_rect(drag_rect.shrink2(egui::vec2(ITEM, 0.0)))
        .text(
            egui::pos2(title_left, drag_rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            title_font,
            theme::text::NORMAL,
        );

    // Wayland needs the button-press serial while the implicit pointer grab is live.
    let menu_position = if drag.contains_pointer() {
        ui.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    ..
                } if drag.rect.contains(*pos) => Some(*pos),
                _ => None,
            })
        })
    } else {
        None
    };
    if let Some(position) = menu_position {
        Some(Action::ShowMenu(position))
    } else if title_double_clicked(ui, &drag) {
        Some(Action::ToggleMaximize)
    } else if drag.drag_started_by(egui::PointerButton::Primary) {
        Some(Action::Drag)
    } else if minimize.clicked() {
        Some(Action::Minimize)
    } else if maximize.clicked() {
        Some(Action::ToggleMaximize)
    } else if close.clicked() {
        Some(Action::Close)
    } else {
        None
    }
}

/// How wide the window's border is, laid inside the window over its panels.
pub(crate) const BORDER: f32 = 1.0;

/// Paint an inside stroke above every panel to separate overlapping windows.
fn outer_border(ctx: &egui::Context) {
    let layer = egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique((ctx.viewport_id(), "gallery-window-border")),
    );
    ctx.layer_painter(layer).rect_stroke(
        ctx.viewport_rect(),
        0.0,
        egui::Stroke::new(BORDER, theme::line::DIVIDER),
        egui::StrokeKind::Inside,
    );
}

/// Track title clicks ourselves: native dragging can prevent a backend
/// from feeding egui the first click of its built-in multi-click sequence,
/// which was the original maximize-toggle failure.
fn title_double_clicked(ui: &egui::Ui, response: &egui::Response) -> bool {
    let (primary_clicked, pointer) = ui.input(|input| {
        (
            input.pointer.button_clicked(egui::PointerButton::Primary),
            input.pointer.interact_pos(),
        )
    });
    let clicked = primary_clicked && pointer.is_some_and(|pointer| response.rect.contains(pointer));
    let clicked_elsewhere = primary_clicked && !clicked;
    let key = egui::Id::unique((ui.ctx().viewport_id(), "previous-title-click"));
    if clicked_elsewhere {
        ui.data_mut(|data| data.remove_temp::<TitleClick>(key));
        return false;
    }
    if !clicked {
        return false;
    }

    let (time, position) = ui.input(|input| {
        (
            input.time,
            input
                .pointer
                .interact_pos()
                .unwrap_or(response.rect.center()),
        )
    });
    let previous = ui.data_mut(|data| data.get_temp::<TitleClick>(key));
    let double = previous.is_some_and(|previous| {
        time - previous.time <= DOUBLE_CLICK_DELAY
            && position.distance(previous.position) <= DOUBLE_CLICK_DISTANCE
    });
    ui.data_mut(|data| {
        if double {
            data.remove_temp::<TitleClick>(key);
        } else {
            data.insert_temp(key, TitleClick { time, position });
        }
    });
    double
}

fn control(
    ui: &egui::Ui,
    rect: egui::Rect,
    id: &str,
    label: &str,
    icon: &crate::svg::Icon,
    danger: bool,
) -> egui::Response {
    let hot = if danger {
        theme::accent::DANGER
    } else {
        theme::state::HOVER
    };
    crate::chrome::IconCell::new(icon, label)
        .id_salt(id)
        .fill(Some(theme::surface::TITLE_BAR), hot)
        .ink(theme::text::FAINT, theme::text::NORMAL)
        .show_at(ui, rect)
        .on_hover_text(label)
}

/// What a reader asked of [`type_scale`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum TypeScale {
    To(f32),
    /// Back to what the catalog sets.
    Catalogs,
}

/// What [`type_scale`] shows: the scale prose is read at,
/// and whether the reader chose it over the catalog's own.
#[derive(Clone, Copy)]
pub(crate) struct Reads {
    pub(crate) scale: f32,
    pub(crate) chosen: bool,
}

/// The reader's control over prose's type: the tenths of `range`, larger to the right.
/// A size of the reader's own reads as a link, and a click on it goes back to the catalog's.
/// With what was asked, the place it took in the bar.
pub(crate) fn type_scale(
    ui: &mut egui::Ui,
    icons: &Icons,
    Reads { scale, chosen }: Reads,
    range: &std::ops::RangeInclusive<f32>,
) -> (Option<TypeScale>, egui::Rect) {
    let tenths = |scale: f32| (scale * 10.0).round();
    let last = tenths(*range.end());
    let scales: Vec<f32> = std::iter::successors(Some(tenths(*range.start())), |at| Some(at + 1.0))
        .take_while(|at| *at <= last)
        .map(|at| at / 10.0)
        .collect();
    let percent = |scale: f32| format!("{:.0}%", scale * 100.0);
    let steps: Vec<String> = scales.iter().copied().map(percent).collect();
    let off = |step: &f32| (step - scale).abs();
    let nearest = scales
        .iter()
        .enumerate()
        .min_by(|(_, one), (_, other)| off(one).total_cmp(&off(other)));
    let shown = crate::stepped::Stepped {
        icon: &icons.type_size,
        sets: "Prose size",
        steps: &steps,
        at: nearest.map_or(0, |(at, _)| at),
        reads: &percent(scale),
        hint: if chosen {
            "Prose type size, your own. Click the size, or double-click the slider, for the catalog's."
        } else {
            "Prose type size, the catalog's own."
        },
        held: "Prose is at the catalog's own size while a play runs.",
        back: chosen.then_some("The catalog's prose size"),
    }
    .show(ui);
    debug_assert!(
        shown.rect.width() <= TYPE_SCALE_W,
        "the window's least width counts the type scale as {TYPE_SCALE_W} wide at most, not {}",
        shown.rect.width()
    );
    let asked = shown.asked.map(|asked| match asked {
        crate::stepped::Asked::Step(at) => TypeScale::To(scales[at]),
        crate::stepped::Asked::Back => TypeScale::Catalogs,
    });
    (asked, shown.rect)
}

/// Translate one chrome action into the native viewport operation it represents.
pub(crate) fn apply(
    ctx: &egui::Context,
    action: Option<Action>,
    maximized: bool,
    show_menu: impl FnOnce(winit::dpi::PhysicalPosition<f64>),
) {
    let Some(action) = action else {
        return;
    };
    let command = match action {
        Action::Drag => {
            hand_over(ctx, egui::ViewportCommand::StartDrag);
            return;
        }
        Action::ShowMenu(position) => {
            // A discarded layout pass replays
            // the same input; dispatch at most once.
            let key = egui::Id::unique((ctx.viewport_id(), "gallery-window-menu-pass"));
            let frame = ctx.cumulative_frame_nr();
            let already_sent = ctx.data_mut(|data| {
                let previous = data.get_temp::<u64>(key);
                data.insert_temp(key, frame);
                previous == Some(frame)
            });
            if !already_sent {
                // egui points include UI zoom as well as the native display scale.
                let scale = f64::from(ctx.pixels_per_point());
                show_menu(winit::dpi::PhysicalPosition::new(
                    f64::from(position.x) * scale,
                    f64::from(position.y) * scale,
                ));
            }
            return;
        }
        Action::Minimize => egui::ViewportCommand::Minimized(true),
        Action::ToggleMaximize => egui::ViewportCommand::Maximized(!maximized),
        Action::Close => egui::ViewportCommand::Close,
    };
    ctx.send_viewport_cmd(command);
}

/// The inside of a window of the shell's own beside its main one, decorationless as that is:
/// the shell's look, gallery's title bar over `body`, and the bar's drag, maximize and edge resize.
/// Whether it was asked to close, by its bar or the window manager, and what `body` gave back.
pub(crate) fn shell_window<R>(
    ui: &mut egui::Ui,
    fallback_title: &str,
    window_icon: Option<&egui::TextureHandle>,
    icons: &Icons,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> (bool, R) {
    let (title, maximized) = state(ui.ctx(), fallback_title);
    let _look = theme::chrome(ui);
    let mut action = None;
    let inner = egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(theme::surface::PANEL))
        .show(ui, |ui| {
            action = egui::Panel::top(ui.scope_id().with("gallery-window-titlebar"))
                .exact_size(TITLE_BAR_H)
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    title_bar(ui, &title, maximized, window_icon, icons)
                })
                .inner;
            body(ui)
        })
        .inner;
    // eframe exposes no native window handle
    // to a viewport beside the main one.
    apply(ui.ctx(), action, maximized, |_| {});
    resize(ui.ctx());
    let closed =
        action == Some(Action::Close) || ui.input(|input| input.viewport().close_requested());
    (closed, inner)
}

pub(crate) fn state(ctx: &egui::Context, fallback_title: &str) -> (String, bool) {
    ctx.input(|input| {
        (
            input
                .viewport()
                .title
                .clone()
                .unwrap_or_else(|| fallback_title.to_owned()),
            input.viewport().maximized.unwrap_or(false),
        )
    })
}

/// Give a decorationless window compositor-managed
/// resize handles, and a grip in its corner.
#[cfg(not(target_os = "macos"))]
pub(crate) fn resize(ctx: &egui::Context) {
    if !sized_by_hand(ctx) {
        return;
    }
    let bounds = ctx.viewport_rect();
    let target = ctx
        .pointer_hover_pos()
        .and_then(|pointer| resize_target(bounds, pointer));
    let on_corner =
        target.is_some_and(|(direction, _)| direction == egui::ResizeDirection::SouthEast);
    corner_grip(ctx, on_corner);
    let Some((direction, cursor)) = target else {
        return;
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|input| input.pointer.primary_pressed()) {
        hand_over(ctx, egui::ViewportCommand::BeginResize(direction));
    }
}

/// Whether the window has a size of its own to change:
/// neither maximized nor fullscreen.
fn sized_by_hand(ctx: &egui::Context) -> bool {
    ctx.input(|input| {
        !input.viewport().maximized.unwrap_or(false)
            && !input.viewport().fullscreen.unwrap_or(false)
    })
}

/// The window's inner size `by` points wider,
/// up to its monitor's width where that is known.
/// `None` where it can't grow: maximized, fullscreen,
/// or as wide as the monitor already.
///
/// It grows rightwards and is never moved: egui knows the monitor's size
/// but not where it is on the desktop, so a move could land on another monitor.
pub(crate) fn widened(ctx: &egui::Context, by: f32) -> Option<egui::Vec2> {
    if !sized_by_hand(ctx) {
        return None;
    }
    let size = ctx.viewport_rect().size();
    let widest = ctx
        .input(|input| input.viewport().monitor_size)
        .map_or(f32::INFINITY, |monitor| monitor.x);
    let width = (size.x + by).min(widest);
    (width > size.x + 0.5).then(|| egui::vec2(width, size.y))
}

/// Send `command`, which gives the window's pointer
/// to the compositor to move or resize it by.
///
/// A compositor may keep the button's release from the window
/// (KDE Plasma 6: <https://github.com/storytold/photocraft/pull/2205>),
/// so egui holds the button down after, a drag that hovers nothing else,
/// until a click: on GNOME too, no hover cursor showed until one.
///
/// [`GrabReleased`] makes that release up once the pointer comes back.
fn hand_over(ctx: &egui::Context, command: egui::ViewportCommand) {
    ctx.add_plugin(GrabReleased);
    let key = handed_over(ctx.viewport_id());
    ctx.data_mut(|data| data.insert_temp(key, Grab::Taken));
    ctx.send_viewport_cmd(command);
}

fn handed_over(viewport: egui::ViewportId) -> egui::Id {
    egui::Id::unique((viewport, "gallery-window-handed-over"))
}

/// Where a pointer handed to the compositor is.
#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Taken,
    /// It has left the window: the compositor's grab is on.
    Gone,
}

/// Makes up the primary release a compositor kept,
/// before the pointer's first move back into a window
/// it was [handed over](hand_over) from.
///
/// Any primary press or release the window does get ends
/// the hand-over with nothing made up, so a release
/// is never doubled into a click.
///
/// It waits for the pointer to leave first, so a slider
/// still held outside the window stays held.
struct GrabReleased;

impl egui::Plugin for GrabReleased {
    fn debug_name(&self) -> &'static str {
        "gallery::GrabReleased"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let key = handed_over(input.viewport_id);
        let Some(mut grab) = ctx.data(|data| data.get_temp::<Grab>(key)) else {
            return;
        };
        let compositors_own = input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    ..
                }
            )
        });
        if compositors_own {
            ctx.data_mut(|data| data.remove::<Grab>(key));
            return;
        }
        let (held, modifiers) = ctx.input_for(input.viewport_id, |state| {
            (state.pointer.primary_down(), state.modifiers)
        });
        let mut back = None;
        for (at, event) in input.events.iter().enumerate() {
            match event {
                egui::Event::PointerGone => grab = Grab::Gone,
                egui::Event::PointerMoved(pos) if grab == Grab::Gone => {
                    back = Some((at, *pos));
                    break;
                }
                _ => {}
            }
        }
        let Some((at, pos)) = back else {
            ctx.data_mut(|data| data.insert_temp(key, grab));
            return;
        };
        ctx.data_mut(|data| data.remove::<Grab>(key));
        if held {
            input.events.insert(
                at,
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers,
                },
            );
        }
    }
}

/// Diagonal hatching in the window's bottom-right corner,
/// over every panel, as egui marks a resizable window's corner;
/// `lit` while the pointer is on that corner.
#[cfg(any(test, not(target_os = "macos")))]
fn corner_grip(ctx: &egui::Context, lit: bool) {
    /// How far each hatch reaches up and left from the corner they share,
    /// and how far that corner sits in from the border.
    const HATCHES: [f32; 3] = [2.0, 6.0, 10.0];
    const INSET: f32 = 2.0;
    let layer = egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique((ctx.viewport_id(), "gallery-window-grip")),
    );
    let color = if lit {
        theme::text::FAINT
    } else {
        theme::line::CONTROL_EDGE
    };
    let stroke = egui::Stroke::new(1.0, color);
    let corner = ctx.viewport_rect().max - egui::Vec2::splat(BORDER + INSET);
    let painter = ctx.layer_painter(layer);
    for reach in HATCHES {
        painter.line_segment(
            [
                corner - egui::vec2(reach, 0.0),
                corner - egui::vec2(0.0, reach),
            ],
            stroke,
        );
    }
}

/// Cocoa retains native borderless resize handling;
/// its programmatic drag-resize API is unsupported.
#[cfg(target_os = "macos")]
pub(crate) fn resize(_ctx: &egui::Context) {}

fn controls_rect(bounds: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(
            (bounds.right() - ACTIONS_W).max(bounds.left()),
            bounds.top(),
        ),
        egui::pos2(
            bounds.right(),
            (bounds.top() + TITLE_BAR_H).min(bounds.bottom()),
        ),
    )
}

#[cfg(any(test, not(target_os = "macos")))]
fn resize_target(
    bounds: egui::Rect,
    pointer: egui::Pos2,
) -> Option<(egui::ResizeDirection, egui::CursorIcon)> {
    let target = edge_resize_target(bounds, pointer)?;
    if controls_rect(bounds).contains(pointer) && target.0 != egui::ResizeDirection::NorthEast {
        return None;
    }
    Some(target)
}

#[cfg(any(test, not(target_os = "macos")))]
fn edge_resize_target(
    bounds: egui::Rect,
    pointer: egui::Pos2,
) -> Option<(egui::ResizeDirection, egui::CursorIcon)> {
    let left = pointer.x <= bounds.left() + EDGE_W;
    let right = pointer.x >= bounds.right() - EDGE_W;
    let top = pointer.y <= bounds.top() + EDGE_W;
    let bottom = pointer.y >= bounds.bottom() - EDGE_W;
    let near_left = pointer.x <= bounds.left() + CORNER_W;
    let near_right = pointer.x >= bounds.right() - CORNER_W;
    let near_top = pointer.y <= bounds.top() + CORNER_W;
    let near_bottom = pointer.y >= bounds.bottom() - CORNER_W;
    match (near_left, near_right, near_top, near_bottom) {
        (true, _, true, _) => Some((
            egui::ResizeDirection::NorthWest,
            egui::CursorIcon::ResizeNorthWest,
        )),
        (_, true, true, _) => Some((
            egui::ResizeDirection::NorthEast,
            egui::CursorIcon::ResizeNorthEast,
        )),
        (true, _, _, true) => Some((
            egui::ResizeDirection::SouthWest,
            egui::CursorIcon::ResizeSouthWest,
        )),
        (_, true, _, true) => Some((
            egui::ResizeDirection::SouthEast,
            egui::CursorIcon::ResizeSouthEast,
        )),
        _ if top => Some((egui::ResizeDirection::North, egui::CursorIcon::ResizeNorth)),
        _ if bottom => Some((egui::ResizeDirection::South, egui::CursorIcon::ResizeSouth)),
        _ if left => Some((egui::ResizeDirection::West, egui::CursorIcon::ResizeWest)),
        _ if right => Some((egui::ResizeDirection::East, egui::CursorIcon::ResizeEast)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use egui_kittest::kittest::Queryable as _;

    use super::*;

    const BOUNDS: egui::Rect =
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(200.0, 120.0));

    #[test]
    fn what_opens_over_a_window_beside_the_main_one_has_the_shells_look() {
        let icons = Icons::load();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let popups = |ui: &mut egui::Ui| ui.global_style().visuals.window_fill;
            let (_, fill) = shell_window(ui, "Performance", None, &icons, popups);
            assert_eq!(fill, theme::surface::RAISED);
        });
        output.textures_delta.clear();
    }

    #[test]
    fn corners_take_precedence_over_edges() {
        assert_eq!(
            resize_target(BOUNDS, egui::pos2(4.0, 8.0)),
            Some((
                egui::ResizeDirection::NorthWest,
                egui::CursorIcon::ResizeNorthWest
            ))
        );
        assert_eq!(
            resize_target(BOUNDS, egui::pos2(196.0, 112.0)),
            Some((
                egui::ResizeDirection::SouthEast,
                egui::CursorIcon::ResizeSouthEast
            ))
        );
    }

    #[test]
    fn top_right_corner_resizes_without_turning_close_into_an_edge() {
        assert_eq!(
            resize_target(BOUNDS, egui::pos2(196.0, 8.0)),
            Some((
                egui::ResizeDirection::NorthEast,
                egui::CursorIcon::ResizeNorthEast
            ))
        );
        assert_eq!(resize_target(BOUNDS, egui::pos2(196.0, 20.0)), None);
        assert_eq!(resize_target(BOUNDS, egui::pos2(180.0, 4.0)), None);
    }

    #[test]
    fn center_is_not_a_resize_target() {
        assert_eq!(resize_target(BOUNDS, BOUNDS.center()), None);
    }

    #[test]
    fn controls_report_their_window_actions() {
        let actions = Rc::new(RefCell::new(Vec::new()));
        let observed = actions.clone();
        let icons = Icons::load();
        let mut harness = egui_kittest::Harness::builder()
            .with_step_dt(0.01)
            .build_ui(move |ui| {
                if let Some(action) = title_bar(ui, "gallery", false, None, &icons) {
                    observed.borrow_mut().push(action);
                }
            });

        for label in ["Minimize window", "Maximize window", "Close window"] {
            harness.get_by_label(label).click();
            harness.step();
        }

        assert_eq!(
            *actions.borrow(),
            vec![Action::Minimize, Action::ToggleMaximize, Action::Close]
        );
    }

    #[test]
    fn the_maximize_control_stays_one_widget_whichever_way_it_reads() {
        use kittest::NodeT as _;

        let icons = Icons::load();
        let mut harness = egui_kittest::Harness::new_ui_state(
            move |ui, maximized: &mut bool| {
                title_bar(ui, "gallery", *maximized, None, &icons);
            },
            false,
        );
        harness.run();
        let maximize = harness
            .get_by_label("Maximize window")
            .accesskit_node()
            .id();
        *harness.state_mut() = true;
        harness.run();
        assert_eq!(
            harness.get_by_label("Restore window").accesskit_node().id(),
            maximize,
            "its label changed, the widget did not"
        );
    }

    #[test]
    fn a_bar_holding_more_than_it_has_room_for_keeps_a_stub_of_its_title_to_be_dragged_by() {
        let icons = Icons::load();
        let took = Rc::new(std::cell::Cell::new(egui::Rect::NOTHING));
        let placed = took.clone();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(MIN_WIDTH, 200.0))
            .build_ui(move |ui| {
                title_bar_with(
                    ui,
                    "a title a good deal longer than its stub",
                    false,
                    None,
                    &icons,
                    |ui| {
                        let reads = Reads {
                            scale: 1.0,
                            chosen: false,
                        };
                        let (_, took) = type_scale(ui, &icons, reads, &(0.8..=1.5));
                        placed.set(took);
                        // More than the bar has left beside the type scale.
                        ui.allocate_exact_size(egui::vec2(300.0, 10.0), egui::Sense::hover());
                    },
                );
            });
        harness.run_steps(2);
        let drag = harness.get_by_label("Window title bar").rect();
        assert!(
            drag.width() >= TITLE_LEAST,
            "room to drag the window by, clear of its {EDGE_W}-point resize edge: {drag:?}"
        );
        let took = took.get();
        assert!(
            drag.right() <= took.left() && took.right() <= MIN_WIDTH - ACTIONS_W,
            "and the type scale whole between it and the window's buttons: {drag:?} {took:?}"
        );
    }

    #[test]
    fn catalog_icon_controls_live_in_the_title_bar_without_becoming_drag_targets() {
        let selected = Rc::new(RefCell::new(0));
        let observed = selected.clone();
        let actions = Rc::new(RefCell::new(Vec::new()));
        let observed_actions = actions.clone();
        let icons = Icons::load();
        let mut knobs = vec![
            crate::KnobState::IconButtons {
                label: "Theme".to_owned(),
                value: 0,
                options: vec!["Light".to_owned(), "Dark".to_owned()],
                icons: vec![
                    crate::Icon::from_svg(include_bytes!("../template/assets/theme-light.svg")),
                    crate::Icon::from_svg(include_bytes!("../template/assets/theme-dark.svg")),
                ],
            },
            crate::KnobState::IconButtons {
                label: "Language".to_owned(),
                value: 0,
                options: vec!["English".to_owned(), "Finnish".to_owned()],
                icons: vec![
                    crate::Icon::from_svg(include_bytes!(
                        "../template/assets/language-english.svg"
                    )),
                    crate::Icon::from_svg(include_bytes!(
                        "../template/assets/language-finnish.svg"
                    )),
                ],
            },
        ];
        let pixels_per_point = 2.0;
        let mut harness = egui_kittest::Harness::builder()
            .with_pixels_per_point(pixels_per_point)
            .build_ui(move |ui| {
                let action = title_bar_with(ui, "gallery", false, None, &icons, |ui| {
                    crate::knobs::render_global_toolbar(ui, &mut knobs);
                });
                let crate::KnobState::IconButtons { value, .. } = &knobs[0] else {
                    unreachable!()
                };
                *observed.borrow_mut() = *value;
                if let Some(action) = action {
                    observed_actions.borrow_mut().push(action);
                }
            });

        let title = harness.get_by_label("Window title bar").rect();
        let mut previous_x = f32::NEG_INFINITY;
        let mut controls = Vec::new();
        for label in [
            "Theme: Light",
            "Theme: Dark",
            "Language: English",
            "Language: Finnish",
        ] {
            let rect = harness.get_by_label(label).rect();
            assert!(
                rect.min.y >= title.min.y && rect.max.y <= title.max.y,
                "{label} should be inside the window decoration: {rect:?}"
            );
            assert!(
                !title.contains(rect.center()),
                "{label} must not overlap the native drag target"
            );
            assert!(
                rect.center().x > previous_x,
                "global controls should retain their declared left-to-right order"
            );
            previous_x = rect.center().x;
            controls.push((label, rect));
        }
        for pair in [
            controls[0..2].try_into().unwrap(),
            controls[2..4].try_into().unwrap(),
        ] {
            let [(left_label, left), (right_label, right)] = pair;
            assert!(
                (right.left() - left.right()) * pixels_per_point <= 2.0,
                "{left_label} and {right_label} should have at most a 2px inner gap"
            );
        }
        for hidden in ["Theme", "Light", "Dark", "Language", "English", "Finnish"] {
            assert!(
                !harness.output().shapes.iter().any(|shape| {
                    matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == hidden)
                }),
                "{hidden} should be a tooltip, not title-bar text"
            );
        }

        harness.get_by_label("Theme: Light").hover();
        harness.run();
        assert!(
            harness.output().shapes.iter().any(
                |shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Theme: Light")
            ),
            "hovering an icon should paint its label as a tooltip"
        );

        harness.get_by_label("Theme: Dark").click();
        harness.step();
        assert_eq!(*selected.borrow(), 1);
        assert!(actions.borrow().is_empty());
    }

    #[test]
    fn double_clicking_the_title_reports_toggle_maximize() {
        let actions = Rc::new(RefCell::new(Vec::new()));
        let observed = actions.clone();
        let icons = Icons::load();
        let mut harness = egui_kittest::Harness::builder()
            .with_step_dt(0.01)
            .build_ui(move |ui| {
                if let Some(action) = title_bar(ui, "gallery", false, None, &icons) {
                    observed.borrow_mut().push(action);
                }
            });

        harness.get_by_label("Window title bar").click();
        harness.step();
        harness.get_by_label("Window title bar").click();
        harness.step();

        assert!(
            actions.borrow().contains(&Action::ToggleMaximize),
            "observed actions: {:?}",
            actions.borrow()
        );
    }

    #[test]
    fn dragging_the_title_reports_native_drag() {
        let actions = Rc::new(RefCell::new(Vec::new()));
        let observed = actions.clone();
        let icons = Icons::load();
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            if let Some(action) = title_bar(ui, "gallery", false, None, &icons) {
                observed.borrow_mut().push(action);
            }
        });

        let center = harness.get_by_label("Window title bar").rect().center();
        harness.drag_at(center);
        harness.hover_at(center + egui::vec2(10.0, 0.0));
        harness.step();

        assert!(actions.borrow().contains(&Action::Drag));
    }

    fn secondary_button(harness: &mut egui_kittest::Harness<'_>, pos: egui::Pos2, pressed: bool) {
        harness.input_mut().events.extend([
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        harness.step();
    }

    #[test]
    fn title_menu_dispatches_on_press_once_at_display_and_zoom_scaled_position() {
        let positions = Rc::new(RefCell::new(Vec::new()));
        let observed = positions.clone();
        let icons = Icons::load();
        let mut harness = egui_kittest::Harness::builder()
            .with_pixels_per_point(1.5)
            .build_ui(move |ui| {
                let action = title_bar(ui, "gallery", false, None, &icons);
                apply(ui.ctx(), action, false, |position| {
                    observed.borrow_mut().push(position);
                });
            });
        harness.ctx.set_zoom_factor(1.25);
        harness.run();

        let title = harness.get_by_label("Window title bar").rect().center();
        let expected = winit::dpi::PhysicalPosition::new(
            f64::from(title.x) * 1.5 * 1.25,
            f64::from(title.y) * 1.5 * 1.25,
        );
        secondary_button(&mut harness, title, true);
        assert_eq!(*positions.borrow(), vec![expected]);
        harness.step();
        secondary_button(&mut harness, title, false);
        assert_eq!(*positions.borrow(), vec![expected]);

        secondary_button(&mut harness, title, true);
        assert_eq!(*positions.borrow(), vec![expected, expected]);
        secondary_button(&mut harness, title, false);

        for label in ["Minimize window", "Maximize window", "Close window"] {
            let button = harness.get_by_label(label).rect().center();
            secondary_button(&mut harness, button, true);
            secondary_button(&mut harness, button, false);
        }
        secondary_button(&mut harness, title + egui::vec2(0.0, 60.0), true);
        assert_eq!(*positions.borrow(), vec![expected, expected]);
    }

    #[test]
    fn discarded_pass_does_not_open_the_window_menu_twice() {
        let ctx = egui::Context::default();
        let mut calls = 0;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            apply(
                ui.ctx(),
                Some(Action::ShowMenu(egui::pos2(10.0, 14.0))),
                false,
                |_| calls += 1,
            );
            if ui.ctx().current_pass_index() == 0 {
                ui.ctx().request_discard("test menu replay");
            }
        });
        assert_eq!(output.platform_output.num_completed_passes, 2);
        assert_eq!(calls, 1);
        output.textures_delta.clear();
    }

    #[test]
    fn title_and_controls_advertise_their_distinct_pointer_actions() {
        let icons = Icons::load();
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            title_bar(ui, "gallery", false, None, &icons);
        });

        let title = harness.get_by_label("Window title bar").rect().center();
        harness.hover_at(title);
        harness.step();
        assert_eq!(
            harness.output().platform_output.cursor_icon,
            egui::CursorIcon::Grab
        );

        let close = harness.get_by_label("Close window").rect().center();
        harness.hover_at(close);
        harness.step();
        assert_eq!(
            harness.output().platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
    }

    #[test]
    fn maximized_window_exposes_restore_instead_of_maximize() {
        let icons = Icons::load();
        let harness = egui_kittest::Harness::new_ui(move |ui| {
            title_bar(ui, "gallery", true, None, &icons);
        });

        harness.get_by_label("Restore window");
        assert!(harness.query_by_label("Maximize window").is_none());
    }

    #[test]
    fn native_focus_does_not_change_custom_chrome() {
        fn paints(harness: &egui_kittest::Harness<'_>, color: egui::Color32) -> bool {
            harness
                .output()
                .shapes
                .iter()
                .any(|shape| matches!(&shape.shape, egui::Shape::Rect(rect) if rect.fill == color))
        }

        let icons = Icons::load();
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            title_bar(ui, "gallery", false, None, &icons);
        });
        harness.input_mut().focused = false;
        harness
            .input_mut()
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .focused = Some(false);
        harness.step();

        assert!(paints(&harness, theme::surface::TITLE_BAR));
        assert!(paints_border(&harness, theme::line::DIVIDER));
    }

    #[test]
    fn a_release_is_made_up_once_and_never_beside_the_compositors_own() {
        const AT: egui::Pos2 = egui::pos2(10.0, 10.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: AT,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Each pass on its own input: the pointer moves in,
        // presses and is handed over, leaves, and comes
        // back with `back`.
        //
        // How many releases egui took in that last pass.
        let releases = |back: Vec<egui::Event>| {
            let ctx = egui::Context::default();
            let passes = [
                (vec![egui::Event::PointerMoved(AT)], false),
                (vec![button(true)], true),
                (vec![egui::Event::PointerGone], false),
                (back, false),
            ];
            for (events, hands_over) in passes {
                let input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| {
                    if hands_over {
                        hand_over(ui.ctx(), egui::ViewportCommand::StartDrag);
                    }
                })
                .drop_without_applying_deltas();
            }
            ctx.input(|input| {
                input
                    .raw
                    .events
                    .iter()
                    .filter(|event| {
                        matches!(event, egui::Event::PointerButton { pressed: false, .. })
                    })
                    .count()
            })
        };
        assert_eq!(releases(vec![egui::Event::PointerMoved(AT)]), 1, "made up");
        assert_eq!(
            releases(vec![egui::Event::PointerMoved(AT), button(false)]),
            1,
            "the compositor's own, alone"
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_resizable_window_marks_its_corner_and_lights_it_under_the_pointer() {
        fn hatches(harness: &egui_kittest::Harness<'_>, color: egui::Color32) -> usize {
            harness
                .output()
                .shapes
                .iter()
                .filter(|shape| {
                    matches!(&shape.shape, egui::Shape::LineSegment { stroke, .. }
                        if stroke.color == color)
                })
                .count()
        }

        let mut harness = egui_kittest::Harness::new_ui(|ui| resize(ui.ctx()));
        harness.step();
        assert_eq!(hatches(&harness, theme::line::CONTROL_EDGE), 3);

        let corner = harness.ctx.viewport_rect().max - egui::Vec2::splat(2.0);
        harness.hover_at(corner);
        harness.step();
        assert_eq!(
            hatches(&harness, theme::text::FAINT),
            3,
            "lit on the corner"
        );

        harness
            .input_mut()
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .maximized = Some(true);
        harness.step();
        assert_eq!(
            hatches(&harness, theme::line::CONTROL_EDGE) + hatches(&harness, theme::text::FAINT),
            0,
            "none where the window can't be resized"
        );
    }

    #[test]
    fn a_window_widens_up_to_its_monitor_and_not_while_maximized() {
        type Widened = (f32, Option<egui::Vec2>);
        fn set(
            harness: &mut egui_kittest::Harness<'_, Widened>,
            by: f32,
            change: impl FnOnce(&mut egui::ViewportInfo),
        ) -> Option<egui::Vec2> {
            change(
                harness
                    .input_mut()
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default(),
            );
            harness.state_mut().0 = by;
            harness.step();
            harness.state().1
        }
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 600.0))
            .build_ui_state(
                |ui, (by, widened_to): &mut Widened| *widened_to = widened(ui.ctx(), *by),
                (100.0, None),
            );

        let grown = |width| Some(egui::vec2(width, 600.0));
        assert_eq!(
            set(&mut harness, 100.0, |_| {}),
            grown(900.0),
            "nothing known"
        );
        assert_eq!(
            set(&mut harness, 100.0, |viewport| {
                viewport.monitor_size = Some(egui::vec2(850.0, 1000.0));
            }),
            grown(850.0),
            "as wide as the monitor"
        );
        assert_eq!(
            set(&mut harness, 100.0, |viewport| {
                viewport.monitor_size = Some(egui::vec2(800.0, 1000.0));
            }),
            None,
            "already as wide as the monitor"
        );

        assert_eq!(
            set(&mut harness, 1000.0, |viewport| {
                viewport.monitor_size = Some(egui::vec2(1920.0, 1080.0));
            }),
            grown(1800.0),
            "a wide monitor leaves the whole of the room"
        );
        assert_eq!(
            set(&mut harness, 100.0, |viewport| {
                viewport.monitor_size = None;
                viewport.maximized = Some(true);
            }),
            None,
            "maximized"
        );
    }

    fn paints_border(harness: &egui_kittest::Harness<'_>, color: egui::Color32) -> bool {
        harness.output().shapes.iter().any(|shape| {
            matches!(
                &shape.shape,
                egui::Shape::Rect(rect)
                    if rect.stroke.color == color
                        && rect.stroke.width == 1.0
                        && rect.rect == harness.ctx.viewport_rect()
            )
        })
    }

    #[test]
    fn title_icon_is_painted_only_when_supplied() {
        fn paints_icon(supplied: bool) -> bool {
            let texture_id = Rc::new(RefCell::new(None));
            let observed = texture_id.clone();
            let icons = Icons::load();
            let mut texture = None;
            let harness = egui_kittest::Harness::new_ui(move |ui| {
                let texture = texture.get_or_insert_with(|| {
                    ui.ctx().load_texture(
                        "consumer-window-icon",
                        egui::ColorImage::new([1, 1], vec![egui::Color32::WHITE]),
                        egui::TextureOptions::LINEAR,
                    )
                });
                *observed.borrow_mut() = Some(texture.id());
                title_bar(ui, "gallery", false, supplied.then_some(texture), &icons);
            });
            let texture_id = texture_id.borrow().expect("loaded icon texture");
            harness.output().shapes.iter().any(|shape| {
                matches!(
                    &shape.shape,
                    egui::Shape::Mesh(mesh) if mesh.texture_id == texture_id
                )
            })
        }

        assert!(!paints_icon(false));
        assert!(paints_icon(true));
    }
}
