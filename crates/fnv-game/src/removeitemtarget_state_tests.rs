//! RemoveItemTarget moves the units themselves: a damaged, modded weapon arrives in the
//! target as it left, and comes back the same way.

use crate::common::*;
use crate::{game::GameConfig, nvse_jip, Game, GameData};
use fnv_esm::{LoadOrder, Plugin, Schema};
use fnv_script::vm::XVal;
use fnv_script::FunctionTable;
use fnv_sim::inventory::Extra;
use fnv_sim::{FormId, FormStore, RefTable, SimConfig, World};

const GUN: u32 = 0x901;
const BOX: u32 = 0x902;
const BOX_REF: u32 = 0x903;
const CELL: u32 = 0x904;

struct Fixture {
    data: GameData,
    forms: FormStore,
    refs: RefTable,
}

fn fixture() -> Fixture {
    let npc = record(b"NPC_", 0, 0x7, &[sub(b"EDID", z("Player"))]);
    let weap = record(b"WEAP", 0, GUN, &[sub(b"EDID", z("RitGun")), sub(b"DATA", vec![0; 15])]);
    let cont = record(b"CONT", 0, BOX, &[sub(b"EDID", z("RitBox"))]);
    let cell = record(b"CELL", 0, CELL, &[sub(b"EDID", z("RitCell")), sub(b"DATA", vec![1])]);
    let box_ref = record(b"REFR", 0, BOX_REF, &[sub(b"EDID", z("RitBoxREF")), sub(b"NAME", BOX.to_le_bytes().to_vec()), sub(b"DATA", vec![0; 24])]);
    let children = group(CELL.to_le_bytes(), 6, &group(CELL.to_le_bytes(), 8, &box_ref));
    let raw = [
        tes4(),
        top(b"NPC_", &npc),
        top(b"CONT", &cont),
        top(b"WEAP", &weap),
        top(b"CELL", &group(0i32.to_le_bytes(), 2, &group(0i32.to_le_bytes(), 3, &[cell, children].concat()))),
    ]
    .concat();
    let plugins = [Plugin::parse(&raw, "RemoveItemTargetState.esm".into()).unwrap()];
    let lo = LoadOrder::new(&plugins).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    let schema = Schema::load_dir(root.join("fnv")).unwrap();
    let path = root.join("script/functions.json");
    let catalogue = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let forms = FormStore::build(&lo, &schema);
    let refs = RefTable::build(&lo, &schema);
    let data = GameData::build(&lo, &schema, FunctionTable::load(&path).unwrap(), &catalogue, &refs);
    Fixture { data, forms, refs }
}

fn units(g: &mut Game, holder: u32) -> Vec<(Option<f32>, u8, i32)> {
    g.world.inventory_mut(FormId(holder)).unwrap().groups().filter(|(i, _, _)| *i == FormId(GUN)).map(|(_, e, n)| (e.condition, e.mods, n)).collect()
}

#[test]
fn remove_item_target_keeps_condition_and_mods_both_ways() {
    let f = fixture();
    let mut g = Game::new(&f.data, World::new(&f.forms, &f.refs, SimConfig::default()), GameConfig { strict: true, ..Default::default() });
    g.player_entered(Some(FormId(CELL)));
    let worn = Extra { condition: Some(0.4), mods: 0b101, ..Extra::default() };
    g.world.inventory_mut(FormId::PLAYER_REF).unwrap().add_extra(FormId(GUN), 1, worn);

    nvse_jip::call(&mut g, "removeitemtarget", Some(FormId::PLAYER_REF), &[XVal::Ref(GUN), XVal::Ref(BOX_REF), XVal::Num(1.0)]).unwrap().unwrap();
    assert!(units(&mut g, FormId::PLAYER_REF.0).is_empty(), "the gun left the player");
    assert_eq!(units(&mut g, BOX_REF), vec![(Some(0.4), 0b101, 1)], "it arrives with its condition and mods");

    nvse_jip::call(&mut g, "removeitemtarget", Some(FormId(BOX_REF)), &[XVal::Ref(GUN), XVal::Ref(FormId::PLAYER_REF.0)]).unwrap().unwrap();
    assert!(units(&mut g, BOX_REF).is_empty(), "the box gave it back");
    assert_eq!(units(&mut g, FormId::PLAYER_REF.0), vec![(Some(0.4), 0b101, 1)], "and the player has it as it was");
}

#[test]
fn remove_item_target_takes_the_equipped_unit_off() {
    let f = fixture();
    let mut g = Game::new(&f.data, World::new(&f.forms, &f.refs, SimConfig::default()), GameConfig { strict: true, ..Default::default() });
    g.player_entered(Some(FormId(CELL)));
    let held = Extra { condition: Some(0.9), equipped: true, ..Extra::default() };
    g.world.inventory_mut(FormId::PLAYER_REF).unwrap().add_extra(FormId(GUN), 1, held);

    nvse_jip::call(&mut g, "removeitemtarget", Some(FormId::PLAYER_REF), &[XVal::Ref(GUN), XVal::Ref(BOX_REF), XVal::Num(1.0)]).unwrap().unwrap();
    let inv = g.world.inventory_mut(FormId(BOX_REF)).unwrap();
    let moved: Vec<Extra> = inv.groups().map(|(_, e, _)| e).collect();
    assert_eq!(moved.len(), 1);
    assert!(!moved[0].equipped, "a unit put in a container is not worn there");
    assert_eq!(moved[0].condition, Some(0.9));
    assert!(!g.world.inventory_mut(FormId::PLAYER_REF).unwrap().is_equipped(FormId(GUN)));
}
