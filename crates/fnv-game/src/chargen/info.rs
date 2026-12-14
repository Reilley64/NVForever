//! [design] Live figures above the AVIF text. Compare the pending sheet with and
//! without temporary effects, never with the sheet before the player spent points.

use super::{av, skill_name, Game, SpecialSheet};
use crate::combat::setting;
use crate::data::IngestibleDef;
use crate::functions::actor;
use crate::{aid, hacking, levelup, lockpick, repair};
use fnv_sim::FormId;

const PLAYER: FormId = FormId::PLAYER_REF;

#[derive(Clone, Copy)]
struct Figure {
    permanent: f64,
    shown: f64,
}

impl Figure {
    fn map(self, f: impl Fn(f64) -> f64) -> Self {
        Self { permanent: f(self.permanent), shown: f(self.shown) }
    }

    fn text(self, label: &str, unit: &str) -> String {
        let number = |v: f64| format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_string();
        let mut s = format!("{label} {}{unit}", number(self.shown));
        let delta = (self.shown * 100.0).round() - (self.permanent * 100.0).round();
        if delta != 0.0 {
            let sign = if delta > 0.0 { "+" } else { "" };
            s.push_str(&format!(" ({sign}{}{unit})", number(delta / 100.0)));
        }
        s
    }
}

fn describe(figures: Vec<String>, description: &str) -> String {
    let mut text = figures.join(", ");
    if !description.is_empty() {
        text.push('\n');
        text.push_str(description);
    }
    text
}

fn fixed(g: &Game, code: u16) -> bool {
    g.extra.get(&PLAYER).is_some_and(|e| e.actor_values.contains_key(&code))
}

// The game's permanent skill already includes the *current* attribute and Luck.
// Replace just that contribution, retaining tags, spent points and script modifiers.
fn skill(g: &Game, code: u16, preview: f64, attributes: Option<(Figure, Figure)>) -> Figure {
    let mut permanent = preview;
    let mut shown = preview;
    if av::SKILLS.contains(&code) && !fixed(g, code) {
        let other = preview - g.derived_skill(PLAYER, code);
        if let Some((primary, luck)) = attributes {
            permanent = other + g.skill_formula(code, primary.permanent, luck.permanent);
            shown = other + g.skill_formula(code, primary.shown, luck.shown);
        } else if let Some(primary) = av::governing_attribute(code) {
            let input = |c| av::capped(c, actor::inspect_permanent_actor_value(g, PLAYER, c));
            permanent = other + g.skill_formula(code, input(primary), input(av::LUCK));
        }
    }
    let raw = shown + actor::temporary(g, PLAYER, code) - actor::damage(g, PLAYER, code);
    Figure { permanent, shown: g.fold_codemod_av_layers(PLAYER, code, raw) }
}

impl SpecialSheet {
    fn attribute(&self, g: &Game, code: u16) -> Figure {
        let permanent = f64::from(self.values[(code - av::STRENGTH) as usize]);
        let raw = permanent + actor::temporary(g, PLAYER, code) - actor::damage(g, PLAYER, code);
        Figure { permanent, shown: g.fold_codemod_av_layers(PLAYER, code, raw) }.map(|v| av::capped(code, v))
    }

    /// The selected attribute and the values it changes on this sheet, including
    /// changes made on other pages (notably Luck). Empty prose suits the Vigor Tester.
    pub fn attribute_description(&self, g: &Game, code: u16, description: &str) -> String {
        if !av::SPECIALS.contains(&code) {
            return description.to_owned();
        }
        let primary = self.attribute(g, code);
        let luck = self.attribute(g, av::LUCK);
        let mut figures = vec![primary.text(&skill_name(g, code), "")];
        let stats: &[u16] = match code {
            av::STRENGTH => &[av::CARRY_WEIGHT, av::MELEE_DAMAGE],
            av::ENDURANCE => &[av::HEALTH, av::POISON_RESISTANCE, av::RAD_RESISTANCE, av::HEAL_RATE],
            av::AGILITY => &[av::ACTION_POINTS],
            av::LUCK => &[av::CRITICAL_CHANCE],
            _ => &[],
        };
        for &stat in stats {
            let base = actor::inspect_permanent_actor_value(g, PLAYER, stat);
            let projected = if fixed(g, stat) {
                Figure { permanent: base, shown: base }
            } else if stat == av::HEALTH {
                // Game::max_health uses permanent Endurance only.
                let change = primary.permanent - actor::inspect_permanent_actor_value(g, PLAYER, code);
                let hp = base + change * setting(g, "fAVDHealthEnduranceMult", 20.0);
                Figure { permanent: hp, shown: hp }
            } else {
                let formula = |value| g.derived_stat(stat, |_| value).unwrap();
                let live = actor::inspect_actor_value(g, PLAYER, code).unwrap_or_default();
                let other = base - formula(av::capped(code, live));
                primary.map(|v| other + formula(v))
            };
            // HP and AP are capacities here, not the amount left after use.
            let damage = if matches!(stat, av::HEALTH | av::ACTION_POINTS) { 0.0 } else { actor::damage(g, PLAYER, stat) };
            let raw = projected.shown + actor::temporary(g, PLAYER, stat) - damage;
            let value = Figure { shown: g.fold_codemod_av_layers(PLAYER, stat, raw), ..projected };
            let unit = if matches!(stat, av::POISON_RESISTANCE | av::RAD_RESISTANCE | av::CRITICAL_CHANCE) { "%" } else { "" };
            figures.push(value.text(&g.av_short_name(stat), unit));
        }
        if code == av::CHARISMA {
            figures.push(primary.map(|v| v * crate::followers::COMPANION_NERVE_PER_CHARISMA * 100.0).text("Companion Nerve", "%"));
        }
        if code == av::INTELLIGENCE {
            let int = primary.permanent as i32;
            let next = g.player_level() as i32 + 1;
            let points = match g.tweaks.skill_points {
                Some((base, per)) => levelup::custom_skill_points(base, per, int),
                None => levelup::skill_points(int, next),
            };
            figures.push(format!("Base points next level {points}"));
        }
        if code == av::LUCK {
            figures.push(luck.map(|l| g.skill_formula(av::BARTER, 0.0, l) - g.skill_formula(av::BARTER, 0.0, 0.0)).text("All skills bonus", ""));
        }
        for s in av::SKILLS.filter(|&s| s != av::BIG_GUNS && av::governing_attribute(s) == Some(code)) {
            let value = skill(g, s, actor::inspect_permanent_actor_value(g, PLAYER, s), Some((primary, luck)));
            figures.push(value.map(|v| av::capped(s, v).round()).text(&skill_name(g, s), ""));
        }
        describe(figures, description)
    }
}

