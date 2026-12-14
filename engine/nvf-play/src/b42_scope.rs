//! B42-style scopes: the player's tweak that makes a scoped gun aim as the B42 Optics mod
//! (0.21b, Nexus 81641) does, natively, with the mod's folder read as data only
//! [design: the owner's request 2026-12-14; local patch, not upstream].
//!
//! - **Data** [observed: the mod's files]: `Config\B42Optics\Guns\<EditorID>.ini` gives a
//!   weapon its lens, `[0] 0=scale|x|y|z|roll|eye|reticle scale|reticle texture|lens model`
//!   ([`GunOptics`]); `Config\B42Optics\Settings.ini` the lens picture's size and two
//!   switches ([`Settings`]). A weapon whose EditorID does not resolve is skipped, as the
//!   mod's script does (`EditorIDToFormID`, `IsFormValid`).
//! - **What happens** [observed: `ln_B42Optics.txt`, handlers named in each function's
//!   notes]: the world view does not zoom (`aim_zoom`); the first-person view narrows to the
//!   weapon's Sight FOV over 0.125 s while the eye moves back to the config's distance
//!   (nvforever `player_body`); a second camera draws the magnified world on the mod's own
//!   lens mesh with its reticle, eyebox shadow, rim shadow and glass, the picture sliding
//!   and the shadow closing in as the gun points off the eye, all faded with the aim's
//!   timer (nvforever `scope_view`); the sway waits until the scope has settled; the wheel
//!   or the D-pad steps the magnification; hotkeys, Toggle POV, the Pip-Boy and sprinting
//!   are held while scoped ([`crate::bindings::ControlHold`]).
//! - **Not run**: with the tweak on, the mod's Script Runner files `ln_B42Optics.txt` and
//!   ISControl's `ln_ISControl.txt` are withheld (`fnv_game::script_runner`), so the two do
//!   not both drive the scope.
//!
//! Log lines: `b42 scopes: …` (the data read, a scope up or down, a zoom step).

use bevy::prelude::*;
use fnv_sim::FormId;
use std::collections::HashMap;

use crate::aim_zoom::Scope;
use crate::{PlayState, PlaySet};

/// The mod's gun configs, a Data folder [observed: B42 Optics 0.21b].
pub const GUNS_FOLDER: &str = "Config\\B42Optics\\Guns";
/// Its settings [observed].
pub const SETTINGS_FILE: &str = "Config\\B42Optics\\Settings.ini";
/// The radius of the lens mesh's discs at scale 1, model units [observed: `LensN.nif`,
/// every disc ±1.34 in Y and Z].
pub const LENS_RADIUS: f32 = 1.34;
/// The zoom step's click, under `Data\Sound` [observed: `B42OCLN`, `B42OVFb`].
pub const ZOOM_SOUND: &str = "fx\\B42\\Optics\\sc.wav";
/// Its loudness: the clone's static attenuation −25 dB [observed: `SetSoundTraitNumeric xnY 3 -25`].
pub const ZOOM_SOUND_GAIN: f32 = 0.056_234;
/// The full-screen vignette laid over the world while scoped [observed: `B42Optics.xml`].
pub const VIGNETTE_TEXTURE: &str = "textures\\B42\\Optics\\UIvignette.dds";
/// The aim timer's start and end ([`timer_step`]) [observed: `B42O2`, `B42O3`].
pub const TIMER_START: f32 = 2.0;
pub const TIMER_END: f32 = -0.15;
/// Seconds the sway takes to come back once the scope has settled [hypothesis: the
/// `fGunWobbleChaseDriftTime` B42 goes back to, 0.75; the original's wobble chases its new
/// point over it].
pub const SWAY_RETURN_SECONDS: f32 = 0.75;
/// Seconds the held controls stay held after the scope goes [observed: `B42OSwchB`, `CallAfter 0.1`].
const RELEASE_SECONDS: f32 = 0.1;

/// One weapon's lens, from its `Guns\<EditorID>.ini` [observed: how `ln_B42Optics.txt` uses
/// `*OPTb` 0–8].
#[derive(Debug, Clone, PartialEq)]
pub struct GunOptics {
    /// `B42LensS`'s scale: the lens is [`LENS_RADIUS`] times it across.
    pub scale: f32,
    /// `B42Lens`'s place in the weapon model's root frame (+X down the barrel, +Y up).
    pub lens: [f32; 3],
    /// The reticle's roll about the barrel, degrees (`AGRD`'s rotation).
    pub roll: f32,
    /// The eye's distance behind the lens at a 55° first-person field of view (`ISCP`).
    pub eye: f32,
    /// Added to 3.14 in the reticle's texture scale.
    pub reticle_extra: f32,
    /// The reticle texture, without `textures\` and `.dds`.
    pub reticle: String,
    /// The lens mesh, without `meshes\`.
    pub lens_model: String,
}

