//! `kotlin.rs`'s stand-in without the `kotlin` feature:
//! no scene can stage a composable, and a catalog
//! with a `[kotlin]` table is refused.

use std::thread::JoinHandle;

use camino::Utf8Path;
use eframe::egui_wgpu::{WgpuSetup, WgpuSetupExisting};

pub(crate) type Stages = ();

pub(crate) fn stages(_in_window: bool) -> Option<Stages> {
    None
}

pub(crate) fn shared_with_skia(_: &WgpuSetup) -> Option<WgpuSetupExisting> {
    None
}

pub(crate) fn not_shared(_why: String) {}

pub(crate) fn warm_up(_: &crate::crash::Child) -> Option<JoinHandle<()>> {
    None
}

pub(crate) fn end(code: i32) -> ! {
    std::process::exit(code)
}

pub(crate) fn mark(
    _: &mut egui::Ui,
    _: egui::Rect,
    _: &crate::svg::Icons,
    _can_restart: bool,
) -> bool {
    false
}

pub(crate) enum Catalog {}

impl Catalog {
    pub(crate) fn build(&self, _kept: Option<&Utf8Path>) -> Result<(), String> {
        match *self {}
    }

    pub(crate) fn build_again(&self, _kept: &Utf8Path) -> Result<(), String> {
        match *self {}
    }
}

/// # Errors
/// When the catalog has a `[kotlin]` table.
pub(crate) fn open(config: &gallery_build::Config) -> Result<Option<&'static Catalog>, String> {
    if config.kotlin.is_none() {
        return Ok(None);
    }
    Err(format!(
        "`{}`: [kotlin] needs gallery's `kotlin` feature: \
         give `gallery` in Cargo.toml `features = [\"kotlin\"]`",
        config.path
    ))
}

/// # Errors
/// As [`open`].
pub(crate) fn check(config: &gallery_build::Config) -> Result<(), String> {
    open(config).map(drop)
}

pub(crate) fn redraw(_: &eframe::CreationContext<'_>) {}
