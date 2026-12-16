//! Speakers without a face rig light up as they talk (docs/spec-notes/lipsync.md §6.1):
//! a creature whose skeleton folder has a `talking.kf` plays its `Talking` sequence while
//! it says a line, the sequence's time following the line's `.lip`.
//!
//! - **What the data has** [observed: `fnvtool nif decode`, lipsync.md §6.1]: eight
//!   creature folders carry a `talking.kf` (Securitron, Mr. House's screen, Mr. House in
//!   his pod, protectron, robobrain, Festus, Liberty Prime, super mutants). Their
//!   `Talking` sequences are short (0.17 s for five of them), clamped, and drive the
//!   speaker's lights: the Securitron's chest light `##VoiceBox_talk:0` (in
//!   `nvsecuritronvoicebox.nif`, which Victor and the Yes Man and street Securitrons
//!   wear) and its face `Screen01:0`, Mr. House's `##TalkButtons:0`, the protectron's
//!   `Dome`. The idles hold those lights where they rest: the Securitron's `mtidle.kf`
//!   keeps the chest light at 0 (dark) with priority 0, `Talking` drives it with 85.
//! - **Time from the voice**: the creature puppet value of the line's `.lip`
//!   selects the phase. Zero clears the layer. A line without a `.lip` holds the middle
//!   ([`NO_LIP_LEVEL`]); a response with no sound file does not light the speaker
//!   (`nvf_play::voice` reports no sound path for it).
//! - **What plays**: the sequence's material tracks and its bone tracks, without the
//!   accumulation root and `Bip01 NonAccum` (where a walking body is carried)
//!   [design], on blend layer [`TALK_LAYER`] over everything else; `locomotion::drive`
//!   lays it on. Between lines nothing plays: the idle's own values come back.
//!
//! Log lines: `talk clip: <folder>\talking.kf ...` once per folder, `talk clip: <who>
//! says <path> ...` when a line starts, `talk clip: <who> line over ...` when it ends, a
//! `talk clip summary:` at the end.

use bevy::prelude::*;
use fnv_sim::FormId;
use fnv_voice::lip::{Lip, PHONEMES};
use nvf_assets::actor::{bind_clip, ActorCtx, ActorParts};
use nvf_assets::anim_play::{BlendPlayer, BoundClip, Clip, Layer, MaterialTrack};
use nvf_assets::model::ModelCtx;
use nvf_play::voice::VoiceState;
use std::collections::HashMap;
use std::sync::Arc;

use crate::limbs::ActorRig;
use crate::locomotion::Locomotion;

/// The blend layer of the `Talking` sequence (`anim_play::MAX_LAYERS`).
pub const TALK_LAYER: usize = 7;

/// The level a line whose sound has no `.lip` holds (0 to 1 of the sequence) [engine
/// choice]. A response without a sound file plays nothing.
pub const NO_LIP_LEVEL: f32 = 0.5;

pub struct TalkClipsPlugin;

impl Plugin for TalkClipsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TalkStats>()
            .init_resource::<Folders>()
            .add_systems(Update, (attach, levels).chain().before(crate::locomotion::drive).after(nvf_play::PlaySet::Scripts))
            .add_systems(Last, report);
    }
}

/// On a creature that has a `Talking` sequence.
#[derive(Component)]
pub struct TalkClip {
    clip: Arc<BoundClip>,
    /// The level now (0 to 1 of the sequence) while a line is said.
    level: Option<f32>,
    /// The line being said: its sound path, start, `.lip`, and frames counted with the
    /// sum and peak of their levels.
    line: Option<Line>,
}

struct Line {
    path: String,
    started_at: f64,
    lip: Option<Arc<Lip>>,
    frames: u32,
    sum: f32,
    peak: f32,
}

impl TalkClip {
    /// A part may repeat the same alpha curve as the Talking sequence. Only
    /// the voice should play it, not the time since the mesh was loaded.
    pub(crate) fn duplicates_track(&self, own: &MaterialTrack) -> bool {
        self.clip.clip.materials.iter().any(|t| {
            t.target == own.target && t.shape.eq_ignore_ascii_case(&own.shape) && t.values == own.values
        })
    }

