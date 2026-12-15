//! Linux memory PSI. `some total` counts microseconds during which at least one task
//! stalled [documented: kernel Documentation/accounting/psi.rst]. A cgroup can include
//! other processes; neither counter measures just the game's stalls.

use std::time::Instant;

fn some_us(text: &str) -> Option<u64> {
    let some = text.lines().find_map(|l| l.strip_prefix("some "))?;
    some.split_whitespace().find_map(|f| f.strip_prefix("total="))?.parse().ok()
}

/// Unified hierarchy at its usual mount. Don't follow namespace-relative `..` out of it,
/// or report the root hierarchy's system total a second time as the game's group.
fn group_path(membership: &str) -> Option<&str> {
    let path = membership.lines().find_map(|l| l.strip_prefix("0::/"))?;
    path.split('/').all(|c| !matches!(c, "" | "." | "..")).then_some(path)
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Totals {
    system: Option<u64>,
    group: Option<(String, u64)>,
}

#[cfg(target_os = "linux")]
impl Totals {
    pub(crate) fn read() -> Self {
        use std::fs::read_to_string;
        let system = read_to_string("/proc/pressure/memory").ok().and_then(|s| some_us(&s));
        let group = read_to_string("/proc/self/cgroup").ok().and_then(|s| {
            let path = group_path(&s)?;
            let text = read_to_string(format!("/sys/fs/cgroup/{path}/memory.pressure")).ok()?;
            Some((path.to_owned(), some_us(&text)?))
        });
        Self { system, group }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Watch {
    apply: bool,
    previous: Option<(Instant, Totals)>,
    hot: u8,
    quiet: u8,
    step: u8,
}

impl Watch {
    pub(crate) fn new(mode: &str) -> Option<Self> {
        let apply = match mode.trim() {
            "log" => false,
            "1" => true,
            _ => return None,
        };
        Some(Self { apply, ..Self::default() })
    }

    /// System and group shares stalled over the actual interval. Prefer the narrower
    /// signal; never subtract across a migration, missing reading or counter reset.
    pub(crate) fn sample(&mut self, now: Instant, totals: Totals, ram_used: Option<f64>) -> (Option<f64>, Option<f64>) {
        let mut system = None;
        let mut group = None;
        if let Some((then, old)) = &self.previous {
            let elapsed = now.duration_since(*then).as_secs_f64();
            let delta = |a: u64, b: u64| {
                let share = b.checked_sub(a)? as f64 / (elapsed * 1e6);
                (elapsed <= 10.0 && share <= 1.0).then_some(share)
            };
            system = old.system.zip(totals.system).and_then(|(a, b)| delta(a, b));
            if let (Some((before, a)), Some((after, b))) = (&old.group, &totals.group) {
                if before == after {
                    group = delta(*a, *b);
                }
            }
        }
        // Start a fresh interval on a change of source, even when we have both system
        // readings. A single hot group interval and one busy system interval aren't a pair.
        let had_group = self.previous.as_ref().is_some_and(|(_, old)| old.group.is_some());
        let stalled = if had_group || totals.group.is_some() { group } else { system };
        self.previous = Some((now, totals));
        self.adjust(ram_used, stalled);
        (system, group)
    }

    /// [design] Two checks with both <15% available and >=1% stalled per step; three
    /// clear checks to unwind one. Hold in the dead band. No evidence: no extra limit.
    fn adjust(&mut self, ram_used: Option<f64>, stalled: Option<f64>) {
        let (Some(ram), Some(stalls)) = (ram_used, stalled) else {
            self.hot = 0;
            self.quiet = 0;
            self.step = 0;
            return;
        };
        self.hot = if ram > 0.85 && stalls >= 0.01 { self.hot + 1 } else { 0 };
        self.quiet = if ram < 0.80 || stalls <= 0.0025 { self.quiet + 1 } else { 0 };
        if self.hot == 2 {
            self.step = (self.step + 1).min(4);
            self.hot = 0;
        } else if self.quiet == 3 {
            self.step = self.step.saturating_sub(1);
            self.quiet = 0;
        }
    }

    /// Keep at least half the original grace and never shorten one minute or less.
    /// Don't lower the count limit: that could evict even brand new read-ahead work.
    pub(crate) fn keep_secs(&self, base: f64) -> f64 {
        if !self.apply || base <= 60.0 {
            return base;
        }
        (base * (1.0 - f64::from(self.step) / 8.0)).max(60.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn only_some_total_and_a_non_root_v2_group_count() {
        assert_eq!(some_us("full total=22\nsome avg10=0.00 total=341 avg60=1.0\n"), Some(341));
        assert_eq!(some_us("some avg10=3.0\nfull total=22"), None);
        assert_eq!(some_us("some total=-1"), None);
        assert_eq!(group_path("1:cpu:/old\n0::/user.slice/game.scope\n"), Some("user.slice/game.scope"));
        for s in ["0::/", "0::/../host", "0:://other", "1:memory:/game"] {
            assert_eq!(group_path(s), None);
        }
    }

    #[test]
    fn system_stalls_do_not_override_a_quiet_group_or_bridge_counter_resets() {
        let mut w = Watch::new("1").unwrap();
        let start = Instant::now();
        let mut tick = |s, system, group: Option<(&str, u64)>| {
            let totals = Totals { system, group: group.map(|(name, us)| (name.to_owned(), us)) };
            let shares = w.sample(start + Duration::from_secs(s), totals, Some(0.87));
            (shares, w.keep_secs(300.0))
        };
        assert_eq!(tick(0, Some(0), Some(("a", 1))), ((None, None), 300.0));
        assert_eq!(tick(2, Some(40000), Some(("a", 1))), ((Some(0.02), Some(0.0)), 300.0));
        assert_eq!(tick(6, Some(120000), Some(("a", 1))), ((Some(0.02), Some(0.0)), 300.0));
        assert_eq!(tick(8, Some(160000), Some(("b", 60000))).0, (Some(0.02), None));
        assert_eq!(tick(10, Some(200000), Some(("b", 100000))).0, (Some(0.02), Some(0.02)));
        assert_eq!(tick(12, Some(240000), None).1, 300.0);
        assert_eq!(tick(14, Some(280000), None).1, 300.0);
        assert_eq!(tick(16, Some(320000), None).1, 262.5);
        assert_eq!(tick(18, Some(0), None), ((None, None), 300.0));
        assert_eq!(tick(20, None, None).0, (None, None));
        assert_eq!(tick(22, Some(100000), None).0, (None, None));
        assert_eq!(tick(40, Some(1100000), None).0, (None, None));
    }

    #[test]
    fn sustained_coincidence_only_with_a_floor_and_gradual_recovery() {
        assert!(Watch::new("0").is_none());
        let mut w = Watch::new("1").unwrap();
        for _ in 0..8 {
            w.adjust(Some(0.50), Some(0.05));
            w.adjust(Some(0.88), Some(0.00));
            w.adjust(Some(0.88), Some(0.02));
        }
        assert_eq!(w.keep_secs(300.0), 300.0);
        for _ in 0..10 {
            w.adjust(Some(0.88), Some(0.02));
        }
        assert_eq!(w.keep_secs(300.0), 150.0);
        assert_eq!(w.keep_secs(90.0), 60.0);
        assert_eq!(w.keep_secs(30.0), 30.0);
        for _ in 0..6 {
            w.adjust(Some(0.83), Some(0.005));
        }
        for _ in 0..2 {
            w.adjust(Some(0.87), Some(0.0));
        }
        assert_eq!(w.keep_secs(300.0), 150.0);
        w.adjust(Some(0.87), Some(0.0));
        assert_eq!(w.keep_secs(300.0), 187.5);
        w.adjust(None, Some(0.03));
        assert_eq!(w.keep_secs(300.0), 300.0);
        let mut log = Watch::new("log").unwrap();
        for _ in 0..8 {
            log.adjust(Some(0.87), Some(0.05));
        }
        assert_eq!(log.keep_secs(300.0), 300.0);
    }
}
