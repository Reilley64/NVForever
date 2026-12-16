//! The streaming budgets follow the frame rate (docs/design/streaming-hitches.md §3.3).
//!
//! [design] Each streaming job that works on the main thread has a budget a frame: 3 ms
//! of cell spawning, 2 ms of taking models in, 4 ms of actor read-ahead, 4 ms of LOD
//! rebuilds, and counts (distant water surfaces, tree LOD cells, mesh blend clones,
//! residents drawn, references despawned). They were chosen against a 60 fps frame ("about
//! a fifth of a 60 fps frame", world.rs), and each job keeps within its own, but at a cell
//! crossing several have work in the same frame and their budgets add up. At 60 fps that
//! lengthens a frame by a fraction; at 150 fps the same milliseconds are a frame of two or
//! three times the length, and it shows as a stutter.
//!
//! So a budget is read as work per second at the reference rate: at 60 fps or less it is
//! what it was, and above it a frame gets the same share of itself ([`StreamPace::time`],
//! [`StreamPace::count`]). A machine at 150 fps then does as much streaming work a second
//! as one at 60 fps, in slices 0.4 times the size, and nothing loads later than it does at
//! 60 fps. The scale never goes under [`LEAST_SCALE`], and a count never under 1, so every
//! job makes progress each frame.
//!
//! The frame's length is taken without the streaming work itself: each job reports the
//! time it spent ([`StreamPace::spent`]) and the pace follows the median of the recent
//! frames' lengths less that time. Otherwise a stretch of crossings would lengthen the
//! frames, the longer frames raise the budgets, and the budgets lengthen the frames again
//! until they are back at the 60 fps sizes.
//!
//! [design] The jobs also share the frame. A job whose one piece of work cannot be split
//! (a cell's start, a tree LOD step, a LOD rebuild) runs over its budget, and the jobs
//! after it used to take their own in full all the same. Now all of them together get
//! [`FRAME_SHARE`] of the frame's own length: a job is given what is left of that, or its
//! own budget if that is less, and never under [`LEAST_SLICE`] of its own, so one that
//! runs late in the frame still moves every frame. The allowance applies only while the
//! budgets are scaled (see [`PACED_BELOW`]): at 60 fps half the frame (8.3 ms) is less
//! than the budgets' sum (13 ms), so at 60 fps or less every job keeps its whole budget.
//!
//! Whether to follow the frame rate at all is judged by the whole frames, streaming work
//! included, with a margin ([`PACED_BELOW`], about 63 fps): a machine held to 60 fps by
//! vsync keeps every budget whole however much streaming work its frames hold.
//!
//! `NVF_STREAM_PACE=0` keeps the budgets as they were at every frame rate, to compare;
//! `NVF_STREAM_PACE=scale` follows the frame rate without the shared allowance.
//!
//! `NVF_STREAM_PACE=adaptive` [design, experimental] instead shares a fraction of
//! recent non-streaming *update* time at every cadence. Sample First..Last before
//! the limiter and presentation, not the interval between frames: even a spinning
//! limiter isn't work. These are elapsed main-schedule costs, not OS thread ticks.
//! Demand ages in real time; urgent work keeps its original slice. Neither changes
//! the render settings, the limiter or the order of the queues.
//! This is not a behaviour of the original game.
use bevy::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::time::{Duration, Instant};

/// [design] The frame length the budgets were chosen against.
pub const REFERENCE_FRAME: f32 = 1.0 / 60.0;
/// [design] The least share of a budget a frame gets (reached at 240 fps), so a very fast
/// machine still streams in useful slices.
pub const LEAST_SCALE: f32 = 0.25;
/// [design] The share of a frame's own length the streaming jobs may take together.
pub const FRAME_SHARE: f32 = 0.5;
/// [design] The least a job gets of its own budget once the frame's allowance is used up.
pub const LEAST_SLICE: f32 = 0.25;
/// [design] The budgets follow the frame rate only while the frames themselves (streaming
/// work included) are shorter than this share of [`REFERENCE_FRAME`]: about 63 fps. A
/// machine held to 60 fps by vsync has 16.7 ms frames whatever its streaming work, and its
/// frames less that work are shorter than 1/60 s; without this margin they would scale its
/// budgets and turn the shared allowance on at 60 fps (#3132 review).
pub const PACED_BELOW: f32 = 0.95;
/// Frames the median is taken over [design: about half a second at 120 fps].
const WINDOW: usize = 64;
/// [design] A longer frame is a stall or a load, not a frame rate: left out of the median.
const LONGEST_FRAME: f32 = 0.1;

