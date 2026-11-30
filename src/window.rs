//! Gallery-owned native-window chrome: title-bar controls and borderless resize hit targets.

use crate::{HAIRLINE, HEADER_BG, Icons, MUTED, PANEL_BG};

pub(crate) const TITLE_BAR_H: f32 = 28.0;
const ACTION_W: f32 = 32.0;
const ACTIONS_W: f32 = ACTION_W * 3.0;
const ICON_SIZE: f32 = 12.0;
const TITLE_ICON_SIZE: f32 = 16.0;
const TITLE_ICON_GAP: f32 = 6.0;
/// How wide [`type_scale`] is, its frame counted.
const TYPE_SCALE_W: f32 = 104.0;
/// The least of a title the bar keeps, and so the least it is dragged by.
const TITLE_LEAST: f32 = 48.0;
/// The narrowest a window holds its icon, that much of its title,
/// its type scale and its buttons whole.
pub(crate) const MIN_WIDTH: f32 =
    8.0 + TITLE_ICON_SIZE + TITLE_ICON_GAP + TITLE_LEAST + 12.0 + TYPE_SCALE_W + 4.0 + ACTIONS_W;
/// The least a window is, in points.
pub(crate) const MIN_SIZE: egui::Vec2 = egui::vec2(MIN_WIDTH, 4.0 * TITLE_BAR_H);
const EDGE_W: f32 = 6.0;
const CORNER_W: f32 = 12.0;
const DOUBLE_CLICK_DELAY: f64 = 0.3;
const DOUBLE_CLICK_DISTANCE: f32 = 6.0;
const CLOSE_HOVER: egui::Color32 = egui::Color32::from_rgb(0xC4, 0x2B, 0x1C);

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
    ui.painter().rect_filled(rect, 0.0, PANEL_BG);
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        egui::Stroke::new(1.0, HAIRLINE),
    );

    let controls = controls_rect(rect);
    let mut title_left = rect.left() + 8.0;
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

    let title_font = egui::FontId::proportional(11.0);
    let title_width = ui
        .painter()
        .layout_no_wrap(title.to_owned(), title_font.clone(), egui::Color32::WHITE)
        .size()
        .x;
    // The title gives way to what the bar holds, down to a stub of it:
    // the title's place is also what the window is dragged by.
    let kept = title_width.min(TITLE_LEAST) + 12.0;
    let toolbar_left = (title_left + kept).min(controls.left() - 4.0);
    let toolbar_rect = egui::Rect::from_min_max(
        egui::pos2(toolbar_left, rect.top()),
        egui::pos2(controls.left() - 4.0, rect.bottom()),
    );
    let contents_left = if let Some(add_contents) = add_contents {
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
        egui::pos2((contents_left - 4.0).max(rect.left()), rect.bottom()),
    );
    let drag = ui
        .interact(
            drag_rect,
            ui.make_persistent_id("gallery-window-drag"),
            egui::Sense::click_and_drag(),
        )
        .on_hover_and_drag_cursor(egui::CursorIcon::Grab);
    drag.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Window title bar")
    });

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
        &icons.window_close,
        true,
    );

    ui.painter()
        .with_clip_rect(drag_rect.shrink2(egui::vec2(8.0, 0.0)))
        .text(
            egui::pos2(title_left, drag_rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            title_font,
            egui::Color32::WHITE,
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

/// Paint an inside stroke above every panel to separate overlapping windows.
fn outer_border(ctx: &egui::Context) {
    let layer = egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new((ctx.viewport_id(), "gallery-window-border")),
    );
    ctx.layer_painter(layer).rect_stroke(
        ctx.viewport_rect(),
        0.0,
        egui::Stroke::new(1.0, HAIRLINE),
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
    let key = egui::Id::new((ui.ctx().viewport_id(), "previous-title-click"));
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
    let response = ui.interact(rect, ui.make_persistent_id(id), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let fill = if response.is_pointer_button_down_on() || response.hovered() {
        if danger { CLOSE_HOVER } else { HEADER_BG }
    } else {
        PANEL_BG
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    icon.paint(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(ICON_SIZE)),
        if response.hovered() {
            egui::Color32::WHITE
        } else {
            MUTED
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// What a reader asked of [`type_scale`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum TypeScale {
    To(f32),
    /// Back to what the catalog sets.
    Catalogs,
}

/// The next tenth over `scale` when `larger`, else
/// the one under it; `None` where that leaves `range`.
pub(crate) fn type_step(
    scale: f32,
    larger: bool,
    range: &std::ops::RangeInclusive<f32>,
) -> Option<f32> {
    // Off a tenth by a float's error is still that tenth.
    const NEAR: f32 = 1e-3;
    let tenths = scale * 10.0;
    let next = if larger {
        (tenths + NEAR).floor() + 1.0
    } else {
        (tenths - NEAR).ceil() - 1.0
    } / 10.0;
    range.contains(&next).then_some(next)
}

/// What [`type_scale`] shows: the scale prose is read at,
/// and whether the reader chose it over the catalog's own.
#[derive(Clone, Copy)]
pub(crate) struct Reads {
    pub(crate) scale: f32,
    pub(crate) chosen: bool,
}

/// The reader's control over prose's type, in a frame of its own:
/// smaller, what it sizes and by how much, larger.
/// A click between the two goes back to the catalog's own.
pub(crate) fn type_scale(
    ui: &mut egui::Ui,
    icons: &Icons,
    Reads { scale, chosen }: Reads,
    range: &std::ops::RangeInclusive<f32>,
) -> Option<TypeScale> {
    /// Phosphor's regular strokes are a sixteenth of the icon wide:
    /// at 16 they are a whole pixel, and under it they are drawn as a blur.
    const GLYPH: f32 = 16.0;
    const SLOT: f32 = GLYPH + 6.0;
    /// As wide as the longest it reads, so a step moves nothing beside it.
    const PERCENT_WIDTH: f32 = 36.0;

    let step = |ui: &mut egui::Ui, larger: bool| {
        let (label, icon) = if larger {
            ("Larger prose", &icons.type_larger)
        } else {
            ("Smaller prose", &icons.type_smaller)
        };
        let next = type_step(scale, larger, range);
        let sense = if next.is_some() {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(SLOT), sense);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, next.is_some(), label)
        });
        let ink = match next {
            None => MUTED,
            Some(_) if response.hovered() => {
                let lit = ui.visuals().widgets.hovered.weak_bg_fill;
                ui.painter().rect_filled(rect, 0.0, lit);
                egui::Color32::WHITE
            }
            Some(_) => ui.visuals().strong_text_color(),
        };
        let drawn = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(GLYPH));
        icon.paint(ui.painter(), drawn, ink);
        let response = response.on_hover_text(label);
        let clicked = next.is_some() && response.on_hover_cursor(POINTING).clicked();
        next.filter(|_| clicked).map(TypeScale::To)
    };

    let frame = egui::Frame::new()
        .fill(HEADER_BG)
        .stroke(egui::Stroke::new(1.0, HAIRLINE));
    // No taller than its buttons: a frame left the bar's whole height fills it.
    // Its whole width, as a frame given less sets its content past the right edge.
    let hugging = egui::vec2(3.0 * SLOT + PERCENT_WIDTH, SLOT) + frame.total_margin().sum();
    debug_assert!(
        (hugging.x - TYPE_SCALE_W).abs() < 0.5,
        "the window's least width counts the type scale as {TYPE_SCALE_W} wide, not {}",
        hugging.x
    );
    // Left to right in a block of its own, so Tab walks it as it reads.
    let reading = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(hugging, reading, |ui| {
        frame
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let smaller = step(ui, false);
                // The icon and the size it reads are one button, and one stop for Tab.
                let read = format!("{:.0}%", scale * 100.0);
                let both = egui::vec2(SLOT + PERCENT_WIDTH, SLOT);
                let (rect, reset) = ui.allocate_exact_size(both, egui::Sense::click());
                let enabled = ui.is_enabled();
                reset.widget_info(|| {
                    let label = format!("Prose size {read}");
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label)
                });
                // The reader's own choice reads apart from the catalog's, which a click goes back to.
                let ink = if chosen {
                    ui.visuals().hyperlink_color
                } else {
                    ui.visuals().strong_text_color()
                };
                let (icon, percent) = rect.split_left_right_at_x(rect.left() + SLOT);
                let drawn = egui::Rect::from_center_size(icon.center(), egui::Vec2::splat(GLYPH));
                icons.type_size.paint(ui.painter(), drawn, ink);
                ui.painter().text(
                    percent.center(),
                    egui::Align2::CENTER_CENTER,
                    &read,
                    egui::FontId::proportional(12.0),
                    ink,
                );
                let reset = reset
                    .on_hover_cursor(POINTING)
                    .on_hover_text(if chosen {
                        "Prose type size, your own. Click for the catalog's."
                    } else {
                        "Prose type size, the catalog's own."
                    })
                    .on_disabled_hover_text("Prose is at the catalog's own size while a play runs.")
                    .clicked()
                    .then_some(TypeScale::Catalogs);
                let larger = step(ui, true);
                smaller.or(reset).or(larger)
            })
            .inner
    })
    .inner
}

