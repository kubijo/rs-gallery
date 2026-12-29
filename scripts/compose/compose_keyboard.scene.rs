//! Text fields, buttons and a menu, by keyboard.

use gallery::prelude::*;

scene_meta! { title: "Kotlin / Keyboard" }

#[scene]
fn fields(ctx: &mut SceneCtx, ui: &mut Ui) {
    let town = ctx.text("town", "");
    ctx.prose(
        ui,
        "
        Kotlin keeps the name, and the `town` knob keeps the town.

        Click a field.
        **Tab goes through the rest and the button, then on to the checkbox.**

        From there it changes the scene, as gallery has it do.
        ",
    );
    let shown = ctx.compose_stage(ui, Stage::Fit, "address", args! { town: town.get() });
    if let Some(typed) = shown.event("onTown") {
        town.set(typed);
    }
    if let Some(name) = shown.event::<String>("onSave") {
        action(format!("saved {name} of {}", town.get()));
    }
    let id = ui.make_persistent_id("newsletter");
    let mut newsletter = ui.data_mut(|data| data.get_temp(id).unwrap_or(false));
    ui.checkbox(&mut newsletter, "Newsletter");
    ui.data_mut(|data| data.insert_temp(id, newsletter));
}

#[scene]
fn menu(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        Once open, the menu has the keys.

        **The arrows go through it, Enter picks and Escape closes it.**
        ",
    );
    let shown = ctx.compose_stage(ui, (260, 220), "menu", args! {});
    if let Some(order) = shown.event::<String>("onPick") {
        action(format!("by {order}"));
    }
}

#[play(fields)]
fn a_form_is_filled_and_saved(p: &mut Play) -> PlayResult {
    p.fill("Name", "Ada")?;
    p.fill("Town", "Turin")?;
    p.expect("Name").to_have_value("Ada")?;
    p.expect("Town").to_have_value("Turin")?;
    p.click("Save")?;
    p.expect_action("saved Ada of Turin")
}

#[play(fields)]
fn tab_goes_through_the_stage_and_on(p: &mut Play) -> PlayResult {
    p.set_pace(Pace::showcase());
    p.click("Name")?;
    p.type_text("Ada")?;
    p.press("Tab")?;
    p.type_text("Turin")?;
    p.expect("Town").to_have_value("Turin")?;
    p.press("Tab")?;
    p.press("Enter")?;
    p.expect_action("saved Ada of Turin")?;
    p.press("Tab")?;
    p.expect("Newsletter").to_be_focused()?;
    p.press("Shift+Tab")?;
    p.expect("Save").to_be_focused()?;
    p.expect("address").to_match_accesskit_snapshot("filled")
}

#[play(menu)]
fn a_menu_is_used_by_keyboard(p: &mut Play) -> PlayResult {
    p.set_pace(Pace::showcase());
    p.click("Sort by")?;
    p.expect("Date").to_exist()?;
    p.press("Escape")?;
    p.expect("Date").to_be_absent()?;
    p.expect("Sort by").to_be_focused()?;
    p.press("Enter")?;
    p.expect("Date").to_exist()?;
    p.press("ArrowDown")?;
    p.press("ArrowDown")?;
    p.press("Enter")?;
    p.expect_action("by Date")
}