/// Whether the streaming work that only reads records runs on read threads: a cell's
/// grass (placing, merged meshes), the distant trees' lists, the body weapons' folder list
/// (docs/design/streaming-hitches.md §3.5). `NVF_STREAM_ON_READ_THREADS=0`: on the frame's
/// thread as before, to compare.
pub fn on_read_threads() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("NVF_STREAM_ON_READ_THREADS").is_ok_and(|v| v.trim() == "0"))
}

/// The scale for a frame of `own` seconds without its streaming work.
pub fn scale_for(own: f32) -> f32 {
    (own / REFERENCE_FRAME).clamp(LEAST_SCALE, 1.0)
}

/// [design] Divide the allowance in proportion to the four nominal time slices
/// (spawn, model admission, actors, LOD). A floor keeps even late jobs moving.
const TIMED_WORK: f32 = (3.0 + 2.0 + 4.0 + 4.0) / 1000.0;
/// Restore a continuously backlogged queue's full slice well before a cell's
/// read-ahead timeout. This is queue age, not a frame deadline.
const AGE_SECS: f32 = 0.5;

#[derive(Clone, Copy)]
pub enum Queue { Models, Cells, Staged, Actors }

#[derive(Default)]
struct Adaptive {
    start: Option<Instant>,
    update: Option<Duration>,
    pending: AtomicU8,
    ages: [f32; 4],
    urgent: AtomicU64,
    aged: AtomicU64,
    allowance_secs: f64,
    over: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Scale, Shared, Adaptive }

impl Mode {
    /// `NVF_STREAM_PACE`: keep the original shared policy unless explicitly overridden.
    fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("0") => Self::Off,
            Some("scale") => Self::Scale,
            Some("adaptive") => Self::Adaptive,
            _ => Self::Shared,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Off => "off (NVF_STREAM_PACE=0)",
            Self::Scale => "on, each budget alone (NVF_STREAM_PACE=scale)",
            Self::Shared => "on",
            Self::Adaptive => "adaptive",
        }
    }
}

#[derive(Resource)]
pub struct StreamPace {
    mode: Mode,
    adaptive: Adaptive,
    spent_secs: f64,
    scale: f32,
    /// What the jobs may take together this frame; `None`: no shared allowance.
    allowance: Option<Duration>,
    /// A job was given less than its own budget this frame.
    held_back: AtomicBool,
    capped: u64,
    /// The share of a frame's own length the jobs get together ([`FRAME_SHARE`]).
    share: f32,
    /// The recent frames' lengths less their streaming work, seconds (a ring).
    own: [f32; WINDOW],
    /// The same frames' whole lengths, seconds (the same ring).
    raw: [f32; WINDOW],
    next: usize,
    filled: usize,
    /// Nanoseconds of streaming work reported since the last [`StreamPace::frame`].
    spent: AtomicU64,
    frames: u64,
    scaled: u64,
    scale_sum: f64,
    least: f32,
}

impl Default for StreamPace {
    fn default() -> Self {
        let mut pace = Self::new(Mode::parse(std::env::var("NVF_STREAM_PACE").ok().as_deref()));
        // `NVF_STREAM_FRAME_SHARE=<0.1 to 1>`: another share than [`FRAME_SHARE`], to compare.
        if let Some(share) = std::env::var("NVF_STREAM_FRAME_SHARE").ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|s| (0.1..=1.0).contains(s)) {
            pace.share = share;
        }
        pace
    }
}

impl StreamPace {
    pub fn new(mode: Mode) -> Self {
        Self { mode, adaptive: Adaptive::default(), spent_secs: 0.0, scale: 1.0, share: FRAME_SHARE, allowance: None, held_back: AtomicBool::new(false), capped: 0, own: [0.0; WINDOW], raw: [0.0; WINDOW], next: 0, filled: 0, spent: AtomicU64::new(0), frames: 0, scaled: 0, scale_sum: 0.0, least: 1.0 }
    }

    /// Spread the first burst of discretionary work. A queue that has
    /// waited out its normal age boost must still get the full budget.
    pub(crate) fn stagger(&self, queue: Queue, urgent: bool) -> bool {
        self.mode == Mode::Adaptive && self.allowance.is_some() && !urgent && self.adaptive.ages[queue as usize] < AGE_SECS
    }

    /// What is left of the frame's shared allowance (`None`: there is none).
    fn left(&self) -> Option<Duration> {
        self.allowance.map(|a| a.saturating_sub(Duration::from_nanos(self.spent.load(Ordering::Relaxed))))
    }

    /// The share of a budget this frame gets before sharing and queue ageing.
    #[cfg(test)]
    pub fn scale(&self) -> f32 { self.scale }