const POINTING: egui::CursorIcon = egui::CursorIcon::PointingHand;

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
        Action::Drag => egui::ViewportCommand::StartDrag,
        Action::ShowMenu(position) => {
            // A discarded layout pass replays the same input; dispatch at most once.
            let key = egui::Id::new((ctx.viewport_id(), "gallery-window-menu-pass"));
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

/// Give a decorationless window compositor-managed resize handles.
#[cfg(not(target_os = "macos"))]
pub(crate) fn resize(ctx: &egui::Context) {
    let unavailable = ctx.input(|input| {
        input.viewport().maximized.unwrap_or(false) || input.viewport().fullscreen.unwrap_or(false)
    });
    if unavailable {
        return;
    }
    let Some(pointer) = ctx.pointer_hover_pos() else {
        return;
    };
    let bounds = ctx.viewport_rect();
    let Some((direction, cursor)) = resize_target(bounds, pointer) else {
        return;
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|input| input.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
    }
}

/// Cocoa retains native borderless resize handling; its programmatic drag-resize API is unsupported.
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
    fn a_type_step_is_the_next_tenth_and_stops_at_the_ranges_ends() {
        let range = 0.8..=1.5;
        let stepped = |scale, larger| type_step(scale, larger, &range);
        assert_eq!(
            (stepped(1.0, true), stepped(1.0, false)),
            (Some(1.1), Some(0.9))
        );
        assert_eq!(
            (stepped(1.25, true), stepped(1.25, false)),
            (Some(1.3), Some(1.2)),
            "from between two tenths, to the nearest either way"
        );
        assert_eq!(
            (stepped(1.5, true), stepped(0.8, false)),
            (None, None),
            "no further than the range"
        );
        let mut scale = 0.8;
        let mut walked = vec![scale];
        while let Some(next) = stepped(scale, true) {
            scale = next;
            walked.push(scale);
        }
        assert_eq!(
            walked,
            [0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.4, 1.5],
            "every tenth on the way up, none twice"
        );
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
    fn a_bar_holding_more_than_it_has_room_for_keeps_a_stub_of_its_title_to_be_dragged_by() {
        let icons = Icons::load();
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
                        type_scale(ui, &icons, reads, &(0.8..=1.5));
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
        let (smaller, larger) = (
            harness.get_by_label("Smaller prose").rect(),
            harness.get_by_label("Larger prose").rect(),
        );
        assert!(
            drag.right() <= smaller.left() && larger.right() <= MIN_WIDTH - ACTIONS_W,
            "and the type scale whole between it and the window's buttons: \
             {drag:?} {smaller:?} {larger:?}"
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

        assert!(paints(&harness, PANEL_BG));
        assert!(paints_border(&harness, HAIRLINE));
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
