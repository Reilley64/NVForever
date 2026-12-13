//! The hint buttons of the Pip-Boy's STATS and DATA pages show their button as NVForever's
//! shortcut text (`PCShortcutLabel`) under every input, as the ITEMS page's do
//! (`super::inventory_menu`'s `prepare_button_layout`).
//!
//! [observed: the vanilla `menus\prefabs\text_box.xml`, included by StatsMenu's
//! `stats_stimpak_button` and MapMenu's `MM_ButtonA`…] A hint's `PCShortcutLabel` shows while
//! `globals()`' `_Has360Controller` is 0 and its `xbox_button` picture while it is 1. With a
//! controller NVForever writes the button's name into the label (`crate::pad::game_hint`:
//! "[A]", "[Cross]"), which the painter draws as the active layout's picture
//! (`crate::pad::set_hint_marked`); the stock `xbox_button` picture drew nothing
//! [observed 2026-12-14: STATS "(30) Stimpak" and DATA "Place Marker" with no button under the
//! Xbox labels]. So both tiles stop reading `_Has360Controller`: the label shows whenever it
//! has text, the stock picture never [design: as ITEMS, so the PlayStation and Xbox layouts
//! draw alike].

use fnv_ui::expr::Arg;
use fnv_ui::{TileId, Ui, Value};

/// The menus whose hint buttons are rewired ([`keep`]).
pub const MENUS: [&str; 2] = [super::stats_menu::STATS_MENU, super::map_menu::MAP_MENU];

/// The hint button's keyboard label and its stock controller picture.
const LABEL: &str = "PCShortcutLabel";
const PICTURE: &str = "xbox_button";

/// Under `menu`, every hint label's and stock picture's `visible` reads 0 for
/// `_Has360Controller` (module notes). The number of tiles changed.
pub fn prefer_labels(ui: &mut Ui, menu: TileId) -> usize {
    let globals = ui.globals();
    let off = Arg::Const(Value::Num(0.0));
    let mut changed = 0;
    let mut stack = vec![menu];
    while let Some(t) = stack.pop() {
        let tile = ui.tile(t);
        stack.extend(tile.children.iter().copied());
        if !(tile.name.eq_ignore_ascii_case(LABEL) || tile.name.eq_ignore_ascii_case(PICTURE)) {
            continue;
        }
        let Some(index) = tile.trait_index("visible") else { continue };
        let Some(mut ops) = tile.traits[index].expr.clone() else { continue };
        if super::inventory_menu::redirect_button_source(ui, t, &mut ops, (globals, super::HAS_CONTROLLER), &off) {
            ui.set_trait_expr(t, "visible", ops);
            changed += 1;
        }
    }
    changed
}

/// The trait a rewired menu's root carries, so each tree is rewired once: the two pages are
/// always loaded, built with the tree (`fnv_game::ui_loading::ALWAYS_LOADED`), and a new tree
/// after a load has them again without it.
const DONE: &str = "_nvfShortcutLabels";

/// Each frame: rewire the [`MENUS`] of this tree not yet rewired.
pub fn keep(ui: &mut Ui) {
    for name in MENUS {
        let Some(menu) = ui.menu(name) else { continue };
        if ui.tile(menu).get(DONE).is_some() {
            continue;
        }
        let n = prefer_labels(ui, menu);
        ui.set_trait(menu, DONE, Value::Num(1.0));
        bevy::log::info!("tiles: {name}: {n} hint label tiles drawn as NVForever's button text under every input");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnv_ui::MemSource;

    /// A text_box hint as the vanilla file has it, under a menu, with the globals' flag.
    fn tree() -> Ui {
        let xml = r#"<menu name="StatsMenu"><hotrect name="stats_stimpak_button"><_PCButtonText>[A]</_PCButtonText>
            <text name="PCShortcutLabel"><visible><not src="globals()" trait="_Has360Controller"/><and src="parent()" trait="_PCButtonText"/></visible>
                <string><copy src="parent()" trait="_PCButtonText"/></string></text>
            <image name="xbox_button"><visible><copy src="globals()" trait="_Has360Controller"/><and><copy>1</copy><gt>0</gt></and></visible></image>
        </hotrect></menu>"#;
        let mut ui = Ui::new();
        let globals = ui.globals();
        ui.set_trait(globals, crate::tiles::HAS_CONTROLLER, Value::Num(1.0));
        ui.load_menu(&MemSource::default().with("s.xml", xml), "s.xml").unwrap();
        ui.update();
        ui
    }

    fn visible(ui: &Ui, name: &str) -> f64 {
        let menu = ui.menu("StatsMenu").unwrap();
        let t = crate::tiles::stats_menu::find_named(ui, menu, name).unwrap();
        ui.tile(t).get("visible").map_or(0.0, |v| v.num())
    }

    #[test]
    fn a_controller_keeps_the_label_and_drops_the_stock_picture() {
        let mut ui = tree();
        // As the file has it: with a controller the stock picture, no label.
        assert_eq!((visible(&ui, LABEL), visible(&ui, PICTURE)), (0.0, 1.0));
        let menu = ui.menu("StatsMenu").unwrap();
        assert_eq!(prefer_labels(&mut ui, menu), 2);
        ui.update();
        assert_eq!((visible(&ui, LABEL), visible(&ui, PICTURE)), (1.0, 0.0));
        // Once only: the expressions no longer read the flag.
        assert_eq!(prefer_labels(&mut ui, menu), 0);
    }

    #[test]
    fn each_tree_is_rewired_once() {
        let mut ui = tree();
        keep(&mut ui);
        ui.update();
        assert_eq!((visible(&ui, LABEL), visible(&ui, PICTURE)), (1.0, 0.0));
        let menu = ui.menu("StatsMenu").unwrap();
        assert!(ui.tile(menu).get(DONE).is_some());
        // A new tree (a load) is rewired again.
        let mut again = tree();
        keep(&mut again);
        again.update();
        assert_eq!(visible(&again, LABEL), 1.0);
    }
}