    /// A time budget for this frame: the job's own at this frame rate, or what the jobs
    /// before it left of the frame's allowance, at least [`LEAST_SLICE`] of its own.
    pub fn time(&self, budget: Duration) -> Duration {
        let own = if self.scale >= 1.0 { budget } else { budget.mul_f32(self.scale) };
        match self.left() {
            Some(left) if left < own => {
                self.held_back.store(true, Ordering::Relaxed);
                left.max(own.mul_f32(LEAST_SLICE))
            }
            _ => own,
        }
    }

    /// A queue with demand now and in preceding updates gets a growing minimum
    /// slice, not a larger shared pot. Don't charge urgent work twice: give it the
    /// original local budget, then count its actual time against later jobs.
    pub fn queued_time(&self, queue: Queue, budget: Duration, pending: bool, urgent: bool) -> Duration {
        if self.mode != Mode::Adaptive || self.allowance.is_none() {
            return self.time(budget);
        }
        if urgent {
            self.adaptive.urgent.fetch_add(1, Ordering::Relaxed);
            return budget;
        }
        let slice = self.time(budget);
        if !pending {
            return slice;
        }
        let index = queue as usize;
        self.adaptive.pending.fetch_or(1 << index, Ordering::Relaxed);
        let floor = budget.mul_f32(self.adaptive.ages[index] / AGE_SECS);
        if floor > slice {
            self.adaptive.aged.fetch_add(1, Ordering::Relaxed);
        }
        floor.max(slice)
    }

    /// A count budget for this frame, at least 1: the job's own at this frame rate, or
    /// [`LEAST_SLICE`] of it once the frame's allowance is used up.
    pub fn count(&self, budget: usize) -> usize {
        let own = if self.scale >= 1.0 || budget == 0 { budget } else { ((budget as f32 * self.scale).round() as usize).clamp(1, budget) };
        if own > 1 && self.left().is_some_and(|left| left.is_zero()) {
            self.held_back.store(true, Ordering::Relaxed);
            return ((own as f32 * LEAST_SLICE).round() as usize).clamp(1, own);
        }
        own
    }

    /// A streaming job reports the main-thread time it took this frame.
    pub fn spent(&self, time: Duration) {
        self.spent.fetch_add(time.as_nanos().min(u128::from(u64::MAX)) as u64, Ordering::Relaxed);
    }

    /// Reports the time from now until the returned value is dropped.
    pub fn spending(&self) -> Spending<'_> {
        Spending { pace: self, since: std::time::Instant::now() }
    }

    /// The frame before took `frame` seconds; `held` while a loading screen is up (budgets
    /// do not apply there, and its frames say nothing of the frame rate).
    pub fn frame(&mut self, frame: f32, held: bool) {
        let spent = Duration::from_nanos(self.spent.swap(0, Ordering::Relaxed)).as_secs_f32();
        if self.mode == Mode::Adaptive {
            // Only wall age includes inter-frame waits. Neither those waits nor
            // streaming work can buy additional shared time.
            let pending = self.adaptive.pending.swap(0, Ordering::Relaxed);
            for (i, age) in self.adaptive.ages.iter_mut().enumerate() {
                *age = if !held && pending & (1 << i) != 0 && frame.is_finite() {
                    (*age + frame.clamp(0.0, LONGEST_FRAME)).min(AGE_SECS)
                } else {
                    0.0
                };
            }
        }
        let update = self.adaptive.update.take();
        if held {
            // Behind a loading screen the jobs get their whole budgets, not the gameplay
            // frames' scale and allowance from before it; the median is kept for after.
            self.held_back.store(false, Ordering::Relaxed);
            self.scale = 1.0;
            self.allowance = None;
            return;
        }
        let adaptive = self.mode == Mode::Adaptive;
        let frame = if adaptive { update.unwrap_or_default().as_secs_f32() } else { frame };
        if !(frame > 0.0 && frame <= LONGEST_FRAME) {
            self.held_back.store(false, Ordering::Relaxed);
            return;
        }
        self.spent_secs += f64::from(spent);
        self.own[self.next] = (frame - spent).max(0.0);
        self.raw[self.next] = frame;
        self.next = (self.next + 1) % WINDOW;
        self.filled = (self.filled + 1).min(WINDOW);
        self.capped += u64::from(self.held_back.swap(false, Ordering::Relaxed));
        let own = median(&self.own[..self.filled]);
        if adaptive {
            if let Some(previous) = self.allowance {
                self.adaptive.over += u64::from(spent > previous.as_secs_f32());
            }
            let slice = own * self.share;
            self.adaptive.allowance_secs += f64::from(slice);
            self.allowance = Some(Duration::from_secs_f32(slice));
            self.scale = (slice / TIMED_WORK).clamp(LEAST_SCALE, 1.0);
        } else {
            // Original policy: whole budgets while the window fills or while
            // the raw frame is at least as long as the pacing threshold.
            let paced = self.mode != Mode::Off && self.filled >= WINDOW / 2 && median(&self.raw[..self.filled]) < REFERENCE_FRAME * PACED_BELOW;
            self.scale = if paced { scale_for(own) } else { 1.0 };
            self.allowance = (self.mode == Mode::Shared && paced && self.scale < 1.0).then(|| Duration::from_secs_f32(own * self.share));
        }
        self.frames += 1;
        self.scaled += u64::from(self.scale < 1.0);
        self.scale_sum += f64::from(self.scale);
        self.least = self.least.min(self.scale);
    }

    fn summary(&self) -> String {
        let mean = if self.frames > 0 { self.scale_sum / self.frames as f64 } else { 1.0 };
        let ms = 1000.0 / self.frames.max(1) as f64;
        let policy = if self.mode == Mode::Adaptive {
            format!("update share {:.2}, mean allowance {:.2} ms, over in {}, urgent slices {}, age boosts {}",
                self.share, self.adaptive.allowance_secs * ms, self.adaptive.over,
                self.adaptive.urgent.load(Ordering::Relaxed), self.adaptive.aged.load(Ordering::Relaxed))
        } else {
            format!("{} fps reference, least share {LEAST_SCALE}", (1.0 / REFERENCE_FRAME).round())
        };
        format!(
            "stream pace summary: {} ({policy}); {} frames, streaming mean {:.2} ms, budgets scaled in {} (mean share {mean:.2}, least {:.2}), a job held to the frame's allowance in {}",
            self.mode.name(), self.frames, self.spent_secs * ms, self.scaled, self.least, self.capped,
        )
    }
}