impl GunOptics {
    /// A config line's value (`0.85|0.776|…|B42\Optics\LensN.nif`); `None` with fewer than
    /// nine fields, as the mod warns of a broken config [observed: the restart block].
    pub fn parse(value: &str) -> Option<GunOptics> {
        let f: Vec<&str> = value.split('|').map(str::trim).collect();
        if f.len() < 9 {
            return None;
        }
        let n = |i: usize| f[i].parse::<f32>().ok().filter(|v| v.is_finite());
        Some(GunOptics {
            scale: n(0)?,
            lens: [n(1)?, n(2)?, n(3)?],
            roll: n(4)?,
            eye: n(5)?,
            reticle_extra: n(6)?,
            reticle: f[7].to_string(),
            lens_model: f[8].to_string(),
        })
    }

    /// The picture disc's radius in the weapon model (`PRJ` is drawn at 0.99).
    pub fn lens_radius(&self) -> f32 {
        LENS_RADIUS * 0.99 * self.scale
    }

    /// The reticle's texture path.
    pub fn reticle_texture(&self) -> String {
        format!("textures\\{}.dds", self.reticle.trim_start_matches(['\\', '/']))
    }

    /// The lens mesh's path.
    pub fn lens_mesh(&self) -> String {
        format!("meshes\\{}", self.lens_model.trim_start_matches(['\\', '/']))
    }

    /// The rim shadow's texture: `shad` + the mesh name's last letter + `0` [observed:
    /// `B42OSwsh`; `LensN` → `shadN0`, `LensRedGlareR` → `shadR0`].
    pub fn rim_texture(&self) -> String {
        let stem = self.lens_model.rsplit(['\\', '/']).next().unwrap_or("").trim_end_matches(".nif").trim_end_matches(".NIF");
        let letter = stem.chars().last().unwrap_or('N');
        format!("textures\\B42\\Optics\\shad{letter}0.dds")
    }

    /// The eye's distance behind the lens at the first-person field of view `fov` (degrees)
    /// [observed: `B42O7`, `*OPTb 5 * (55 / F)`].
    pub fn eye_distance(&self, fov: f32) -> f32 {
        self.eye * 55.0 / fov.max(1.0)
    }
}

/// `Settings.ini`'s `[0]` [observed].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// The lens picture's side, pixels.
    pub resolution: u32,
    /// ISControl's sideways and vertical motion cancelled (0 none, 1 all).
    pub hv_comp: f32,
    /// The eyebox shadow grows as the eye moves away from the lens.
    pub eyebox_scaling: bool,
}

impl Default for Settings {
    /// The shipped file's values [observed].
    fn default() -> Settings {
        Settings { resolution: 512, hv_comp: 1.0, eyebox_scaling: true }
    }
}

/// `key=value` lines of an INI section, keys lower case.
fn ini_section(text: &str, section: &str) -> Vec<(String, String)> {
    let mut on = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with(';') || line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            on = name.trim().eq_ignore_ascii_case(section);
            continue;
        }
        if let (true, Some((k, v))) = (on, line.split_once('=')) {
            out.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    out
}

/// A gun config file's lens (`[0] 0=…`).
pub fn parse_gun_ini(text: &str) -> Option<GunOptics> {
    ini_section(text, "0").into_iter().find(|(k, _)| k == "0").and_then(|(_, v)| GunOptics::parse(&v))
}

/// `Settings.ini`, missing keys at the shipped values.
pub fn parse_settings(text: &str) -> Settings {
    let mut s = Settings::default();
    for (k, v) in ini_section(text, "0") {
        let n = v.parse::<f32>().ok().filter(|v| v.is_finite());
        match (k.as_str(), n) {
            ("resolution", Some(n)) => s.resolution = (n as u32).clamp(64, 4096),
            ("ischvcomp", Some(n)) => s.hv_comp = n.clamp(0.0, 1.0),
            ("eyeboxscaling", Some(n)) => s.eyebox_scaling = n == 1.0,
            _ => {}
        }
    }
    s
}

/// One frame of the aim timer: 8 a second down to 0.05, then 1 [observed: `B42O3`].
pub fn timer_step(t: f32, dt: f32) -> f32 {
    (t - dt * if t > 0.05 { 8.0 } else { 1.0 }).max(TIMER_END)
}

/// The first-person field of view's share of the way to the weapon's (0 the player's, 1
/// the Sight FOV) at timer `t`, moving from `from` to `to` over the timer's first 0.125 s
/// [observed: `B42O3`, `Lerp to from (clamp (t - 1) 0 1)`].
pub fn fov_share(from: f32, to: f32, t: f32) -> f32 {
    to + (from - to) * (t - 1.0).clamp(0.0, 1.0)
}

/// The fade (0 out, 1 in) at timer `t`; `inward` the aim's direction [observed: `B42OY`,
/// `abs (clamp (t - d) 0 1 - d)`]: in, 0→1 over the first 0.125 s; out, held at 1 for 0.125
/// s, then to 0 over 0.17 s.
pub fn fade(t: f32, inward: bool) -> f32 {
    let d = f32::from(u8::from(inward));
    ((t - d).clamp(0.0, 1.0) - d).abs()
}

