//! Prose between a scene's stages: `ctx.prose`, written as Markdown.
//!
//! Everything it draws is here once, with stages between,
//! so the page reads as the document a scene is meant to be.

use gallery::prelude::*;

scene_meta! { title: "Layout / Prose" }

const TINT: egui::Color32 = egui::Color32::from_rgb(0x6C, 0x9C, 0xD8);

fn swatch(ui: &mut Ui, size: egui::Vec2, name: &str) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, 4.0, TINT);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        name,
        egui::FontId::proportional(14.0),
        egui::Color32::BLACK,
    );
}

#[scene(default)]
fn a_document(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        r"
        # A scene reads as a document

        Prose goes between the stages, in the order you write it. Paragraphs wrap at a
        comfortable reading width no matter how wide the window is; this one is long enough
        to show that on a wide pane.

        Inline formatting: *emphasis*, **strong**, `inline code`, ~~strikethrough~~, and
        [a link](https://github.com/emilk/egui).

        ## A stage follows its paragraph
        ",
    );
    ctx.stage(ui, Stage::Fit, |ui| {
        swatch(ui, egui::vec2(220.0, 70.0), "a stage");
    });

    ctx.prose(
        ui,
        r#"
        ## Lists

        - a point
        - another, with `code` in it
          - and one under it
        - the last

        1. first this
        2. then that

        - [x] a task done
        - [ ] a task left

        ## A table

        Columns are as wide as their content. The row of dashes sets each column's
        alignment: left, right or centred.

        | setting          | default | what it does                                    |
        | :--------------- | ------: | :---------------------------------------------: |
        | `padding`        |      16 | checkerboard around the content                 |
        | `mask_opacity`   |     1.0 | how much a mask covers                          |
        | `scrollable`     |     off | lets the content run past the stage and scroll  |

        ## Quoting and code

        > A block quote, set apart from the surrounding text.

        A fence tagged with a language is highlighted in the same colours as the test report:

        ```rust
        // A paragraph, and a stage under it.
        ctx.prose(ui, "A paragraph, and a stage under it.");
        ctx.stage(ui, Stage::Fit, |ui| draw(ui, 220.0));
        ```

        ```json
        { "padding": 16, "mask": "circle", "scroll": false }
        ```

        ```text
        any other tag, or none, is shown as plain text
        ```

        ## Math

        Formulas are written in LaTeX. Inline ones go between single dollar signs, like
        $e^{i\pi} + 1 = 0$ or $\frac{a}{b}$ or $\sqrt{x^2 + y^2}$. A block formula goes
        between double dollar signs or in a `math` fence.

        $$
        \int_{-\infty}^{\infty} e^{-x^2} \, dx = \sqrt{\pi}
        $$

        ```math
        \begin{pmatrix} a & b \\ c & d \end{pmatrix}
        \begin{pmatrix} x \\ y \end{pmatrix}
        = \sum_{k=1}^{n} \alpha_k \, \vec{v}_k
        ```

        A formula that cannot be typeset is shown as its source, followed by the error:

        $$
        \notacommand{x}
        $$

        ---

        ### A row of stages, and prose after it

        Stages can share a row that wraps. Prose after the row starts below it.
        "#,
    );
    let sizes = [
        egui::vec2(160.0, 60.0),
        egui::vec2(100.0, 100.0),
        egui::vec2(220.0, 80.0),
    ];
    ctx.flow(
        ui,
        sizes.into_iter().enumerate(),
        |(_, size)| Stage::Fit.outer_size(*size).x,
        |ctx, ui, (at, size)| {
            ctx.stage(ui, Stage::Fit, |ui| {
                swatch(ui, size, &format!("stage {}", at + 1));
            });
        },
    );
    ctx.prose(
        ui,
        "This paragraph follows the row and is back at the full page width.",
    );
}
