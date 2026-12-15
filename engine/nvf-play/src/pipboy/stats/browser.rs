//! A read-only view of the level-up choices. Keep the Pip-Boy open: no
//! ShowPerkMenu, level-up sounds, point allocation or menu completion scripts.
use super::*;
use fnv_game::{levelup as rules, Game};

pub(super) struct Browser {
    sheet: rules::PerkSheet,
    owned_position: (usize, usize),
    owned_scroll_most: Option<usize>,
    preview: Option<(FormId, String)>,
}

impl Browser {
    pub(super) fn open(g: &mut Game, view: &mut StatsView) -> Self {
        let level = g.player_level() as i32;
        let mut sheet = rules::PerkSheet::of_player(g, level);
        sheet.count = 0;
        let owned_position = (view.selected[3], view.top[3]);
        // The XML list's last scroll step belongs to owned perks only.
        // The browser uses fixed rows and computes its limit from its own length.
        let owned_scroll_most = view.scroll_most[3].take();
        view.selected[3] = 0;
        view.top[3] = 0;
        view.desc = 0;
        Self { sheet, owned_position, owned_scroll_most, preview: None }
    }

    pub(super) fn restore(self, view: &mut StatsView) {
        (view.selected[3], view.top[3]) = self.owned_position;
        view.scroll_most[3] = self.owned_scroll_most;
        view.desc = 0;
    }

    pub(super) fn rows(&mut self, g: &mut Game, selected: usize, tag: bool) -> Vec<Row> {
        if let Some(&id) = self.sheet.perks.get(selected) {
            if tag {
                self.sheet.toggle_tag(g, id);
            }
            if self.preview.as_ref().map(|p| p.0) != Some(id) {
                let level = g.player_level() as i32;
                self.preview = Some((id, rules::perk_preview(g, id, level)));
            }
        }
        self.sheet.perks.iter().enumerate().map(|(i, &id)| {
            let perk = g.perk_def(id);
            let name = perk.map(|d| d.name.clone()).unwrap_or_else(|| id.to_string());
            let name = rules::perk_row(&name, g.player.perks.get(&id).copied().unwrap_or(0));
            Row {
                key: model::RowKey::Perk(id),
                name,
                value: g.player.tagged_perks.contains(&id).then(|| "*".into()),
                description: self.preview.as_ref().filter(|p| p.0 == id).map(|p| p.1.clone()).unwrap_or_default(),
                icon: perk.and_then(|d| d.icon.clone()),
                bold: self.sheet.available[i],
                ..default()
            }
        }).collect()
    }
}

/// On the shared shell, so both native and XML Perks pages have the button.
pub(crate) fn browser_button(p: &mut ChildSpawnerCommands, c: &mut Ctx) {
    let hint = crate::pad::hint(&[KeyCode::KeyP], crate::pad::MenuAt { code: Some(fnv_game::game::menus::STATS), tab: 3 });
    let text = format!("Perk Browser {hint}");
    let w = c.width(2, &text) + 24.0;
    let h = c.line_height(2) + 14.0;
    p.spawn((at(frame::MAIN.max.x - w, LIST_Y, w, h), GlobalZIndex(10))).with_children(|q| {
        let r = Rect::new(0.0, 0.0, w, h);
        c.boxed(q, r, amber(LINE), None);
        c.text(q, 2, &text, 12.0, box_text_top(c, 0.0, h), Align::Left, c.bright());
        spot(q, r, Spot::Browse);
    });
}

pub(super) fn draw(p: &mut ChildSpawnerCommands, c: &mut Ctx, v: &mut StatsView, s: &Snapshot) {
    let at = crate::pad::MenuAt { code: Some(fnv_game::game::menus::STATS), tab: crate::pad::STATS_PERK_BROWSER };
    let back = format!("Back {}", crate::pad::hint(&[KeyCode::Escape], at));
    frame::heading_named(p, c, "Perk Browser", &back, 12.0);
    let right = frame::MAIN.max.x;
    let back_left = right - c.width(4, &back) - 25.0;
    spot(p, Rect::new(back_left, 15.0, right, 80.0), Spot::Browse);
    if let Some(row) = s.perks.get(v.selected[3]) {
        let label = if row.value.is_some() { "Untag" } else { "Tag" };
        let text = format!("{label} {}", crate::pad::hint(&[KeyCode::KeyT], at));
        let w = c.text(p, 2, &text, right, LIST_Y, Align::Right, c.bright());
        spot(p, Rect::new(right - w - 8.0, LIST_Y, right + 8.0, LIST_Y + c.line_height(2)), Spot::Tag);
    } else {
        c.text(p, 2, "No perks available", LIST_X, LIST_Y, Align::Left, c.bright());
    }
    listed(p, c, v, s, 3);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_scrolls_past_the_owned_list_and_restores_its_position() {
        let mut script = crate::script::ScriptState::over_plugins_with(&[], |data| {
            for i in 0..114 {
                data.perks.insert(FormId(0x900 + i), fnv_game::data::PerkDef {
                    name: format!("Perk {i}"), min_level: 2, ranks: 1, playable: true, ..default()
                });
            }
        });
        let g = &mut script.rt.as_mut().unwrap().game;
        let mut v = StatsView::with_lens([0, 0, 0, 15, 0]);
        v.set_scroll_most(3, Some(6));
        v.select(3, 14);
        let browser = Browser::open(g, &mut v);
        let count = browser.sheet.perks.len();
        assert!(count >= 114);
        v.lens[3] = count;
        for i in (1..count).chain((0..count - 1).rev()) {
            v.step(3, if i > v.selected[3] { 1 } else { -1 });
            v.set_rows_shown(3, VISIBLE); // listed() on every redraw
            assert_eq!(v.selected[3], i);
            assert!((v.top[3]..v.top[3] + VISIBLE).contains(&i), "row {i} offscreen at {}", v.top[3]);
        }
        v.scroll(3, count as i32);
        assert_eq!(v.top[3], count - VISIBLE);
        browser.restore(&mut v);
        assert_eq!((v.selected[3], v.top[3], v.list_most(3)), (14, 6, 6));
    }

    #[test]
    fn browser_previews_unmet_and_ranked_perks_without_granting_anything() {
        let id = FormId(0x901);
        let mut script = crate::script::ScriptState::over_plugins_with(&[], |data| {
            data.perks.insert(id, fnv_game::data::PerkDef {
                name: "Prospector".into(), description: "Test description".into(), min_level: 8,
                ranks: 2, playable: true, ..default()
            });
        });
        let g = &mut script.rt.as_mut().unwrap().game;
        g.player.level = Some(4);
        g.player.perks.insert(id, 1);
        let mut v = StatsView::default();
        v.selected[3] = 9;
        v.top[3] = 5;
        let mut browser = Browser::open(g, &mut v);
        assert_eq!((v.selected[3], v.top[3]), (0, 0));
        let i = browser.sheet.perks.iter().position(|&p| p == id).unwrap();
        let rows = browser.rows(g, i, true);
        assert_eq!(rows[i].name, "Prospector (2)");
        assert_eq!(rows[i].value.as_deref(), Some("*"));
        assert!(rows[i].description.contains("Level 4/8"));
        assert!(rows[i].description.contains("Test description"));
        assert!(browser.rows(g, i, true)[i].value.is_none());
        assert_eq!(g.player.perks[&id], 1);
        assert!(g.player.last_perk_choices.is_none());
        assert!(g.menu.is_none());
        browser.restore(&mut v);
        assert_eq!((v.selected[3], v.top[3]), (9, 5));
    }
}
