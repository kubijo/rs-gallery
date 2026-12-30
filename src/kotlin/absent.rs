//! `kotlin.rs`'s stand-in without the `kotlin` feature:
//! no scene can stage a composable, and a catalog
//! with a `[kotlin]` table is refused.

use std::thread::JoinHandle;

use camino::Utf8Path;
use eframe::egui_wgpu::{WgpuSetup, WgpuSetupExisting};

use crate::watch::{HotWatcher, Rebuilds};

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
    crate::watch::stop_all();
    std::process::exit(code)
}

#[expect(dead_code, reason = "there is no mark to ask with")]
pub(crate) enum Asked {
    Reload,
    Restart,
}

#[expect(dead_code, reason = "there is no mark to offer them")]
pub(crate) struct Offers {
    pub(crate) reload: bool,
    pub(crate) restart: bool,
}

pub(crate) fn mark(
    _: &mut egui::Ui,
    _: egui::Rect,
    _: &crate::svg::Icons,
    _: Offers,
) -> Option<Asked> {
    None
}

pub(crate) fn swap(_: &Rebuilds) -> bool {
    false
}

pub(crate) enum Copies {}

pub(crate) enum Catalog {}

impl Catalog {
    pub(crate) fn go_live(&self) -> Result<Copies, String> {
        match *self {}
    }

    pub(crate) fn project(&self) -> &Utf8Path {
        match *self {}
    }

    pub(crate) fn rebuild(
        &self,
        _kept: Option<&Utf8Path>,
        _: &Rebuilds,
        _: &HotWatcher,
        _by_hand: bool,
    ) {
        match *self {}
    }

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
