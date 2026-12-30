//! The mark in the scenes panel's corner that Kotlin is in use,
//! and what it opens: what with, a reload and a restart.

use camino::Utf8PathBuf;
use egui::emath::GuiRounding as _;

use crate::{
    chrome::{Bar, hairline_across, hairline_down, tinted_icon_button},
    svg::Icons,
    theme::{line, size, space, text},
};

/// What the catalog's composables are drawn with.
pub(crate) struct About {
    pub(crate) jdk: Utf8PathBuf,
    /// Compose's version; `None` if the module didn't build.
    pub(crate) compose: Option<String>,
    /// The GPU, or that it is the CPU;
    /// `None` before the first composable is drawn.
    pub(crate) draws_on: Option<String>,
    pub(crate) jvm: Jvm,
}

pub(crate) enum Jvm {
    NotYet,
    /// It could not start.
    Failed,
    /// `None` if it can't say how it runs,
    /// as with its heap full.
    Running(Option<Running>),
}

/// A JVM as it runs.
pub(crate) struct Running {
    pub(crate) version: String,
    /// Bytes of its heap in use, and the most it may take.
    pub(crate) used: i64,
    pub(crate) most: i64,
}

/// What the mark can be asked for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Asked {
    /// The module, built again in the window as it is.
    Reload,
    Restart,
}

/// Which of them it has a button for.
#[derive(Clone, Copy)]
pub(crate) struct Offers {
    pub(crate) reload: bool,
    pub(crate) restart: bool,
}

/// The mark in the bottom right corner of `over`,
/// and what it was asked for, of what it `offers`.
pub(crate) fn render_mark(
    ui: &mut egui::Ui,
    over: egui::Rect,
    icons: &Icons,
    offers: Offers,
    about: impl FnOnce() -> About,
) -> Option<Asked> {
    let button = render_button(ui, over);
    let popup = egui::Popup::from_toggle_button_response(&button);
    render_opened(popup, icons, offers, about)
}

pub(crate) fn render_button(ui: &mut egui::Ui, over: egui::Rect) -> egui::Response {
    let words = egui::WidgetText::from("Kotlin").into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let padding = egui::vec2(space::ITEM, space::INLINE);
    let room = egui::vec2(size::ICON + space::INLINE, 0.0);
    let size = room + words.size() + 2.0 * padding;
    let corner = over.right_bottom() - egui::Vec2::splat(space::ITEM);
    let mark = egui::Rect::from_min_max(corner - size, corner);
    let button = ui.put(mark, |ui: &mut egui::Ui| {
        ui.spacing_mut().button_padding = padding;
        let logo = egui::IdSalt::new("logo");
        let room = egui::Atom::custom(logo, egui::Vec2::splat(size::ICON));
        let button = egui::Button::new((room, words)).gap(space::INLINE);
        let shown = button.atom_ui(ui);
        if let Some(rect) = shown.rect(logo) {
            paint_logo(ui.painter(), rect);
        }
        shown.response
    });
    let button = button.on_hover_cursor(egui::CursorIcon::PointingHand);
    button.on_hover_text("What composables are drawn with")
}

fn paint_logo(painter: &egui::Painter, rect: egui::Rect) {
    let (ctx, per_point) = (painter.ctx(), painter.pixels_per_point());
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few whole pixels"
    )]
    let side = (rect.width() * per_point).round().max(1.0) as u32;
    let rect = egui::Rect::from_min_size(
        rect.min.round_to_pixels(per_point),
        egui::Vec2::splat(side as f32 / per_point),
    );
    let id = egui::Id::unique(("gallery-kotlin-logo", side));
    let kept: Option<egui::TextureHandle> = ctx.data(|data| data.get_temp(id));
    let texture = kept.unwrap_or_else(|| {
        let options = egui::TextureOptions::NEAREST;
        let texture = ctx.load_texture("gallery-kotlin-logo", logo(side), options);
        ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    });
    let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    painter.image(texture.id(), rect, whole, egui::Color32::WHITE);
}

/// Kotlin's logo in its own gradient, as its terms ask:
/// <https://kotlinlang.org/docs/kotlin-brand-assets.html>.
/// An [`Icon`](crate::svg::Icon) has flat fills only.
fn logo(side: u32) -> egui::ColorImage {
    const LOGO: &[u8] = include_bytes!("../../assets/kotlin.svg");
    let logo = usvg::Tree::from_data(LOGO, &usvg::Options::default(), &usvg::Resolvers::default());
    let logo = logo.expect("an SVG of gallery's own");
    let mut drawn = tiny_skia::Pixmap::new(side, side).expect("a side of 1 or more");
    let fitted = tiny_skia::Transform::from_scale(
        side as f32 / logo.size().width(),
        side as f32 / logo.size().height(),
    );
    resvg::render(&logo, fitted, &mut drawn.as_mut());
    egui::ColorImage::from_rgba_premultiplied([side as usize; 2], drawn.data())
}

/// What the mark opens, in `popup`,
/// and what was asked for there.
pub(crate) fn render_opened(
    popup: egui::Popup<'_>,
    icons: &Icons,
    offers: Offers,
    about: impl FnOnce() -> About,
) -> Option<Asked> {
    // The header runs to the popup's edges.
    let frame = egui::Frame::popup(&popup.ctx().global_style()).inner_margin(0.0);
    popup
        .align(egui::RectAlign::TOP_START)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(frame)
        .show(|ui| render_about(ui, icons, &about(), offers))
        .and_then(|shown| shown.inner)
}

