//! Bundled fonts: glyph fallbacks for every family, and the shell's own face.
//!
//! egui's default faces miss common non-text glyphs — arrows, math operators,
//! geometric and technical symbols — and render them as tofu (□).
//!
//! We append a few Noto faces to the fallback chain of both font families
//! so those glyphs resolve. They are fallbacks only: the default proportional
//! and monospace faces stay first, so a scene's text is unchanged and the Noto
//! faces are consulted just for glyphs the defaults lack.
//!
//! The shell sets its own text in Inter, in families of its own ([`SHELL`], [`SHELL_TITLE`]),
//! so scenes and their captures keep egui's faces.
//!
//! CJK and colour emoji are out of scope — each is a multi-megabyte font
//! — so a catalog that renders that text adds its own via the host `setup` closure.
//! A colour emoji font also needs epaint's `color_fonts`, or its emoji are blank.
//! It goes right before `NotoEmoji-Regular` in a family's list:
//! after it, egui's own emoji come first, and at the very front it draws the digits too.
//!
//! The fonts are SIL OFL 1.1; the license and copyright notices live
//! in `fonts/noto/OFL.txt` and `fonts/inter/OFL.txt`.

use std::sync::Arc;

pub(crate) const NOTO_SANS: &[u8] = include_bytes!("../fonts/noto/NotoSans-Regular.ttf");

/// Name → bytes for each bundled fallback face, in fallback priority.
const FALLBACKS: &[(&str, &[u8])] = &[
    ("NotoSans", NOTO_SANS),
    (
        "NotoSansSymbols",
        include_bytes!("../fonts/noto/NotoSansSymbols-Regular.ttf"),
    ),
    (
        "NotoSansSymbols2",
        include_bytes!("../fonts/noto/NotoSansSymbols2-Regular.ttf"),
    ),
    (
        "NotoSansMath",
        include_bytes!("../fonts/noto/NotoSansMath-Regular.ttf"),
    ),
];

/// The family the shell's text is set in.
pub(crate) const SHELL: &str = "gallery-shell";
/// The family the shell's panel titles are set in.
pub(crate) const SHELL_TITLE: &str = "gallery-shell-title";

/// Inter drawn at this much of egui's sizes: its small letters stand
/// taller than egui's face's, so at the same size it reads a size up.
const SHELL_SCALE: f32 = 0.9;

/// Append the bundled Noto faces to every font family's fallback chain,
/// so glyphs egui's defaults lack (arrows, math, symbols) resolve
/// instead of rendering as tofu.
///
/// Defaults stay first, so text that the default faces already cover is untouched.
/// Then add the shell's families, Inter first and the whole proportional chain behind it.
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in FALLBACKS {
        fonts.font_data.insert(
            (*name).to_owned(),
            Arc::new(egui::FontData::from_static(bytes)),
        );
    }
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let chain = fonts.families.entry(family).or_default();
        chain.extend(FALLBACKS.iter().map(|(name, _)| (*name).to_owned()));
    }
    let shell_face = |bytes: &'static [u8]| {
        Arc::new(egui::FontData::from_static(bytes).tweak(egui::FontTweak {
            scale: SHELL_SCALE,
            ..Default::default()
        }))
    };
    for (name, bytes) in [
        (
            "Inter",
            &include_bytes!("../fonts/inter/Inter-Regular.ttf")[..],
        ),
        (
            "InterSemiBold",
            &include_bytes!("../fonts/inter/Inter-SemiBold.ttf")[..],
        ),
    ] {
        fonts.font_data.insert(name.to_owned(), shell_face(bytes));
    }
    for (family, chain) in shell_families(&fonts) {
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
}

/// Keep the shell's families falling back on what Proportional holds now,
/// call it each frame: a font the catalog adds to Proportional after [`install`],
/// in its `setup` or later, then reaches the shell's text a pass later,
/// as it reaches the catalog's own.
///
/// Fonts the catalog set without the shell's families stay as it set them.
pub(crate) fn follow_proportional(ctx: &egui::Context) {
    let rebuilt = ctx.fonts(|fonts| {
        let definitions = fonts.definitions();
        let wanted = shell_families(definitions);
        let stale = wanted.iter().any(|(family, chain)| {
            definitions
                .families
                .get(family)
                .is_some_and(|now| now != chain)
        });
        stale.then(|| {
            let mut definitions = definitions.clone();
            for (family, chain) in wanted {
                definitions.families.insert(family, chain);
            }
            definitions
        })
    });
    if let Some(definitions) = rebuilt {
        ctx.set_fonts(definitions);
    }
}

/// Load the faces of every font family, each frame before a scene can:
/// one the scenes dylib loads replaces one loaded here.
///
/// egui loads a family's faces when it is first used, and keeps them by a number
/// counted in a static (`FontFaceKey::new` in epaint 0.38.1).
/// The dylib has its own copy of that static, so its first face takes
/// the number of the first one here, and the shell's Inter turned into egui's Hack.
pub(crate) fn load_families(ctx: &egui::Context) {
    ctx.fonts_mut(|fonts| {
        for family in fonts.families() {
            // Any question about a family loads it.
            fonts.has_glyph(&egui::FontId::new(1.0, family), ' ');
        }
    });
}

/// The shell's families as `definitions` should have them:
/// each Inter face first, and the whole proportional chain behind it.
fn shell_families(definitions: &egui::FontDefinitions) -> [(egui::FontFamily, Vec<String>); 2] {
    let behind = definitions
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    [(SHELL, "Inter"), (SHELL_TITLE, "InterSemiBold")].map(|(family, face)| {
        let chain = std::iter::once(face.to_owned()).chain(behind.iter().cloned());
        (egui::FontFamily::Name(family.into()), chain.collect())
    })
}

#[cfg(test)]
mod tests {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};

    use super::*;

    /// The chain the shell's text family has after
    /// a few passes of a window calling [`follow_proportional`].
    fn shell_chain_after_passes(ctx: &egui::Context) -> Option<Vec<String>> {
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                follow_proportional(ui.ctx())
            });
            output.textures_delta.clear();
        }
        ctx.fonts(|fonts| {
            fonts
                .definitions()
                .families
                .get(&egui::FontFamily::Name(SHELL.into()))
                .cloned()
        })
    }

    #[test]
    fn a_font_a_catalog_adds_to_proportional_after_install_reaches_the_shells_text() {
        let ctx = egui::Context::default();
        install(&ctx);
        ctx.add_font(FontInsert::new(
            "catalog's own",
            egui::FontData::from_static(FALLBACKS[0].1),
            vec![InsertFontFamily {
                family: egui::FontFamily::Proportional,
                priority: FontPriority::Lowest,
            }],
        ));
        let chain = shell_chain_after_passes(&ctx).expect("the shell's family");
        assert_eq!(chain.first().map(String::as_str), Some("Inter"));
        assert_eq!(
            chain.last().map(String::as_str),
            Some("catalog's own"),
            "Proportional's newest fallback is the shell's too: {chain:?}"
        );
    }

    #[test]
    fn fonts_a_catalog_sets_without_the_shells_families_stay_as_it_set_them() {
        let ctx = egui::Context::default();
        install(&ctx);
        ctx.set_fonts(egui::FontDefinitions::default());
        assert_eq!(shell_chain_after_passes(&ctx), None);
    }
}