/// The picture's and the reticle's alpha for fade `x` [observed: `B42OYm`, `remap x 0.7 1 0 1`].
pub fn picture_alpha(x: f32) -> f32 {
    ((x - 0.7) / 0.3).clamp(0.0, 1.0)
}

/// The eyebox shadow's alpha [observed: `B42OYm`: twice as fast going in].
pub fn shadow_alpha(x: f32, inward: bool) -> f32 {
    if inward { (2.0 * x).clamp(0.0, 1.0) } else { x.clamp(0.0, 1.0) }
}

/// The eyebox shadow's slide off the lens at timer `t` (0 centred, 0.5 aside) [observed:
/// `B42OYm`, `0.5 - abs (clamp (t - 1) 0 1 - d) * 0.5`].
pub fn shadow_slide(t: f32, inward: bool) -> f32 {
    let d = f32::from(u8::from(inward));
    0.5 - ((t - 1.0).clamp(0.0, 1.0) - d).abs() * 0.5
}

/// How settled the scope is going in (0 rising, 1 settled): runs once the fade is full
/// [observed: `B42OY`, `abs (clamp t 0 1 - d) * (fade >= 1)`].
pub fn settle(t: f32) -> f32 {
    if fade(t, true) < 1.0 { 0.0 } else { (t.clamp(0.0, 1.0) - 1.0).abs() }
}

/// The eyebox's texture offset for the scope's far point at `(x, y)` on the screen (0..1,
/// left to right, top to bottom, WorldToScreen's) [observed: `B42OXa`]: gain 6 about the
/// middle, at most half the texture.
pub fn eyebox(x: f32, y: f32) -> (f32, f32) {
    ((3.0 - 6.0 * x).clamp(-0.5, 0.5), (-3.0 + 6.0 * y).clamp(-0.5, 0.5))
}

/// The reticle's texture scale [observed: `B42O9`, `B42OX`]: `fov` the first-person field
/// of view now, `isc` ISControl's fore-aft share (`xjO`), `base`/`sight` the Sight FOV
/// without and with the zoom step (a reticle in the first focal plane grows with the zoom).
pub fn reticle_scale(g: &GunOptics, fov: f32, isc: f32, base: f32, sight: f32) -> f32 {
    let near = (55.0 * g.eye - isc * fov).max(1e-3);
    55.0 / near * g.scale * (3.14 + g.reticle_extra) / (base / sight.max(1e-3)).max(1e-3)
}

/// The eyebox shadow's texture scale [observed: `B42O9`, `clamp (1.1 - xjO / 3.6) 1.1 9`;
/// the mesh's own 1 with EyeboxScaling off].
pub fn shadow_scale(isc: f32, scaling: bool) -> f32 {
    if scaling { (1.1 - isc / 3.6).clamp(1.1, 9.0) } else { 1.0 }
}

/// The lens camera's field of view, degrees [observed: `B42O8`]: `world` the world's field
/// of view setting (degrees across 4:3), `fov` the first-person one now, `distance` the
/// eye's from the lens, `sight` the Sight FOV with the zoom step.
pub fn lens_fov(world: f32, g: &GunOptics, fov: f32, distance: f32, sight: f32) -> f32 {
    let w = world.max(11.0);
    102.27 / (w - 10.0) * g.scale / (fov.max(1.0) / w) / distance.max(0.1) * sight
}

/// The Sight FOV one zoom step (`dir` +1 in, −1 out) from `sight`, for a weapon whose own is
/// `base` [observed: `B42OVF`]: levels of 75/FOV, at most three past the weapon's, never
/// wider than it.
pub fn zoom_step(base: f32, sight: f32, dir: f32) -> f32 {
    let mut w = (75.0 / sight - 75.0 / base + dir).clamp(0.0, 3.0);
    if w > 0.0 && w < 0.98 {
        w = 0.0;
    }
    75.0 / (75.0 / base + w)
}

/// The scope's far point's sideways drop during a zoom step's impulse `k` (1 → 0), model
/// units at 1200 [observed: `B42OVFb`, `-140 * ((1 - abs (0.5 - k) * 2) ^ 3)`].
pub fn impulse_drop(k: f32) -> f32 {
    -140.0 * (1.0 - (0.5 - k).abs() * 2.0).clamp(0.0, 1.0).powi(3)
}

/// ISControl's motion compensation [observed: `B42O7`] for the gun's sight moved `d` off its
/// held line by a clip (in any frame; `barrel` the axis, unit): the part lined up away — all
/// the sideways and vertical motion times `hv`, and 0.3 of a backward one — and ISControl's
/// fore-aft value for the eye distance and the shadow (`xjH × xjZ`: 0.7 of a backward move, a
/// forward one whole, negated).
pub fn compensate(d: Vec3, barrel: Vec3, hv: f32) -> (Vec3, f32) {
    let along = d.dot(barrel);
    let side = d - barrel * along;
    let back = if along < 0.0 { 0.3 * along } else { 0.0 };
    let isc = -along;
    let isc = if isc >= 0.0 { isc * 0.7 } else { isc };
    (side * hv + barrel * back, isc)
}

