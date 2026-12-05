use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::Instant;

pub const METRICS_WINDOW_TICKS: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServerMetricsSnapshot {
    pub tps: f32,
    pub mspt: f32,
    pub online_players: usize,
    pub entity_count: usize,
    pub drop_count: usize,
    pub world_time: i32,
    pub rss_mb: f32,
    pub uptime_secs: u64,
}

impl Default for ServerMetricsSnapshot {
    fn default() -> Self {
        Self {
            tps: 20.0,
            mspt: 0.0,
            online_players: 0,
            entity_count: 0,
            drop_count: 0,
            world_time: 6000,
            rss_mb: 0.0,
            uptime_secs: 0,
        }
    }
}

#[derive(Debug)]
pub struct MetricsTracker {
    started_at: Instant,
    tick_durations_us: VecDeque<u64>,
}

impl Default for MetricsTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsTracker {
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
            tick_durations_us: VecDeque::with_capacity(METRICS_WINDOW_TICKS),
        }
    }

    pub fn record_tick(&mut self, duration_us: u64) {
        if self.tick_durations_us.len() >= METRICS_WINDOW_TICKS {
            self.tick_durations_us.pop_front();
        }
        self.tick_durations_us.push_back(duration_us);
    }

    pub fn mspt(&self) -> f32 {
        if self.tick_durations_us.is_empty() {
            return 0.0;
        }
        let sum: u64 = self.tick_durations_us.iter().copied().sum();
        (sum as f32) / (self.tick_durations_us.len() as f32) / 1000.0
    }

    pub fn tps(&self) -> f32 {
        let mspt = self.mspt();
        if mspt <= 50.0 {
            20.0
        } else {
            (1000.0 / mspt).clamp(0.0, 20.0)
        }
    }

    pub fn snapshot(
        &self,
        online_players: usize,
        entity_count: usize,
        drop_count: usize,
        world_time: i32,
    ) -> ServerMetricsSnapshot {
        ServerMetricsSnapshot {
            tps: self.tps(),
            mspt: self.mspt(),
            online_players,
            entity_count,
            drop_count,
            world_time,
            rss_mb: read_process_rss_mb(),
            uptime_secs: self.started_at.elapsed().as_secs(),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn read_process_rss_mb() -> f32 {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return 0.0;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            if let Some(kb) = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u64>().ok())
            {
                return (kb as f32) / 1024.0;
            }
        }
    }
    0.0
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn read_process_rss_mb() -> f32 {
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_tracker_computes_tps_and_mspt_from_ticks() {
        let mut tracker = MetricsTracker::new();
        // 10 ms por tick -> 20.0 TPS
        for _ in 0..20 {
            tracker.record_tick(10_000);
        }
        let s1 = tracker.snapshot(2, 5, 1, 6000);
        assert!((s1.mspt - 10.0).abs() < 0.01);
        assert!((s1.tps - 20.0).abs() < 0.01);
        assert_eq!(s1.online_players, 2);

        // 100 ms por tick -> 10.0 TPS
        for _ in 0..20 {
            tracker.record_tick(100_000);
        }
        let s2 = tracker.snapshot(2, 5, 1, 6020);
        assert!((s2.mspt - 100.0).abs() < 0.01);
        assert!((s2.tps - 10.0).abs() < 0.01);
    }
}
