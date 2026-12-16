use super::*;
use crate::common::{record, sub, tes4, top, z};
use crate::{GameConfig, GameData};
use fnv_esm::{LoadOrder, Plugin, Schema};
use fnv_script::FunctionTable;
use fnv_sim::{settings::Setting, FormStore, RefTable, SimConfig, World};

fn with_player(test: impl FnOnce(&mut Game)) {
    let player = record(b"NPC_", 0, 7, &[sub(b"EDID", z("Player")), sub(b"DATA", [100i32.to_le_bytes().to_vec(), vec![5; 7]].concat())]);
    let training = record(b"PERK", 0, 0x801, &[sub(b"EDID", z("IntenseTraining")), sub(b"DATA", vec![0, 2, 10, 1, 0])]);
    let plugins = [Plugin::parse(&[tes4(), top(b"NPC_", &player), top(b"PERK", &training)].concat(), "Figures.esm".into()).unwrap()];
    let lo = LoadOrder::new(&plugins).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    let schema = Schema::load_dir(root.join("fnv")).unwrap();
    let path = root.join("script/functions.json");
    let catalogue = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let mut forms = FormStore::build(&lo, &schema);
    forms.settings.insert("favdcarryweightmult".into(), Setting::Float(12.0));
    forms.settings.insert("fmagicsurvivalskillmult".into(), Setting::Float(1.5));
    let refs = RefTable::build(&lo, &schema);
    let data = GameData::build(&lo, &schema, FunctionTable::load(&path).unwrap(), &catalogue, &refs);
    test(&mut Game::new(&data, World::new(&forms, &refs, SimConfig::default()), GameConfig::default()));
}

#[test]
fn bonuses_above_the_limits_do_not_buy_or_block_permanent_points() {
    with_player(|g| {
        // 5 INT, 5 Luck give 15 Medicine. A temporary penalty must not open
        // extra slots, and a bonus to either input must not close the last one.
        g.player.skill_points.insert(av::MEDICINE, 84.0);
        for delta in [-2.0, 6.0] {
            g.extra.entry(PLAYER).or_default().av_temporary.extend([
                (av::INTELLIGENCE, delta), (av::LUCK, delta), (av::MEDICINE, 10.0),
            ]);
            let mut sheet = levelup::SkillSheet::of_player(g, 3);
            let i = sheet.skills.iter().position(|s| *s == av::MEDICINE).unwrap();
            assert_eq!(sheet.value(i), 99);
            assert!(sheet.raise(i));
            assert!(!sheet.raise(i));
            sheet.apply(g);
            let expected = if delta < 0.0 { 105.0 } else { 125.0 };
            assert_eq!(actor::actor_value_capped(g, PLAYER, av::MEDICINE), expected);
            let (shown, permanent, text) = current_skill(g, av::MEDICINE, "");
            assert_eq!((shown, permanent), (expected, 100.0));
            assert_eq!(skill_description(g, av::MEDICINE, 100, ""), text);
            g.extra.get_mut(&PLAYER).unwrap().av_temporary.clear();
            assert_eq!(actor::actor_value(g, PLAYER, av::MEDICINE).unwrap(), 100.0);
            sheet.undo(g);
        }
    });
}

#[test]
fn training_stops_at_ten_but_equipment_still_changes_derived_stats() {
    with_player(|g| {
        let mut initial = SpecialSheet::of_player(g);
        initial.values = [9, 10, 10, 10, 10, 10, 10];
        initial.apply(g);
        g.extra.entry(PLAYER).or_default().av_temporary.extend([
            (av::STRENGTH, 2.0), (av::LUCK, 1.0), (av::AGILITY, 1.0),
        ]);
        let perk = g.data.by_edid("IntenseTraining").unwrap();
        assert!(levelup::PerkSheet::of_player(g, 2).can_take(perk));
        g.ui.special = Some(crate::functions::ui::SpecialMenu::Add(2));
        let mut training = SpecialSheet::for_menu(g);
        assert!(!training.raise(6));
        assert!(training.raise(0));
        assert!(!training.raise(0));
        assert!(training.complete());
        training.apply(g);
        assert!(!levelup::PerkSheet::of_player(g, 2).can_take(perk));
        assert_eq!(actor::actor_value(g, PLAYER, av::CARRY_WEIGHT).unwrap(), 294.0);
        assert_eq!(actor::actor_value(g, PLAYER, av::ACTION_POINTS).unwrap(), 98.0);
        assert_eq!(actor::actor_value(g, PLAYER, av::CRITICAL_CHANCE).unwrap(), 11.0);
        assert_eq!(crate::casino::player_luck(g), 11);
        assert_eq!(SpecialSheet::of_player(g).values, [10; 7]);
        g.extra.get_mut(&PLAYER).unwrap().av_temporary.clear();
        assert_eq!(actor::actor_value(g, PLAYER, av::CARRY_WEIGHT).unwrap(), 270.0);
    });
}

#[test]
fn attribute_preview_uses_the_whole_sheet_and_does_not_apply_it() {
    with_player(|g| {
        let mut sheet = SpecialSheet::of_player(g);
        assert!(sheet.raise(0));
        assert!(sheet.raise(6) && sheet.raise(6));
        g.extra.entry(PLAYER).or_default().av_temporary.extend([(av::STRENGTH, 1.0), (av::CARRY_WEIGHT, 5.0)]);
        let text = sheet.attribute_description(g, av::STRENGTH, "Original.");
        assert_eq!(text, "Strength 7 (+1), Carry Weight 239 (+17), Melee Damage 3, Melee Weapons 20 (+2)\nOriginal.");
        assert_eq!(SpecialSheet::of_player(g).values, [5; 7]);
        sheet.apply(g);
        assert_eq!(actor::actor_value(g, PLAYER, av::CARRY_WEIGHT).unwrap(), 239.0);
        assert_eq!(actor::actor_value(g, PLAYER, av::MELEE_WEAPONS).unwrap(), 20.0);
    });
}

#[test]
fn skill_preview_uses_the_permanent_value_with_penalties_and_bonuses() {
    with_player(|g| {
        actor::add_damage(g, PLAYER, av::SURVIVAL, 4.0);
        assert_eq!(skill_description(g, av::SURVIVAL, 40, "Food."), "Survival 36 (-4), Food potency 154% (-6%)\nFood.");
        g.extra.entry(PLAYER).or_default().av_temporary.insert(av::LOCKPICK, 10.0);
        assert_eq!(skill_description(g, av::LOCKPICK, 45, ""), "Lockpick 55 (+10), Locks: Average");
        assert_eq!(skill_description(g, av::LOCKPICK, 96, ""), "Lockpick 106 (+10), Locks: Very Hard");
        assert_eq!(skill_description(g, av::SCIENCE, 75, ""), "Science 75, Terminals: Hard");
    });
}
