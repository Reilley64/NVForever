//! Project the current rank's entry conditions onto weapons. Never equip a
//! candidate or run a script to preview a perk the player may not even own.
use super::*;
use crate::cond::{Condition, Operand, RunOn};
use crate::functions::{actor, refs, Args};

impl Game<'_> {
    /// Plain text shared by the level-up preview and the Pip-Boy. Only effects
    /// that actually select weapons contribute; a target restriction on its
    /// own (for example, a creature type) is not a weapon list.
    pub fn perk_weapon_section(&self, perk: FormId, rank: u8) -> String {
        let Some(def) = self.perk_def(perk) else { return String::new() };
        // As in entry_point_entries, ranks replace earlier ranks per point.
        let entries = def.entries.iter().filter_map(|e| match &e.effect {
            PerkEffect::EntryPoint(ep) if e.rank < rank => Some((e.rank, ep)),
            _ => None,
        });
        let mut filters = Vec::new();
        for (r, ep) in entries.clone() {
            if entries.clone().any(|(higher, other)| other.point == ep.point && higher > r) {
                continue;
            }
            let Some(conditions) = &ep.conditions else { continue };
            let weapon_tab = match ep.point {
                MODIFY_DAMAGE_THRESHOLD_DEFENDER => 2,
                CALCULATE_WEAPON_DAMAGE | CALCULATE_MY_CRITICAL_HIT_CHANCE | CALCULATE_MY_CRITICAL_HIT_DAMAGE
                | CALCULATE_TO_HIT_CHANCE | CALCULATE_GUN_SPREAD | MODIFY_ENEMY_CRITICAL_HIT_CHANCE
                | RELOAD_SPEED | EQUIP_SPEED | ACTION_POINT_COST | MODIFY_ATTACK_SPEED | KNOCKDOWN_CHANCE
                | MODIFY_WEAPON_STRENGTH_REQ | MODIFY_AIMING_MOVE_SPEED | MODIFY_CHANCE_FOR_AMMO_ITEM
                | MODIFY_DAMAGE_THRESHOLD_ATTACKER | MODIFY_THROWING_VELOCITY | MODIFY_ITEM_DAMAGE => 1,
                _ => continue,
            };
            // OR groups are local to one tab. Situational checks (e.g. sneaking)
            // do not restrict the list, nor do checks on the target's equipment.
            let mut groups = Vec::new();
            for tab in [0, weapon_tab] {
                let checks: Vec<_> = conditions.iter().filter(|(t, _)| *t == tab).map(|(_, c)| c).collect();
                for group in checks.split_inclusive(|c| !c.or) {
                    if group.iter().all(|c| self.weapon_check(c, tab == 0)) {
                        groups.push(group.to_vec());
                    }
                }
            }
            if !groups.is_empty() {
                filters.push(groups);
            }
        }
        if filters.is_empty() {
            return String::new();
        }
        let mut names = Vec::new();
        for w in self.data.forms_of_type(40) { // WEAP
            if self.is_item_playable(w) && filters.iter().any(|groups| {
                groups.iter().all(|group| group.iter().any(|c| self.perk_weapon_passes(w, c)))
            }) {
                let name = crate::nvse::shown_name(self, w);
                if !name.trim().is_empty() {
                    names.push(name.trim().to_owned());
                }
            }
        }
        names.sort_by_cached_key(|s| s.to_lowercase());
        names.dedup();
        if names.is_empty() { String::new() } else { format!("\n\nAffected weapons\n{}", names.join(", ")) }
    }

    fn weapon_check(&self, c: &Condition, owner: bool) -> bool {
        if !matches!(c.run_on, RunOn::Subject) {
            return false;
        }
        match c.function {
            72 | 372 => !owner, // GetIsID, IsInList on the weapon itself
            108 | 109 | 399 => true, // GetWeaponAnimType, IsWeaponSkillType, IsWeaponInList
            182 => { // GetEquipped can also name armour or clothing.
                let Some(id) = Args(&c.params).opt_form(0) else { return false };
                self.data.sig(id) == Some(*b"WEAP") || (self.data.sig(id) == Some(*b"FLST")
                    && refs::list_members(self, id).iter().any(|&f| self.data.sig(f) == Some(*b"WEAP")))
            }
            _ => false,
        }
    }

    fn perk_weapon_passes(&self, w: FormId, c: &Condition) -> bool {
        let a = Args(&c.params);
        let value = match c.function {
            72 => f64::from(a.opt_form(0) == Some(w)),
            108 => self.data.weapon_anim_types.get(&w).copied().map_or(1, actor::weapon_anim_code) as f64,
            109 => f64::from(a.code(0).is_ok_and(|code| self.data.weapon_skills.get(&w) == Some(&i64::from(code)))),
            182 | 372 | 399 => f64::from(a.opt_form(0).is_some_and(|id| (c.function == 182 && id == w) || refs::list_members_contains(self, id, w))),
            _ => return false,
        };
        let rhs = match c.rhs {
            Operand::Value(n) => n,
            Operand::Global(Some(id)) => self.world.global(FormId(id)).unwrap_or_default() as f64,
            Operand::Global(None) => 0.0,
        };
        c.cmp.test(value, rhs)
    }
}