/// `preview` is the absolute permanent skill on the tag or level-up sheet, not a delta.
/// Identify the skill by actor value throughout: AVIF names are display text only.
pub fn skill_description(g: &mut Game, code: u16, preview: i32, description: &str) -> String {
    if !av::SKILLS.contains(&code) {
        return description.to_owned();
    }
    skill_text(g, code, skill(g, code, f64::from(preview), None), description)
}

/// The Stats row and its description use the same numbers, including effects on
/// the governing attribute. Return the uncapped current and permanent values.
pub fn current_skill(g: &Game, code: u16, description: &str) -> (f64, f64, String) {
    let levels = skill(g, code, actor::inspect_permanent_actor_value(g, PLAYER, code), None);
    (levels.shown, levels.permanent, skill_text(g, code, levels, description))
}

fn skill_text(g: &Game, code: u16, levels: Figure, description: &str) -> String {
    let value = levels.map(|v| av::capped(code, v));
    let display = if g.tweaks.detailed_stats { levels } else { value };
    let mut figures = vec![display.map(f64::round).text(&skill_name(g, code), "")];
    match code {
        av::BARTER => {
            // [documented: nvf-play menu::barter::Prices, before vendor discounts]
            figures.push(value.map(|v| (100.0 * setting(g, "fBarterBuyBase", 1.55) + v * setting(g, "fBarterBuyMult", -0.45)).max(100.0)).text("Buy", "%"));
            figures.push(value.map(|v| (100.0 * setting(g, "fBarterSellBase", 0.45) + v * setting(g, "fBarterSellMult", 0.45)).min(100.0)).text("Sell", "%"));
        }
        av::ENERGY_WEAPONS | av::EXPLOSIVES | av::GUNS | av::MELEE_WEAPONS | av::UNARMED | av::BIG_GUNS => {
            // [documented: fnv-combat damage.rs, the skill multiplier alone]
            figures.push(value.map(|v| 100.0 * setting(g, "fDamageSkillBase", 0.5) + v * setting(g, "fDamageSkillMult", 0.5)).text("Damage", "%"));
            if code == av::UNARMED {
                figures.push(value.map(|v| g.derived_stat(av::UNARMED_DAMAGE, |_| v).unwrap()).text("Base unarmed damage", ""));
            }
        }
        av::MEDICINE | av::SURVIVAL => {
            let (flag, label) = if code == av::MEDICINE { (IngestibleDef::MEDICINE, "Medicine potency") } else { (IngestibleDef::FOOD, "Food potency") };
            let read = |name: &str| setting(g, name, aid::SETTINGS.iter().find(|(n, _)| *n == name).map_or(0.0, |s| s.1));
            figures.push(value.map(|v| 100.0 * aid::potency(flag, v, v, read)).text(label, "%"));
        }
        av::REPAIR => figures.push(value.map(|v| f64::from(repair::kit_condition(0.0, v as f32)) * 100.0).text("Kit restoration", "%")),
        av::LOCKPICK => {
            let level = [100, 75, 50, 25, 0].into_iter().map(lockpick::Level::of).find(|l| l.required_skill().is_some_and(|n| n <= value.shown as f32)).unwrap();
            figures.push(format!("Locks: {}", level.name()));
        }
        av::SCIENCE => {
            let settings = hacking::Settings::default();
            let level = (0..=4).rev().map(hacking::Difficulty::from_code).find(|&d| hacking::may_hack(value.shown as f32, d, &settings).is_ok()).unwrap();
            figures.push(format!("Terminals: {}", level.name()));
        }
        av::SNEAK => {
            let mult = crate::detection::Settings::read(g).skill_mult;
            figures.push(value.map(|v| mult * v).text("Detection reduction", ""));
        }
        av::SPEECH => figures.push(format!("Checks up to {:.0}", value.shown)),
        _ => {}
    }
    describe(figures, description)
}

#[cfg(test)]
mod tests;