/// What nvforever tells of the scope's drawing each frame (`player_body`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnScope {
    /// The first-person field of view now, degrees.
    pub fov: f32,
    /// How much bigger the arms are drawn across the view ([`crate::aim_zoom`]'s view over
    /// the first-person field of view).
    pub arms_k: f32,
    /// ISControl's fore-aft value ([`compensate`]).
    pub isc: f32,
}

impl Default for DrawnScope {
    fn default() -> DrawnScope {
        DrawnScope { fov: 55.0, arms_k: 1.0, isc: 0.0 }
    }
}

/// The tweak's data and the scope's state.
#[derive(Resource, Debug, Default)]
pub struct B42Scope {
    /// The tweak (kept in step each frame).
    pub on: bool,
    /// The Clear Scope tweak: no eyebox blackout off the eye, the picture clamped at its edge.
    pub clear: bool,
    /// The weapons with a lens.
    pub guns: HashMap<FormId, GunOptics>,
    pub settings: Settings,
    /// The file roots' generation the data was read for.
    read_for: Option<u64>,
    /// The weapon whose scope is up or going.
    pub weapon: Option<FormId>,
    /// Scoped now (the gate passed).
    pub aimed: bool,
    /// The aim timer and its direction.
    pub t: f32,
    pub inward: bool,
    /// The first-person field of view's share of the way to the Sight FOV, and where the
    /// transition started.
    pub share: f32,
    share_from: f32,
    /// The weapon's Sight FOV (no zoom step) while scoped.
    pub base: f32,
    /// The zoom step's offset from it, per weapon, for the session [observed: `*B42OMR`].
    zoom: HashMap<FormId, f32>,
    /// The zoom step's impulse (1 → 0) and the Sight FOV it brings.
    pub impulse: f32,
    pending: Option<f32>,
    /// Seconds since the scope settled (the sway's return).
    settled_for: f32,
    /// Seconds the controls stay held after the scope went.
    release: f32,
    /// What nvforever drew.
    pub drawn: DrawnScope,
}

impl B42Scope {
    /// The lens of `w` under the tweak.
    pub fn gun(&self, w: FormId) -> Option<&GunOptics> {
        if self.on { self.guns.get(&w) } else { None }
    }

    /// The lens of the scope up or going.
    pub fn current(&self) -> Option<&GunOptics> {
        self.gun(self.weapon?)
    }

    /// The scope is up or still fading.
    pub fn showing(&self) -> bool {
        self.weapon.is_some() && (self.aimed || self.t > TIMER_END)
    }

    /// The fade now.
    pub fn fade(&self) -> f32 {
        if self.weapon.is_none() { 0.0 } else { fade(self.t, self.inward) }
    }

    /// The Sight FOV with the zoom step.
    pub fn sight(&self) -> f32 {
        self.base + self.weapon.and_then(|w| self.zoom.get(&w)).copied().unwrap_or(0.0)
    }

    /// The share of the scope's sway shown: none while it comes up, back over
    /// [`SWAY_RETURN_SECONDS`] once settled [observed: Steady's copy and the wobble settings,
    /// `B42OYa`; hypothesis: the return's shape].
    pub fn sway_share(&self) -> f32 {
        if !self.aimed {
            return 1.0;
        }
        crate::ease::smoothstep(0.0, SWAY_RETURN_SECONDS, self.settled_for)
    }