    /// A silent frame releases the layer just like the end of the line.
    pub fn layers(&self, player: &mut BlendPlayer) {
        player.layers[TALK_LAYER] = self.level.filter(|&l| l > 0.0).map(|l| Layer { clip: self.clip.clone(), phase: l.min(1.0), weight: 1.0 });
    }
}

/// On a creature looked at that has no `Talking` sequence.
#[derive(Component)]
pub struct NoTalkClip;

/// `Talking` by skeleton folder, without the tracks that carry the body (`None`: the
/// folder has none).
#[derive(Resource, Default)]
struct Folders(HashMap<String, Option<Arc<Clip>>>);

#[derive(Resource, Default)]
struct TalkStats {
    lines: u64,
    without_lip: u64,
    speakers: Vec<u32>,
}

/// The folder of a skeleton path (`creatures\nvsecuritron\skeleton.nif` → `meshes\creatures\nvsecuritron`).
fn folder_of(skeleton: &str) -> String {
    let s = fnv_vfs::normalize(&fnv_actor::resolve::mesh_path(skeleton));
    s.rfind('\\').map_or(String::new(), |i| s[..i].to_string())
}

/// Keep the original creature tree; in namespaced trees opt in only for a
/// mod's clip. Stock DLCs also contain Talking sequences [observed: OldWorldBlues
/// - Main.bsa], which were not played here before.
fn supports_clip(folder: &str, source: Option<&str>) -> bool {
    folder.starts_with(r"meshes\creatures\") || (folder.contains(r"\creatures\") && source.is_some_and(|s| !fnv_vfs::is_game_archive(s)))
}

/// `clip` without the tracks of its accumulation root and of `Bip01 NonAccum`.
pub fn without_carriers(clip: &Clip) -> Clip {
    let mut c = clip.clone();
    let carries = |n: &str| n.eq_ignore_ascii_case("Bip01 NonAccum") || c.accum_root.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(n));
    let keep: Vec<bool> = c.tracks.iter().map(|(n, _)| !carries(n)).collect();
    let mut k = keep.iter();
    c.tracks.retain(|_| *k.next().unwrap_or(&true));
    let mut k = keep.iter();
    c.priorities.retain(|_| *k.next().unwrap_or(&true));
    c
}

/// Retail creature puppet weights in .lip phoneme order (Aah through W).
/// A closed-lip consonant can be the strongest facial pose without opening a mouth.
const PUPPET_WEIGHTS: [f32; PHONEMES] = [
    0.70, 0.95, 0.0, 0.0, 0.0, 0.40, 0.40, 0.0, 0.60, 0.0, 0.0, 0.60, 0.95, 0.20, 0.20, 0.40,
];

/// Creature speech steps every 33 ms, unlike the interpolated FaceGen channels.
/// Choose the strongest weighted phoneme first, then smooth just that channel.
pub fn level_at(lip: &Lip, t: f64) -> f32 {
    if !t.is_finite() || t < 0.0 {
        return 0.0;
    }
    let step = (t * 1000.0) as u32 / 33;
    let Ok(i) = usize::try_from(i64::from(step) - i64::from(lip.start_frame)) else { return 0.0 };
    let frames = &lip.frames;
    let Some(frame) = frames.get(i) else { return 0.0 };
    let mut best = 0;
    for j in 1..PHONEMES {
        if frame[j] * PUPPET_WEIGHTS[j] > frame[best] * PUPPET_WEIGHTS[best] {
            best = j;
        }
    }
    let value = frame[best];
    let smoothed = if i >= 2 && i + 2 < frames.len() {
        (value + frames[i - 1][best] + frames[i + 1][best] + frames[i - 2][best] + frames[i + 2][best]) / 5.0
    } else if i > 0 {
        (value + frames[i - 1][best]) / 2.0
    } else if frames.len() > 1 {
        (value + frames[1][best]) / 2.0
    } else {
        value
    };
    smoothed * PUPPET_WEIGHTS[best]
}

type Fresh<'w> = (Entity, &'w ActorRig);
type Unseen = (With<Locomotion>, With<BlendPlayer>, Without<TalkClip>, Without<NoTalkClip>);