fn render_about(ui: &mut egui::Ui, icons: &Icons, about: &About, offers: Offers) -> Option<Asked> {
    /// Room for the header's title and a button.
    const LEAST: f32 = 230.0;
    /// And for the second.
    const ANOTHER: f32 = 125.0;
    /// Above, below and after the header's buttons.
    const AROUND: f32 = 5.0;
    let yet = || "nothing yet".to_owned();
    let jdk = match &about.jvm {
        Jvm::Running(Some(running)) => running.version.clone(),
        _ => about.jdk.to_string(),
    };
    let draws_on = match &about.jvm {
        Jvm::Failed => "nothing".to_owned(),
        _ => about.draws_on.clone().unwrap_or_else(yet),
    };
    let heap = match &about.jvm {
        Jvm::NotYet => yet(),
        Jvm::Failed => "none, as Kotlin could not start".to_owned(),
        Jvm::Running(None) => "unknown".to_owned(),
        Jvm::Running(Some(running)) => {
            let mib = |bytes: i64| bytes >> 20;
            let (used, most) = (mib(running.used), mib(running.most));
            format!("{used} of at most {most} MiB")
        }
    };
    let rows = [
        ("JDK", jdk),
        (
            "Compose",
            about
                .compose
                .clone()
                .unwrap_or_else(|| "not built".to_owned()),
        ),
        ("Draws on", draws_on),
        ("Heap", heap),
    ];
    // The JVM starts and its heap moves on their own.
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs(1));

    let names = space::INSET + widest(ui, rows.iter().map(|(name, _)| *name)) + space::ITEM;
    let values = space::ITEM + widest(ui, rows.iter().map(|(_, value)| value)) + space::INSET;
    let both = offers.reload && offers.restart;
    let least = LEAST + if both { ANOTHER } else { 0.0 };
    ui.set_width((names + values).max(least));
    ui.spacing_mut().item_spacing.y = 0.0;
    let asked = Bar::titled("Kotlin").show(ui, |ui| {
        let mut asked = None;
        ui.add_space(AROUND - space::INSET);
        let tall = egui::vec2(0.0, size::HEADER - 2.0 * AROUND);
        let mut button = |offered: bool, of: Asked, words: &str, more: &str| {
            if !offered {
                return;
            }
            let button = tinted_icon_button(ui, &icons.reload, text::NORMAL, words, |it| {
                it.min_size(tall)
            });
            let button = button.on_hover_cursor(egui::CursorIcon::PointingHand);
            if button.on_hover_text(more).clicked() {
                asked = Some(of);
            }
        };
        let more = "Builds the module again, and opens on this scene and its knobs";
        button(offers.restart, Asked::Restart, "Restart gallery", more);
        let more = "Builds the module again, and starts its composables over";
        button(offers.reload, Asked::Reload, "Reload Kotlin", more);
        asked
    });

    for (at, (name, value)) in rows.into_iter().enumerate() {
        let (_, row) = ui.allocate_space(egui::vec2(ui.available_width(), size::ROW));
        if at > 0 {
            hairline_across(ui, row.x_range(), row.top(), line::DIVIDER);
        }
        let middle = row.left() + names;
        hairline_down(ui, middle, row.y_range(), line::DIVIDER);
        let (before, after) = row.split_left_right_at_x(middle);
        let mut cell = |at: egui::Rect, layout, ink, words: String| {
            let at = at.shrink2(egui::vec2(space::ITEM, 0.0));
            ui.new_child(egui::UiBuilder::new().max_rect(at).layout(layout))
                .colored_label(ink, words);
        };
        let middle = egui::Align::Center;
        let from_the_right = egui::Layout::right_to_left(middle);
        cell(before, from_the_right, text::FAINT, name.to_owned());
        let from_the_left = egui::Layout::left_to_right(middle);
        cell(after, from_the_left, text::NORMAL, value);
    }
    asked
}

fn widest(ui: &egui::Ui, words: impl Iterator<Item = impl Into<String>>) -> f32 {
    let widths = words.map(|words| {
        let words = egui::WidgetText::from(words.into());
        let extend = Some(egui::TextWrapMode::Extend);
        let words = words.into_galley(ui, extend, f32::INFINITY, egui::TextStyle::Body);
        words.size().x
    });
    widths.fold(0.0, f32::max).ceil()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_opens_looks_again_while_kotlin_starts() {
        let icons = Icons::load();
        let about = About {
            jdk: "/opt/jdk-25".into(),
            compose: None,
            draws_on: None,
            jvm: Jvm::NotYet,
        };
        let mut window = egui_kittest::Harness::new_ui(|ui| {
            let offers = Offers {
                reload: true,
                restart: true,
            };
            render_about(ui, &icons, &about, offers);
        });
        window.run_steps(4);
        let window = &window.output().viewport_output[&egui::ViewportId::ROOT];
        assert!(window.repaint_delay <= std::time::Duration::from_secs(1));
    }

    #[test]
    fn the_logo_is_in_its_own_colours() {
        let drawn = logo(24);
        let [r, _, b, _] = drawn[(1, 22)].to_array();
        assert!(b > r, "its violet end: {:?}", drawn[(1, 22)]);
        let [r, _, b, _] = drawn[(21, 0)].to_array();
        assert!(r > b, "its red end: {:?}", drawn[(21, 0)]);
        assert_eq!(drawn[(22, 12)], egui::Color32::TRANSPARENT, "its notch");
    }
}
