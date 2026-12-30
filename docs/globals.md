# Catalog globals

Define catalog-wide controls with `CatalogGlobals`. Gallery renders the controls and passes their typed value to scenes;
the consumer decides how the value affects the preview. The generated demo has the runnable version in
[`globals.scene.rs`](../template/globals.scene.rs).

```rust,test_harness
use std::sync::LazyLock;

use gallery::prelude::*;
use serde::{Deserialize, Serialize};

static LIGHT_ICON: LazyLock<Icon> =
    LazyLock::new(|| Icon::from_svg(include_bytes!("assets/theme-light.svg")));
static DARK_ICON: LazyLock<Icon> =
    LazyLock::new(|| Icon::from_svg(include_bytes!("assets/theme-dark.svg")));
static ENGLISH_ICON: LazyLock<Icon> =
    LazyLock::new(|| Icon::from_svg_colored(include_bytes!("assets/language-english.svg")).rounded());
static FINNISH_ICON: LazyLock<Icon> =
    LazyLock::new(|| Icon::from_svg_colored(include_bytes!("assets/language-finnish.svg")).rounded());

#[derive(Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
pub enum Language {
    #[default]
    English,
    Finnish,
}

#[derive(Default, Deserialize, Serialize)]
pub struct Globals {
    pub theme: Theme,
    pub language: Language,
}

impl CatalogGlobals for Globals {
    fn controls(&mut self, controls: &mut GlobalControls<'_>) {
        self.theme = controls.icon_buttons(
            "Theme",
            &[
                ("Light", &LIGHT_ICON, Theme::Light),
                ("Dark", &DARK_ICON, Theme::Dark),
            ],
            self.theme,
        );
        self.language = controls.icon_buttons(
            "Language",
            &[
                ("English", &ENGLISH_ICON, Language::English),
                ("Finnish", &FINNISH_ICON, Language::Finnish),
            ],
            self.language,
        );
    }

    fn prepare(&self, ui: &mut Ui) {
        let style = ui.ctx().style_of(match self.theme {
            Theme::Light => egui::Theme::Light,
            Theme::Dark => egui::Theme::Dark,
        });
        ui.set_style(style);
    }
}

// A generated catalog leaves this out: its `lib.rs`
// has `gallery::scenes_dylib!(globals::Globals);`.
gallery::catalog_globals!(Globals);

#[scene]
fn translated(ctx: &mut SceneCtx, ui: &mut Ui, globals: &Globals) {
    let greeting = match globals.language {
        Language::English => "Hello",
        Language::Finnish => "Hei",
    };
    stage!(ctx, ui, |ui| {
        ui.label(greeting);
    });
}
```

In a generated catalog this replaces `globals.scene.rs`. The template's other scenes call `stage` of its `impl Globals`:
keep that block, or delete those scenes.

`catalog_globals!`, at the crate's root, is for a host that links its scenes into its own binary and hands
`gallery::run` the `Linked` source, in place of `launch!` and a scenes dylib.

`prepare` styles content inside stages, including stages in two-argument scenes. Gallery keeps its canvas and stage
chrome on the host style. `icon_buttons` places SVG choices in the window bar; each option's label identifies captures
and reloads and supplies its tooltip and accessibility name. Other controls stay in the controls panel. Apply themes
with `Ui::set_style` so they remain inside staged content.

A scene's own switcher writes a global back with `ctx.set_global(LANGUAGE, value)`, using the key its control was
declared with: `const LANGUAGE: GlobalKey<Language> = GlobalKey::new("Language");`. It renders on the next frame; recipe
globals still win in captures.

`CatalogGlobals` requires `Default + Serialize + DeserializeOwned`. Gallery validates and stores postcard bytes after
every change. A reload starts with the new type's default and restores compatible controls by label, so new code never
decodes the previous type's bytes. Source linting can enforce stricter postcard-compatible serde forms.

## Icons

Use `Icon::from_svg_colored(include_bytes!("flag.svg"))` to preserve solid fill colours and opacity; append `.rounded()`
for a circular crop. `Icon::from_svg` keeps the existing tinted monochrome rendering. Gradients and patterns in coloured
icons fall back to the supplied tint. Both constructors panic on invalid SVG; for bytes read at run time, use
`Icon::try_from_svg` or `Icon::try_from_svg_colored`, which return an `IconError` instead.