/// Give every animated creature with a `Talking` sequence its clip, once.
fn attach(mut commands: Commands, fresh: Query<Fresh, Unseen>, mut folders: ResMut<Folders>, mut parts: ResMut<ActorParts>, mut models: ModelCtx) {
    if fresh.is_empty() {
        return;
    }
    let mut ctx = ActorCtx { cache: &mut parts, models: &mut models };
    for (e, rig) in &fresh {
        let folder = folder_of(&rig.skeleton);
        let clip = folders.0.entry(folder).or_insert_with_key(|folder| {
            let path = format!("{folder}\\talking.kf");
            if !supports_clip(folder, ctx.models.data.vfs.source_of(&path)) {
                return None;
            }
            let c = ctx.clip(&path).map(|c| Arc::new(without_carriers(&c)));
            if let Some(c) = &c {
                let mut shapes: Vec<String> = c.materials.iter().map(|m| m.shape.to_ascii_lowercase()).collect();
                shapes.dedup();
                info!("talk clip: {path} ({}, {:.2} s): {} material tracks on {}; {} bone tracks", c.name, c.length(), c.materials.len(), if shapes.is_empty() { "none".to_string() } else { shapes.join(", ") }, c.tracks.len());
            }
            c
        });
        match clip.clone() {
            Some(c) => {
                commands.entity(e).insert(TalkClip { clip: Arc::new(bind_clip(&rig.skel, c)), level: None, line: None });
            }
            None => {
                commands.entity(e).insert(NoTalkClip);
            }
        }
    }
}

/// A conversation can play another actor's recording. Animate that actor only when
/// its base identifies one loaded talking rig; never broadcast to all copies of a base.
fn animation_speaker(owner: u32, fixed: Option<FormId>, rigs: impl Iterator<Item = (u32, u32)>) -> u32 {
    let Some(base) = fixed else { return owner };
    let mut matching = rigs.filter(|&(_, b)| b == base.0);
    match (matching.next(), matching.next()) {
        (Some((reference, _)), None) => reference,
        _ => owner,
    }
}

/// Each creature's level from the line it says now; log lines starting and ending.
fn levels(real: Res<Time<Real>>, voice: Res<VoiceState>, script: Option<Res<nvf_play::script::ScriptState>>, mut stats: ResMut<TalkStats>, mut q: Query<(&ActorRig, &mut TalkClip)>) {
    if q.is_empty() {
        return;
    }
    let now = real.elapsed_secs_f64();
    let spoken: Vec<_> = voice.spoken().filter_map(|s| {
        let path = s.path?;
        let actor = animation_speaker(s.speaker.0, s.fixed_speaker, q.iter().map(|(rig, _)| (rig.reference, rig.base)));
        Some((actor, path, s.started_at, s.position(now)))
    }).collect();
    let name = |id: u32| script.as_ref().and_then(|s| s.rt.as_ref()).map_or_else(|| format!("{id:08X}"), |rt| format!("{} {id:08X}", rt.game.data.name(FormId(id))));
    for (rig, mut tc) in &mut q {
        let said = spoken.iter().find(|s| s.0 == rig.reference).map(|&(_, path, start, pos)| (path, start, pos));
        let same = matches!((&tc.line, &said), (Some(l), Some((p, t, _))) if l.path == *p && l.started_at == *t);
        if !same {
            if let Some(l) = tc.line.take() {
                let mean = if l.frames > 0 { l.sum / l.frames as f32 } else { 0.0 };
                info!("talk clip: {} line over: {} frames, level mean {mean:.2}, peak {:.2}", name(rig.reference), l.frames, l.peak);
            }
            if let Some((path, started_at, _)) = &said {
                let lip_path = fnv_voice::lip::lip_path(path);
                let lip = voice.bank.as_ref().and_then(|b| b.read(&lip_path)).and_then(|bytes| Lip::parse(&bytes).ok()).map(Arc::new);
                stats.lines += 1;
                stats.without_lip += u64::from(lip.is_none());
                if !stats.speakers.contains(&rig.reference) {
                    stats.speakers.push(rig.reference);
                }
                info!(
                    "talk clip: {} says {path}: {} from its .lip{}",
                    name(rig.reference),
                    tc.clip.clip.name,
                    match &lip {
                        Some(l) => format!(" ({} frames)", l.frames.len()),
                        None => format!(": none, held at {NO_LIP_LEVEL}"),
                    }
                );
                tc.line = Some(Line { path: path.to_string(), started_at: *started_at, lip, frames: 0, sum: 0.0, peak: 0.0 });
            }
        }
        tc.level = match (&mut tc.line, &said) {
            (Some(l), Some((_, _, t))) => {
                let v = l.lip.as_ref().map_or(NO_LIP_LEVEL, |lip| level_at(lip, *t));
                l.frames += 1;
                l.sum += v;
                l.peak = l.peak.max(v);
                Some(v)
            }
            _ => None,
        };
    }
}