/// The median of recent frames' lengths (not empty).
fn median(frames: &[f32]) -> f32 {
    let mut recent = [0.0; WINDOW];
    let recent = &mut recent[..frames.len()];
    recent.copy_from_slice(frames);
    let middle = recent.len() / 2;
    *recent.select_nth_unstable_by(middle, f32::total_cmp).1
}

/// A streaming job's time on the main thread, reported when it goes out of scope
/// ([`StreamPace::spending`]).
pub struct Spending<'a> {
    pace: &'a StreamPace,
    since: std::time::Instant,
}

impl Drop for Spending<'_> {
    fn drop(&mut self) {
        self.pace.spent(self.since.elapsed());
    }
}

/// `First`: the pace for this frame, from the frame before.
pub fn follow(
    time: Res<Time<Real>>, mut pace: ResMut<StreamPace>, loading: Option<Res<nvf_play::loading::Loading>>,
    staged: Option<Res<nvf_play::seamless::Staged>>, streamer: Option<Res<crate::world::Streamer>>,
) {
    let held = loading.is_some_and(|l| l.unseen_frames())
        || (pace.mode == Mode::Adaptive && (staged.is_some_and(|s| s.holds_world()) || streamer.is_some_and(|s| !s.settled)));
    pace.frame(time.delta_secs(), held);
    if pace.mode == Mode::Adaptive && !held {
        pace.adaptive.start = Some(Instant::now());
    }
}

/// `Last`, before frame_pace::cap_rate, including on non-pipelined renderers.
/// Never consume the quality governor's limiter counters.
pub fn finish(mut pace: ResMut<StreamPace>, loading: Option<Res<nvf_play::loading::Loading>>) {
    if let Some(start) = pace.adaptive.start.take() {
        if !loading.is_some_and(|l| l.unseen_frames()) {
            pace.adaptive.update = Some(start.elapsed());
        }
    }
}

pub fn report(mut exit: MessageReader<AppExit>, pace: Res<StreamPace>) {
    if exit.read().next().is_some() {
        costs::dump();
        info!("{}", pace.summary());
    }
}


// Local diagnostic build only: retain timings until exit to avoid measuring logging.
pub(crate) mod costs {
    use super::*;
    use bevy::render::mesh::allocator::{nvf_mesh_alloc, NvfMeshAlloc};
    pub static APPLY: AtomicU64 = AtomicU64::new(0);
    pub static STREAM: AtomicU64 = AtomicU64::new(0);
    pub static MODELS: AtomicU64 = AtomicU64::new(0);
    pub static TAKEN: AtomicU64 = AtomicU64::new(0);
    pub static AHEAD: AtomicU64 = AtomicU64::new(0);
    pub static PARTS: AtomicU64 = AtomicU64::new(0);
    pub static STARTS: AtomicU64 = AtomicU64::new(0);
    pub static LIST: AtomicU64 = AtomicU64::new(0);

