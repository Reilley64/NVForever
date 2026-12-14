use super::*;
use crate::common::{record, sub, tes4, top, z};
use crate::{GameConfig, GameData};
use fnv_esm::{LoadOrder, Plugin, Schema};
use fnv_script::FunctionTable;
use fnv_sim::{settings::Setting, FormStore, RefTable, SimConfig, World};

fn with_player(test: impl FnOnce(&mut Game)) {
    let player = record(b"NPC_", 0, 7, &[sub(b"EDID", z("Player")), sub(b"DATA", [100i32.to_le_bytes().to_vec(), vec![5; 7]].concat())]);
    let plugins = [Plugin::parse(&[tes4(), top(b"NPC_", &player)].concat(), "Figures.esm".into()).unwrap()];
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
fn skill_preview_replaces_the_permanent_value_and_accounts_for_penalties_and_caps() {
    with_player(|g| {
        actor::add_damage(g, PLAYER, av::SURVIVAL, 4.0);
        assert_eq!(skill_description(g, av::SURVIVAL, 40, "Food."), "Survival 36 (-4), Food potency 154% (-6%)\nFood.");
        g.extra.entry(PLAYER).or_default().av_temporary.insert(av::LOCKPICK, 10.0);
        assert_eq!(skill_description(g, av::LOCKPICK, 45, ""), "Lockpick 55 (+10), Locks: Average");
        assert_eq!(skill_description(g, av::LOCKPICK, 96, ""), "Lockpick 100 (+4), Locks: Very Hard");
        assert_eq!(skill_description(g, av::SCIENCE, 75, ""), "Science 75, Terminals: Hard");
    });
}