fn report(mut exit: MessageReader<AppExit>, stats: Res<TalkStats>) {
    if exit.read().next().is_none() {
        return;
    }
    info!("talk clip summary: {} lines by {} speakers with a Talking sequence, {} without a .lip", stats.lines, stats.speakers.len(), stats.without_lip);
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnv_voice::lip::CHANNELS;

    #[test]
    fn puppet_weights_the_phonemes_before_choosing_one() {
        let mut frame = [0.0; CHANNELS];
        frame[2] = 1.0; // B/M/P: lips together
        frame[PHONEMES] = 1.0; // blink
        let mut lip = Lip { version: 1, flag: 1, start_frame: 0, frames: vec![frame] };
        assert_eq!(level_at(&lip, 0.0), 0.0);
        lip.frames[0][0] = 0.5; // Aah: 0.35
        lip.frames[0][5] = 0.8; // Ee: 0.32
        assert_eq!(level_at(&lip, 0.0), 0.35);
        assert_eq!(level_at(&lip, 0.033), 0.0);
    }

    #[test]
    fn puppet_smooths_only_the_winning_channel_at_integer_33ms_steps() {
        let mut frames = vec![[0.0; CHANNELS]; 5];
        for f in &mut frames {
            f[1] = 1.0;
        }
        frames[2][1] = 0.0;
        frames[2][0] = 1.0;
        let mut lip = Lip { version: 1, flag: 1, start_frame: 1, frames };
        assert_eq!(level_at(&lip, 0.0329), 0.0);
        assert_eq!(level_at(&lip, 0.033), 0.95);
        assert_eq!(level_at(&lip, 0.0989), 0.95);
        assert_eq!(level_at(&lip, 0.099), 0.7 / 5.0);
        assert_eq!(level_at(&lip, 0.132), 0.95 / 2.0);
        assert_eq!(level_at(&lip, 0.165), 0.95);
        assert_eq!(level_at(&lip, 0.198), 0.0);
        lip.start_frame = -2;
        assert_eq!(level_at(&lip, -0.01), 0.0);
        assert_eq!(level_at(&lip, 0.0), 0.7 / 5.0);
    }

    #[test]
    fn the_body_carriers_are_left_out() {
        let mut c = Clip::from_controllers(Vec::new(), Vec::new(), Vec::new());
        use fnv_nif::anim::{Channel, TransformTrack};
        let t = Arc::new(TransformTrack { translation: Channel::Static(None), rotation: Channel::Static(None), euler: None, scale: Channel::Static(None), per_cycle: None });
        c.tracks = vec![("Bip01".into(), t.clone()), ("Bip01 NonAccum".into(), t.clone()), ("Bip01 Speaker".into(), t)];
        c.priorities = vec![10, 20, 97];
        c.accum_root = Some("Bip01".into());
        let k = without_carriers(&c);
        assert_eq!(k.tracks.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["Bip01 Speaker"]);
        assert_eq!(k.priorities, [97]);
    }

    #[test]
    fn folders_of_skeletons() {
        let base = folder_of(r"Creatures\NVSecuritron\Skeleton.NIF");
        assert_eq!(base, r"meshes\creatures\nvsecuritron");
        assert!(supports_clip(&base, Some("Fallout - Meshes.bsa")));
        let addon = folder_of(r"AddOn\Creatures\Robot\Skeleton.NIF");
        assert_eq!(addon, r"meshes\addon\creatures\robot");
        assert!(supports_clip(&addon, Some("loose")));
        assert!(supports_clip(&addon, Some("RobotMod.bsa")));
        assert!(!supports_clip(&addon, Some("OldWorldBlues - Main.bsa")));
        assert!(!supports_clip(&addon, None));
        assert!(!supports_clip(&folder_of(r"AddOn\OtherCreatures\Robot\Skeleton.NIF"), Some("loose")));
        assert!(!supports_clip(&folder_of(r"Characters\_Male\Skeleton.NIF"), Some("loose")));
    }

    #[test]
    fn a_relayed_line_animates_only_the_unique_recorded_actor() {
        let rigs = [(10, 1), (20, 2), (30, 3), (31, 3)];
        let speaker = |fixed| animation_speaker(10, fixed, rigs.into_iter());
        assert_eq!(speaker(None), 10);
        assert_eq!(speaker(Some(FormId(2))), 20);
        assert_eq!(speaker(Some(FormId(3))), 10);
        assert_eq!(speaker(Some(FormId(4))), 10);
    }

    #[test]
    fn a_talking_alpha_track_opens_and_resets_the_mouth_without_a_matching_bone() {
        use fnv_nif::anim::{Channel, Key, KeyKind, Keys, ValueTrack};
        use nvf_assets::anim_play::MaterialTarget;
        let key = |time, alpha| Key { time, value: [alpha], forward: [0.0], backward: [0.0], tbc: [0.0; 3] };
        let keys = Keys { kind: KeyKind::Constant, keys: vec![key(0.0, 1.0), key(0.2, 0.0)] };
        let track = MaterialTrack {
            shape: "Closed:0".into(), target: MaterialTarget::Alpha, priority: 0, cycle: None,
            values: Arc::new(ValueTrack::Float(Channel::Keys(keys))),
        };
        let clip = without_carriers(&Clip::from_controllers(vec![track.clone()], Vec::new(), Vec::new()));
        let talk = TalkClip { clip: Arc::new(BoundClip::bind(Arc::new(clip), |_| None)), level: None, line: None };
        // The mesh has a second copy of the alpha curve. Left to its own
        // clock it clamps at zero, hiding the closed mouth even between lines.
        use nvf_assets::actor::{OwnMaterialTracks, ShapeName};
        use nvf_assets::material_anim::{Look, StoredLook};
        use nvf_assets::NifMaterial;
        let mut app = App::new();
        app.init_resource::<Assets<NifMaterial>>().init_resource::<Time>()
            .add_systems(Update, (crate::actor_materials::pose, crate::actor_materials::pose_own).chain());
        let shared = app.world_mut().resource_mut::<Assets<NifMaterial>>().add(NifMaterial::default());
        let actor = app.world_mut().spawn(talk).id();
        let mut own = track;
        own.cycle = Some(nvf_assets::anim_play::OwnCycle { start: 0.0, stop: 1.0, frequency: 1.0, phase: 0.0, cycle_type: 2 });
        let shape = app.world_mut().spawn((
            MeshMaterial3d(shared), ShapeName("closed:0".into()), ChildOf(actor),
            StoredLook(Look::stored([0.0; 3], 1.0, 1.0)),
            OwnMaterialTracks { tracks: Arc::new(vec![own]), clock: 2.0 },
        )).id();
        for (level, alpha) in [(None, 1.0), (Some(0.8), 0.0), (Some(0.0), 1.0), (Some(0.8), 0.0), (None, 1.0)] {
            let mut player = BlendPlayer::new(Vec::new(), Arc::new(Vec::new()));
            let mut talk = app.world_mut().get_mut::<TalkClip>(actor).unwrap();
            talk.level = level;
            talk.layers(&mut player);
            assert_eq!(player.layers[TALK_LAYER].is_some(), level == Some(0.8));
            app.world_mut().entity_mut(actor).insert(player);
            app.update();
            let handle = &app.world().get::<MeshMaterial3d<NifMaterial>>(shape).unwrap().0;
            assert_eq!(app.world().resource::<Assets<NifMaterial>>().get(handle).unwrap().base.base_color.alpha(), alpha, "{level:?}");
        }
    }
}