    static TIMES: std::sync::Mutex<Vec<[u64; 24]>> = std::sync::Mutex::new(Vec::new());
    static LAST_CPU: std::sync::Mutex<[u64; 7]> = std::sync::Mutex::new([0;7]);
    pub static WARM: AtomicU64=AtomicU64::new(0);
    pub static QUIET: AtomicU64=AtomicU64::new(0);
    pub static MEDIA: AtomicU64=AtomicU64::new(0);
    pub fn usage() -> [u64;7] {
        #[cfg(target_os="linux")]
        {
            let mut raw = std::mem::MaybeUninit::<libc::rusage>::uninit();
            // SAFETY: writable rusage, read only on success.
            if unsafe { libc::getrusage(libc::RUSAGE_THREAD,raw.as_mut_ptr()) }==0 {
                let r=unsafe { raw.assume_init() };
                let us=|t:libc::timeval| (t.tv_sec*1000000+t.tv_usec) as u64;
                return [us(r.ru_utime),us(r.ru_stime),r.ru_minflt as u64,r.ru_majflt as u64,r.ru_nvcsw as u64,r.ru_nivcsw as u64,r.ru_inblock as u64];
            }
        }
        [0;7]
    }
    static PHASES: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
    #[derive(bevy::ecs::schedule::ScheduleLabel, Hash, PartialEq, Eq, Debug, Clone)]
    struct Mark(usize);
    pub struct Measure;
    impl Plugin for Measure {
        fn build(&self, app: &mut App) {
            use bevy::app::MainScheduleOrder;
            for i in 0..4 {
                let mut order = app.world_mut().resource_mut::<MainScheduleOrder>();
                match i {
                    0 => order.insert_after(First, Mark(i)),
                    1 => order.insert_before(Update, Mark(i)),
                    2 => order.insert_after(Update, Mark(i)),
                    _ => order.insert_after(PostUpdate, Mark(i)),
                }
                app.add_systems(Mark(i), move || {
                    PHASES[i].store(stamp(), Ordering::Relaxed);
                    if i==3 { *LAST_CPU.lock().unwrap()=usage(); }
                });
            }
        }
    }
    static EXTRAS: std::sync::Mutex<Vec<[u64; 22]>> = std::sync::Mutex::new(Vec::new());
    static RECORDS: std::sync::Mutex<Vec<[u64; 18]>> = std::sync::Mutex::new(Vec::new());
    pub fn stamp() -> u64 {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_micros() as u64
    }
    pub struct Timed(pub &'static AtomicU64, pub Instant);
    impl Drop for Timed {
        fn drop(&mut self) { self.0.fetch_add(self.1.elapsed().as_micros() as u64, Ordering::Relaxed); }
    }
    pub fn sample(frame: Res<bevy::diagnostic::FrameCount>, streamer: Option<Res<crate::world::Streamer>>, mut previous: Local<NvfMeshAlloc>, mut last: Local<u64>, pace: Res<StreamPace>) {
        let now = stamp();
        let interval = now - *last;
        *last = now;
        let cur = nvf_mesh_alloc();
        let delta = cur.since(&previous);
        *previous = cur;
        let take = |n: &AtomicU64| n.swap(0, Ordering::Relaxed);
        let row = [frame.0 as u64, interval, pace.adaptive.update.map_or(0, |d| d.as_micros() as u64),
            take(&STREAM), take(&APPLY), take(&MODELS), take(&TAKEN), take(&AHEAD), take(&PARTS),
            take(&STARTS), take(&LIST), streamer.as_ref().map_or(0, |s| s.loaded.len() as u64),
            streamer.as_ref().map_or(0, |s| s.spawning.len() as u64),
            (delta.ms*1000.0) as u64, delta.written, delta.freed, delta.slab_bytes, delta.copied_bytes];
        let mut rows = RECORDS.lock().unwrap();
        if rows.len()<12000 {
            rows.push(row);
            let p = PHASES.each_ref().map(|v| v.load(Ordering::Relaxed));
            let mut extra = [0; 22];
            extra[..5].copy_from_slice(&[row[0], p[1].saturating_sub(p[0]), p[2].saturating_sub(p[1]), p[3].saturating_sub(p[2]), now.saturating_sub(p[3])]);
            extra[5..].copy_from_slice(&nvf_play::entry_timing::take());
            EXTRAS.lock().unwrap().push(extra);
            let mut v=[0;24];
            v[..5].copy_from_slice(&[row[0],bevy::render::pipelined_rendering::probe::stamp(),take(&WARM),take(&QUIET),MEDIA.load(Ordering::Relaxed)]);
            v[5..9].copy_from_slice(&p);
            v[9]=now;
            v[10..17].copy_from_slice(&*LAST_CPU.lock().unwrap());
            v[17..24].copy_from_slice(&usage());
            TIMES.lock().unwrap().push(v);
        }
    }
    pub fn dump() {
        for r in RECORDS.lock().unwrap().iter() { info!("entry-cost: {r:?}"); }
        bevy::render::pipelined_rendering::probe::dump();
        for r in TIMES.lock().unwrap().iter() { info!("wall-cost: {r:?}"); }
        for r in EXTRAS.lock().unwrap().iter() { info!("phase-cost: {r:?}"); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(pace: &mut StreamPace, own_ms: u64, work_ms: u64, wait_ms: u64) {
        pace.spent(Duration::from_millis(work_ms));
        pace.adaptive.update = Some(Duration::from_millis(own_ms + work_ms));
        pace.frame((own_ms + work_ms + wait_ms) as f32 / 1000.0, false);
    }

    #[test]
    fn adaptive_shares_update_cost_at_every_cadence_not_wait_or_stream_time() {
        assert_eq!(Mode::parse(Some(" adaptive ")), Mode::Adaptive);
        for own_ms in [4, 9, 18, 31] {
            let mut pace = StreamPace::new(Mode::Adaptive);
            pace.share = 0.4;
            for wait_ms in [0, 7, 22, 100] {
                for work_ms in [0, 6] {
                    for _ in 0..WINDOW {
                        sample(&mut pace, own_ms, work_ms, wait_ms);
                    }
                    let allowance = pace.allowance.unwrap().as_secs_f32();
                    assert!((allowance - own_ms as f32 * 0.0004).abs() < 1e-7);
                }
            }
            assert!(!pace.summary().contains("fps"));
        }
    }

    #[test]
    fn exhausted_allowance_keeps_progress_and_protects_urgent_work() {
        let mut pace = StreamPace::new(Mode::Adaptive);
        sample(&mut pace, 8, 0, 0);
        let job = Duration::from_millis(4);
        let slice = pace.time(job);
        assert!(slice < job);
        pace.spent(Duration::from_millis(5));
        assert!(pace.time(job) > Duration::ZERO && pace.time(job) < slice);
        assert_eq!(pace.count(0), 0);
        assert_eq!(pace.count(1), 1);
        assert_eq!(pace.queued_time(Queue::Cells, job, true, true), job);
        assert_eq!(pace.queued_time(Queue::Actors, job, true, true), job);
        assert_eq!(pace.queued_time(Queue::Staged, job, true, true), job);
        pace.adaptive.update = Some(Duration::from_millis(13));
        pace.frame(0.023, false);
        assert_eq!(pace.adaptive.over, 1);
        assert_eq!(pace.adaptive.urgent.load(Ordering::Relaxed), 3);
        pace.frame(0.02, true);
        assert_eq!(pace.time(job), job);
        assert_eq!(pace.count(20), 20);
        assert!(pace.allowance.is_none());
        // No update sample while held. On release, neither that work nor
        // the long interval across the loading screen enters the estimator.
        pace.spent(Duration::from_millis(80));
        pace.frame(0.09, false);
        assert_eq!(pace.filled, 2);
        sample(&mut pace, 8, 0, 0);
        assert_eq!(pace.time(job), slice);
    }

    #[test]
    fn stagger_only_fresh_nonurgent_gameplay_work() {
        let mut pace = StreamPace::new(Mode::Adaptive);
        assert!(!pace.stagger(Queue::Cells, false));
        sample(&mut pace, 8, 0, 0);
        assert!(pace.stagger(Queue::Cells, false));
        assert!(!pace.stagger(Queue::Cells, true));
        for _ in 0..32 {
            pace.queued_time(Queue::Cells, Duration::from_millis(3), true, false);
            sample(&mut pace, 8, 0, 9);
        }
        assert!(!pace.stagger(Queue::Cells, false));
        assert!(pace.stagger(Queue::Actors, false));
        pace.frame(0.02, true);
        assert!(!pace.stagger(Queue::Actors, false));
        let mut shared = StreamPace::new(Mode::Shared);
        sample(&mut shared, 8, 0, 0);
        assert!(!shared.stagger(Queue::Cells, false));
    }

    #[test]
    fn queue_age_is_per_queue_and_elapsed_not_frame_count() {
        let job = Duration::from_millis(4);
        for cadence_ms in [5, 10, 25, 50] {
            let mut pace = StreamPace::new(Mode::Adaptive);
            sample(&mut pace, 4, 0, 0);
            for _ in 0..(250 / cadence_ms) {
                pace.queued_time(Queue::Models, job, true, false);
                sample(&mut pace, 4, 0, cadence_ms - 4);
            }
            let aged = pace.queued_time(Queue::Models, job, true, false);
            assert!(aged.abs_diff(job / 2) < Duration::from_micros(1));
            assert!(pace.queued_time(Queue::Actors, job, true, false) < aged);
            for _ in 0..(300 / cadence_ms) {
                pace.queued_time(Queue::Models, job, true, false);
                sample(&mut pace, 4, 0, cadence_ms - 4);
            }
            assert_eq!(pace.queued_time(Queue::Models, job, true, false), job);
            sample(&mut pace, 4, 0, 0);
            pace.queued_time(Queue::Models, job, false, false);
            sample(&mut pace, 4, 0, 0);
            assert_eq!(pace.queued_time(Queue::Models, job, true, false), pace.time(job));
        }
    }

    fn settled(pace: &mut StreamPace, frame: f32) {
        for _ in 0..WINDOW { pace.frame(frame, false); }
    }

    #[test]
    fn budgets_are_whole_at_the_reference_rate_and_below() {
        for fps in [60.0, 59.0, 30.0, 12.0] {
            let mut pace = StreamPace::new(Mode::Scale);
            settled(&mut pace, 1.0 / fps);
            assert_eq!(pace.scale(), 1.0, "{fps} fps");
            assert_eq!(pace.time(Duration::from_millis(3)), Duration::from_millis(3));
            assert_eq!(pace.count(12), 12);
        }
    }

    #[test]
    fn a_faster_frame_gets_the_same_share_of_itself() {
        let mut pace = StreamPace::new(Mode::Scale);
        settled(&mut pace, 1.0 / 150.0);
        assert!((pace.scale() - 0.4).abs() < 1e-3, "{}", pace.scale());
        let spawn = pace.time(Duration::from_millis(3)).as_secs_f32();
        assert!((spawn - 0.0012).abs() < 1e-5, "{spawn}");
        // The same work a second as at 60 fps.
        assert!((spawn * 150.0 - 0.003 * 60.0).abs() < 1e-4);
        assert_eq!(pace.count(12), 5);
        assert_eq!(pace.count(64), 26);
        assert_eq!(pace.count(3), 1);
        assert_eq!(pace.count(400), 160);
    }

    #[test]
    fn the_share_has_a_floor_and_a_count_is_at_least_one() {
        let mut pace = StreamPace::new(Mode::Scale);
        settled(&mut pace, 1.0 / 1000.0);
        assert_eq!(pace.scale(), LEAST_SCALE);
        assert_eq!(pace.count(1), 1);
        assert_eq!(pace.count(2), 1);
        assert_eq!(pace.count(0), 0);
        assert!((pace.time(Duration::from_millis(4)).as_secs_f32() - 0.001).abs() < 1e-6);
    }

    #[test]
    fn the_budgets_are_whole_until_the_frame_rate_is_known() {
        let mut pace = StreamPace::new(Mode::Scale);
        for _ in 0..WINDOW / 2 - 1 { pace.frame(1.0 / 150.0, false); }
        assert_eq!(pace.scale(), 1.0);
        pace.frame(1.0 / 150.0, false);
        assert!(pace.scale() < 1.0);
    }

    #[test]
    fn streaming_work_does_not_raise_its_own_budget() {
        let mut pace = StreamPace::new(Mode::Scale);
        settled(&mut pace, 1.0 / 150.0);
        let before = pace.scale();
        // A long stretch of crossings: every frame 5 ms longer, all of it reported.
        for _ in 0..4 * WINDOW {
            pace.spent(Duration::from_millis(3));
            pace.spent(Duration::from_millis(2));
            pace.frame(1.0 / 150.0 + 0.005, false);
        }
        assert!((pace.scale() - before).abs() < 1e-3, "{} against {before}", pace.scale());
        // Unreported, the same frames would have raised it.
        for _ in 0..WINDOW { pace.frame(1.0 / 150.0 + 0.005, false); }
        assert!(pace.scale() > before + 0.2);
    }

    #[test]
    fn stalls_and_loading_screens_are_left_out() {
        let mut pace = StreamPace::new(Mode::Scale);
        settled(&mut pace, 1.0 / 150.0);
        let before = pace.scale();
        for _ in 0..WINDOW {
            pace.frame(0.3, false);
            pace.frame(0.0, false);
        }
        assert_eq!(pace.scale(), before);
        // Behind a loading screen the budgets are whole; the median is kept for after it.
        for _ in 0..WINDOW {
            pace.frame(0.02, true);
            assert_eq!(pace.scale(), 1.0);
        }
        pace.frame(1.0 / 150.0, false);
        assert_eq!(pace.scale(), before);
        // One slow frame among fast ones does not move the median either.
        pace.frame(0.05, false);
        assert_eq!(pace.scale(), before);
    }

    #[test]
    fn jobs_share_half_the_frame() {
        let mut pace = StreamPace::new(Mode::Shared);
        settled(&mut pace, 1.0 / 150.0);
        let ms = |d: Duration| d.as_secs_f32() * 1000.0;
        // 150 fps: each budget at 0.4, and 3.33 ms for all the jobs together.
        assert!((ms(pace.time(Duration::from_millis(3))) - 1.2).abs() < 1e-3);
        assert_eq!(pace.count(24), 10);
        // A cell's start ran to 2.5 ms: the read-ahead gets what is left, not its 1.6 ms.
        pace.spent(Duration::from_micros(2500));
        assert!((ms(pace.time(Duration::from_millis(4))) - 0.833).abs() < 2e-3, "{}", ms(pace.time(Duration::from_millis(4))));
        assert_eq!(pace.count(24), 10, "counts are whole while any of the allowance is left");
        // Used up: a quarter of each job's own, and at least one of a count.
        pace.spent(Duration::from_millis(1));
        assert!((ms(pace.time(Duration::from_millis(4))) - 0.4).abs() < 1e-3);
        assert_eq!(pace.count(24), 3);
        assert_eq!(pace.count(12), 1);
        assert_eq!(pace.count(1), 1);
        assert_eq!(pace.count(0), 0);
        // The next frame starts whole again, and the frame is counted as held back.
        pace.frame(1.0 / 150.0 + 0.0035, false);
        assert!((ms(pace.time(Duration::from_millis(4))) - 1.6).abs() < 1e-3);
        assert!(pace.summary().ends_with("a job held to the frame's allowance in 1"), "{}", pace.summary());
    }

    #[test]
    fn at_sixty_frames_a_second_or_less_the_share_changes_nothing() {
        for fps in [60.0, 45.0, 30.0] {
            let mut pace = StreamPace::new(Mode::Shared);
            settled(&mut pace, 1.0 / fps);
            // Every time budget spent in full (13 ms, more than half a 60 fps frame), and a
            // job that ran over its own, still leave the next jobs theirs whole.
            for budget in [2, 3, 4, 4] {
                assert_eq!(pace.time(Duration::from_millis(budget)), Duration::from_millis(budget), "{fps} fps");
                pace.spent(Duration::from_millis(budget));
            }
            pace.spent(Duration::from_millis(10));
            assert_eq!(pace.time(Duration::from_millis(4)), Duration::from_millis(4), "{fps} fps");
            assert_eq!(pace.count(24), 24, "{fps} fps");
            pace.frame(1.0 / fps, false);
            assert!(pace.summary().ends_with("a job held to the frame's allowance in 0"), "{fps} fps: {}", pace.summary());
        }
    }

    #[test]
    fn held_to_sixty_by_vsync_streaming_work_changes_nothing() {
        // Every frame 16.67 ms (or a little under: the display's clock) with 2 to 9 ms of
        // streaming reported in it: the frames less that work are well under 1/60 s.
        for (frame, work) in [(1.0 / 60.0, 2), (1.0 / 60.0, 9), (0.0166, 5), (1.0 / 62.0, 4)] {
            let mut pace = StreamPace::new(Mode::Shared);
            for _ in 0..WINDOW {
                pace.spent(Duration::from_millis(work));
                pace.frame(frame, false);
            }
            assert_eq!(pace.scale(), 1.0, "{frame} s, {work} ms");
            pace.spent(Duration::from_millis(10));
            assert_eq!(pace.time(Duration::from_millis(4)), Duration::from_millis(4), "{frame} s, {work} ms");
            assert_eq!(pace.count(24), 24);
        }
        // Clearly faster than the margin (66 fps), it follows the frame rate again.
        let mut pace = StreamPace::new(Mode::Shared);
        settled(&mut pace, 1.0 / 66.0);
        assert!(pace.scale() < 1.0);
    }

    #[test]
    fn the_aid_picks_what_follows_the_frame_rate() {
        assert_eq!(Mode::parse(None), Mode::Shared);
        assert_eq!(Mode::parse(Some("1")), Mode::Shared);
        assert_eq!(Mode::parse(Some(" 0 ")), Mode::Off);
        assert_eq!(Mode::parse(Some("scale")), Mode::Scale);
        let mut alone = StreamPace::new(Mode::Scale);
        settled(&mut alone, 1.0 / 150.0);
        alone.spent(Duration::from_millis(50));
        assert!((alone.time(Duration::from_millis(3)).as_secs_f32() - 0.0012).abs() < 1e-5);
    }

    #[test]
    fn switched_off_the_budgets_stay_whole() {
        let mut pace = StreamPace::new(Mode::Off);
        settled(&mut pace, 1.0 / 240.0);
        assert_eq!(pace.scale(), 1.0);
        assert_eq!(pace.count(24), 24);
        assert!(pace.summary().starts_with("stream pace summary: off"));
    }
}