    /// Read the mod's files when the file roots change (and once at the start).
    fn read(&mut self, combat: &crate::combat::Combat) {
        let gen = fnv_game::mod_files::roots_generation();
        if self.read_for == Some(gen) {
            return;
        }
        self.read_for = Some(gen);
        self.guns.clear();
        if let Some(text) = fnv_game::mod_files::read_data_file(SETTINGS_FILE) {
            self.settings = parse_settings(&fnv_util::text::decode(&text));
        }
        let files = fnv_game::mod_files::files_under(GUNS_FOLDER);
        let (mut found, mut missing, mut broken) = (0, Vec::new(), Vec::new());
        for rel in files.iter().filter(|f| f.to_ascii_lowercase().ends_with(".ini") && !f.contains('\\')) {
            let edid = &rel[..rel.len() - 4];
            let Some(gun) = fnv_game::mod_files::read_data_file(&format!("{GUNS_FOLDER}\\{rel}")).and_then(|b| parse_gun_ini(&fnv_util::text::decode(&b))) else {
                broken.push(edid.to_string());
                continue;
            };
            match combat.forms.weapons.iter().find(|(_, w)| w.edid.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(edid))) {
                Some((id, _)) => {
                    self.guns.insert(*id, gun);
                    found += 1;
                }
                None => missing.push(edid.to_string()),
            }
        }
        if !files.is_empty() {
            info!(
                "b42 scopes: {found} weapons with a lens from {GUNS_FOLDER} ({} files; not loaded: {missing:?}; broken: {broken:?}), picture {}², ISCHVComp {}, EyeboxScaling {}",
                files.len(),
                self.settings.resolution,
                self.settings.hv_comp,
                self.settings.eyebox_scaling
            );
        }
    }

    /// One frame: the gate (`scoped`: the weapon whose B42 scope `aim_zoom` put up), the
    /// timer, the field of view's share, the settle.
    fn step(&mut self, scoped: Option<(FormId, f32)>, dt: f32) -> Option<bool> {
        let mut edge = None;
        match (scoped, self.aimed) {
            (Some((w, base)), false) => {
                self.weapon = Some(w);
                self.base = base;
                self.aimed = true;
                self.inward = true;
                self.t = TIMER_START;
                self.share_from = self.share;
                self.settled_for = 0.0;
                edge = Some(true);
            }
            (None, true) => {
                self.aimed = false;
                self.inward = false;
                self.t = TIMER_START;
                self.share_from = self.share;
                self.release = RELEASE_SECONDS;
                edge = Some(false);
            }
            _ => {}
        }
        if self.weapon.is_some() && self.t > TIMER_END {
            self.t = timer_step(self.t, dt);
            self.share = fov_share(self.share_from, if self.inward { 1.0 } else { 0.0 }, self.t);
        }
        if self.aimed && settle(self.t) >= 1.0 {
            self.settled_for += dt;
        }
        if !self.aimed && self.t <= TIMER_END {
            self.weapon = None;
            self.share = 0.0;
        }
        self.release = (self.release - dt).max(0.0);
        edge
    }

    /// A zoom step (`dir` ±1) or back to the weapon's own (`None`) [observed: `B42OVFa`,
    /// `B42OVF`, the reset key]; whether one starts.
    fn zoom_input(&mut self, dir: Option<f32>) -> bool {
        let sight = self.sight();
        let next = match dir {
            Some(d) if self.impulse <= 0.6 => zoom_step(self.base, sight, d),
            Some(_) => return false,
            None => self.base,
        };
        if (next - sight).abs() < 1e-4 {
            return false;
        }
        self.impulse = 1.0;
        self.pending = Some(next);
        true
    }

    /// The impulse runs down at 4 a second; the new Sight FOV takes over below 0.45
    /// [observed: `B42OVFb`].
    fn impulse_step(&mut self, dt: f32) -> Option<f32> {
        if self.impulse <= 0.0 {
            return None;
        }
        self.impulse = (self.impulse - dt * 4.0).clamp(0.0, 1.0);
        if self.impulse < 0.45 {
            if let (Some(next), Some(w)) = (self.pending.take(), self.weapon) {
                self.zoom.insert(w, next - self.base);
                return Some(next);
            }
        }
        None
    }

    /// The controls held now ([`crate::bindings::ControlHold::scope`]).
    pub fn holds_controls(&self) -> bool {
        self.aimed || self.release > 0.0
    }
}

pub struct B42ScopePlugin;

impl Plugin for B42ScopePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<B42Scope>().add_message::<crate::sfx::ScaledSoundPath>().add_systems(Update, drive.in_set(PlaySet::Sync).after(crate::aim_zoom::zoom));
    }
}

/// The input of a zoom step: the mouse wheel and the middle button, the D-pad.
type ZoomInput<'w, 's> = (
    Option<Res<'w, bevy::input::mouse::AccumulatedMouseScroll>>,
    crate::pad::ActionButtons<'w, MouseButton>,
    crate::pad::ActionPads<'w, 's>,
);

#[allow(clippy::too_many_arguments)]
fn drive(
    time: Res<Time>,
    state: Res<State<PlayState>>,
    scope: Res<Scope>,
    tweaks: Option<Res<crate::tweaks::TweakSettings>>,
    combat: Option<Res<crate::combat::Combat>>,
    mut b: ResMut<B42Scope>,
    (scroll, mouse, pads): ZoomInput,
    mut hold: Option<ResMut<crate::bindings::ControlHold>>,
    mut sounds: MessageWriter<crate::sfx::ScaledSoundPath>,
) {
    let on = tweaks.as_ref().is_some_and(|t| t.b42_scopes);
    let clear = tweaks.as_ref().is_none_or(|t| t.b42_clear_scope);
    if b.clear != clear {
        b.clear = clear;
    }
    if b.on != on {
        b.on = on;
        info!("b42 scopes: {}", if on { "on (the mod's ln_B42Optics.txt and ln_ISControl.txt are not run)" } else { "off" });
    }
    fnv_game::script_runner::set_native_b42_scopes(on);
    if let Some(c) = combat.as_deref() {
        b.read(c);
    }
    let dt = time.delta_secs().min(0.25);
    let scoped = scope.weapon.filter(|_| scope.on && scope.b42).map(|w| (w, scope.sight_fov));
    let edid = |w: Option<FormId>| w.and_then(|w| combat.as_deref()?.forms.weapons.get(&w)?.edid.clone()).unwrap_or_else(|| "?".into());
    match b.step(scoped, dt) {
        Some(true) => info!("b42 scopes: {} up, sight FOV {:.1}° (zoomed {:.1}°), lens picture {}²", edid(b.weapon), b.base, b.sight(), b.settings.resolution),
        Some(false) => info!("b42 scopes: {} down", edid(b.weapon)),
        None => {}
    }
    if b.aimed && *state.get() == PlayState::Playing && !crate::quick_loot::holds_input() {
        let notches = scroll.as_ref().map_or(0.0, |s| s.delta.y);
        let pad = |btn: GamepadButton| pads.iter().any(|p| p.just_pressed(btn));
        let dir = if notches > 0.0 || pad(GamepadButton::DPadUp) {
            Some(Some(1.0))
        } else if notches < 0.0 || pad(GamepadButton::DPadDown) {
            Some(Some(-1.0))
        } else if mouse.just_pressed(MouseButton::Middle) || pad(GamepadButton::DPadLeft) || pad(GamepadButton::DPadRight) {
            Some(None)
        } else {
            None
        };
        if let Some(dir) = dir {
            if b.zoom_input(dir) {
                sounds.write(crate::sfx::ScaledSoundPath { path: ZOOM_SOUND.into(), gain: ZOOM_SOUND_GAIN });
            }
        }
    }
    if let Some(sight) = b.impulse_step(dt) {
        info!("b42 scopes: zoom {sight:.1}° (×{:.2} the weapon's)", b.base / sight.max(1e-3));
    }
    let held = b.holds_controls();
    if let Some(h) = hold.as_deref_mut().filter(|h| h.scope != held) {
        h.scope = held;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic fixtures exercise the file format without bundling the mod's configs.
    const SAMPLE: &str = r"1.134|-0.5|9.25|0.0001|0|5|0|test\grid|B42\Optics\LensN.nif";

    fn sample_lens() -> GunOptics {
        GunOptics::parse(SAMPLE).unwrap()
    }

    #[test]
    fn gun_config_parses_offsets_and_asset_paths() {
        let file = format!("[0]\r\n0={SAMPLE}\r\n");
        let r = parse_gun_ini(&file).unwrap();
        assert_eq!((r.scale, r.lens, r.eye), (1.134, [-0.5, 9.25, 0.0001], 5.0));
        assert_eq!(r.lens_mesh(), r"meshes\B42\Optics\LensN.nif");
        assert_eq!(r.reticle_texture(), r"textures\test\grid.dds");
        assert!((r.lens_radius() - 1.34 * 0.99 * 1.134).abs() < 1e-5);
        let tilted = GunOptics::parse("1|0|-1|0|-0.5|4|1.25|grid|lens.nif").unwrap();
        assert_eq!((tilted.roll, tilted.reticle_extra), (-0.5, 1.25));
        // Fewer than nine fields is a broken config.
        assert!(GunOptics::parse("1|2|3|4|5|6|7|tex").is_none());
        assert!(parse_gun_ini("[1]\n0=1|2|3|4|5|6|7|t|m").is_none());
    }

    #[test]
    fn the_rim_texture_follows_the_lens_meshs_last_letter() {
        let mut lens = sample_lens();
        for letter in ['N', 'R', 'L'] {
            lens.lens_model = format!("test\\Lens{letter}.nif");
            assert_eq!(lens.rim_texture(), format!("textures\\B42\\Optics\\shad{letter}0.dds"));
        }
    }

    #[test]
    fn settings_read_the_shipped_file_and_default_the_rest() {
        let file = "[0]\r\n\r\n; comment\r\nRESOLUTION=512\r\nDOF=0\r\nISCHVComp=1\r\nEyeboxScaling=1\r\n[1]\r\n0=weapons\\scope\\mildot_o\r\n";
        assert_eq!(parse_settings(file), Settings { resolution: 512, hv_comp: 1.0, eyebox_scaling: true });
        assert_eq!(parse_settings("[0]\nRESOLUTION=1024\nISCHVComp=0.5\nEyeboxScaling=0\n"), Settings { resolution: 1024, hv_comp: 0.5, eyebox_scaling: false });
        assert_eq!(parse_settings(""), Settings::default());
    }

    /// Frames of `dt` until `t` is at or below `until`; the seconds taken.
    fn run_timer(mut t: f32, until: f32, dt: f32) -> (f32, f32) {
        let mut s = 0.0;
        while t > until {
            t = timer_step(t, dt);
            s += dt;
        }
        (t, s)
    }

    #[test]
    fn the_aim_timer_runs_fast_then_slow() {
        let dt = 1.0 / 1000.0;
        let (_, to_one) = run_timer(TIMER_START, 1.0, dt);
        assert!((to_one - 0.125).abs() < 0.002, "{to_one}");
        let (_, to_end) = run_timer(TIMER_START, TIMER_END, dt);
        assert!((to_end - 0.444).abs() < 0.01, "{to_end}");
        assert_eq!(timer_step(TIMER_END, 1.0), TIMER_END);
    }

    #[test]
    fn the_first_person_fov_moves_over_the_first_eighth_of_a_second() {
        // In from the player's (share 0) to the Sight FOV's (1).
        assert_eq!(fov_share(0.0, 1.0, 2.0), 0.0);
        assert!((fov_share(0.0, 1.0, 1.5) - 0.5).abs() < 1e-6);
        assert_eq!(fov_share(0.0, 1.0, 1.0), 1.0);
        assert_eq!(fov_share(0.0, 1.0, 0.2), 1.0);
        // Out part-way: from where it was.
        assert!((fov_share(0.6, 0.0, 1.5) - 0.3).abs() < 1e-6);
        // At 25° the eye moves back from 5 to 11 units.
        let r = sample_lens();
        assert!((r.eye_distance(55.0) - 5.0).abs() < 1e-5);
        assert!((r.eye_distance(25.0) - 11.0).abs() < 1e-5);
    }

    #[test]
    fn the_fade_comes_in_fast_and_goes_after_the_fov() {
        assert_eq!(fade(2.0, true), 0.0);
        assert!((fade(1.5, true) - 0.5).abs() < 1e-6);
        assert_eq!(fade(1.0, true), 1.0);
        assert_eq!(fade(-0.15, true), 1.0);
        // Out: full while the field of view goes back, then down.
        assert_eq!(fade(1.5, false), 1.0);
        assert!((fade(0.5, false) - 0.5).abs() < 1e-6);
        assert_eq!(fade(-0.1, false), 0.0);
        // The picture only in the fade's last 30 %; the shadow twice as fast going in.
        assert_eq!(picture_alpha(0.7), 0.0);
        assert!((picture_alpha(0.85) - 0.5).abs() < 1e-5);
        assert_eq!(picture_alpha(1.0), 1.0);
        assert_eq!(shadow_alpha(0.5, true), 1.0);
        assert_eq!(shadow_alpha(0.5, false), 0.5);
        // The shadow slides in from aside going in, and away going out.
        assert_eq!(shadow_slide(2.0, true), 0.5);
        assert_eq!(shadow_slide(1.0, true), 0.0);
        assert_eq!(shadow_slide(2.0, false), 0.0);
        assert_eq!(shadow_slide(1.0, false), 0.5);
    }

    #[test]
    fn the_scope_settles_once_faded_in() {
        let dt = 1.0 / 1000.0;
        let (mut t, mut s) = (TIMER_START, 0.0);
        let mut first = None;
        while t > TIMER_END {
            t = timer_step(t, dt);
            s += dt;
            if settle(t) > 0.0 && first.is_none() {
                first = Some(s);
            }
            if settle(t) >= 1.0 {
                break;
            }
        }
        assert!((first.unwrap() - 0.125).abs() < 0.003, "{first:?}");
        assert!((s - 0.294).abs() < 0.01, "settled at {s}");
        // The sway returns over its time once settled.
        let mut b = B42Scope { on: true, ..default() };
        b.step(Some((FormId(1), 25.0)), 0.0);
        assert_eq!(b.sway_share(), 0.0);
        for _ in 0..20 {
            b.step(Some((FormId(1), 25.0)), 0.01);
        }
        assert_eq!(b.sway_share(), 0.0, "still rising at 0.2 s");
        for _ in 0..100 {
            b.step(Some((FormId(1), 25.0)), 0.01);
        }
        assert_eq!(b.sway_share(), 1.0);
    }

    #[test]
    fn the_eyebox_moves_with_the_scopes_far_point() {
        assert_eq!(eyebox(0.5, 0.5), (0.0, 0.0));
        // A twelfth of the screen off the middle is all the way.
        assert_eq!(eyebox(0.5 + 1.0 / 12.0, 0.5 - 1.0 / 12.0), (-0.5, -0.5));
        assert_eq!(eyebox(0.0, 1.0), (0.5, 0.5));
        let (q, r) = eyebox(0.52, 0.49);
        assert!((q + 0.12).abs() < 1e-5 && (r + 0.06).abs() < 1e-5);
        // The shadow grows only as the eye goes away (ISControl's value below 0).
        assert_eq!(shadow_scale(0.0, true), 1.1);
        assert_eq!(shadow_scale(2.0, true), 1.1);
        assert!((shadow_scale(-3.6, true) - 2.1).abs() < 1e-5);
        assert_eq!(shadow_scale(-3.6, false), 1.0);
    }

    #[test]
    fn the_reticle_scale_and_lens_fov_follow_the_mods_formulas() {
        let r = sample_lens();
        // Settled at 25°, no zoom step: 55/(55·5) · 1.134 · 3.14.
        let s = reticle_scale(&r, 25.0, 0.0, 25.0, 25.0);
        assert!((s - 0.2 * 1.134 * 3.14).abs() < 1e-5, "{s}");
        // A step in shrinks the texture scale: the reticle grows with the zoom.
        assert!(reticle_scale(&r, 25.0, 0.0, 25.0, 18.75) < s);
        // The lens camera: 12.2° at a 75° world, the first-person FOV cancelling out.
        let fov = lens_fov(75.0, &r, 25.0, r.eye_distance(25.0), 25.0);
        assert!((fov - 12.16).abs() < 0.02, "{fov}");
        let fov55 = lens_fov(75.0, &r, 55.0, r.eye_distance(55.0), 25.0);
        assert!((fov - fov55).abs() < 1e-3);
        // A narrower sight FOV, a narrower lens camera.
        assert!(lens_fov(75.0, &r, 25.0, 11.0, 15.0) < fov);
    }

    #[test]
    fn zoom_steps_are_levels_of_75_over_the_fov() {
        let s = zoom_step(25.0, 25.0, 1.0);
        assert!((s - 18.75).abs() < 1e-4);
        let s = zoom_step(25.0, s, 1.0);
        assert!((s - 15.0).abs() < 1e-4);
        let s = zoom_step(25.0, s, 1.0);
        assert!((s - 12.5).abs() < 1e-4);
        // Three steps in at most, never wider than the weapon's own.
        assert!((zoom_step(25.0, 12.5, 1.0) - 12.5).abs() < 1e-4);
        assert!((zoom_step(25.0, 25.0, -1.0) - 25.0).abs() < 1e-4);
        assert!((zoom_step(25.0, 15.0, -1.0) - 18.75).abs() < 1e-4);
        // The impulse dips the far point most at its middle.
        assert_eq!(impulse_drop(1.0), 0.0);
        assert!((impulse_drop(0.5) + 140.0).abs() < 1e-4);
        assert_eq!(impulse_drop(0.0), 0.0);
    }

    #[test]
    fn a_zoom_step_waits_for_the_impulse_and_resets() {
        let w = FormId(7);
        let mut b = B42Scope { on: true, ..default() };
        b.step(Some((w, 25.0)), 0.0);
        assert!(b.zoom_input(Some(1.0)));
        // Ignored while the impulse is above 0.6.
        assert!(!b.zoom_input(Some(1.0)));
        assert_eq!(b.sight(), 25.0, "the new FOV waits for the impulse's middle");
        assert_eq!(b.impulse_step(0.1), None);
        assert!((b.impulse_step(0.06).unwrap() - 18.75).abs() < 1e-4);
        assert!((b.sight() - 18.75).abs() < 1e-4);
        // Kept for the weapon across a scope-down and up.
        for _ in 0..100 {
            b.step(None, 0.01);
        }
        assert!(!b.showing());
        b.step(Some((w, 25.0)), 0.0);
        assert!((b.sight() - 18.75).abs() < 1e-4);
        // The reset goes back to the weapon's own.
        b.impulse = 0.0;
        assert!(b.zoom_input(None));
        b.impulse_step(0.2);
        assert_eq!(b.sight(), 25.0);
        // Nothing to reset: no impulse.
        assert!(!b.zoom_input(None));
    }

    #[test]
    fn the_controls_are_held_while_scoped_and_a_tenth_after() {
        let mut b = B42Scope { on: true, ..default() };
        assert!(!b.holds_controls());
        b.step(Some((FormId(1), 25.0)), 0.016);
        assert!(b.holds_controls());
        b.step(None, 0.0);
        assert!(b.holds_controls());
        b.step(None, 0.05);
        assert!(b.holds_controls());
        b.step(None, 0.06);
        assert!(!b.holds_controls());
        // A tweak off has no guns.
        b.guns.insert(FormId(1), sample_lens());
        assert!(b.gun(FormId(1)).is_some());
        b.on = false;
        assert!(b.gun(FormId(1)).is_none());
    }

    #[test]
    fn the_compensator_cancels_sideways_motion_and_some_backward() {
        let barrel = Vec3::X;
        // Up and to the side: all of it lined away at 1, none at 0.
        let (c, isc) = compensate(Vec3::new(0.0, 0.4, -0.3), barrel, 1.0);
        assert!(c.abs_diff_eq(Vec3::new(0.0, 0.4, -0.3), 1e-6) && isc == 0.0);
        assert_eq!(compensate(Vec3::new(0.0, 0.4, 0.0), barrel, 0.0).0, Vec3::ZERO);
        // Back toward the eye: 30 % lined away, ISControl's value 0.7 of it.
        let (c, isc) = compensate(Vec3::new(-1.0, 0.0, 0.0), barrel, 1.0);
        assert!(c.abs_diff_eq(Vec3::new(-0.3, 0.0, 0.0), 1e-6));
        assert!((isc - 0.7).abs() < 1e-6);
        // Forward: kept, ISControl's value negative (the shadow grows).
        let (c, isc) = compensate(Vec3::new(1.0, 0.0, 0.0), barrel, 1.0);
        assert_eq!(c, Vec3::ZERO);
        assert_eq!(isc, -1.0);
    }
}
