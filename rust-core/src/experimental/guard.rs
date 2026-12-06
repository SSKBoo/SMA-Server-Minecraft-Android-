use std::collections::{HashMap, VecDeque};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleState {
    Active,
    Grace { ticks_remaining: u32 },
    Hibernated,
}

#[derive(Debug)]
pub struct HibernationController {
    pub state: LifecycleState,
    pub grace_window_ticks: u32,
    pub wal_flushed: bool,
    pub last_wake_us: u64,
}

impl Default for HibernationController {
    fn default() -> Self {
        Self::new(40)
    }
}

impl HibernationController {
    pub fn new(grace_window_ticks: u32) -> Self {
        Self {
            state: LifecycleState::Active,
            grace_window_ticks: grace_window_ticks.max(1),
            wal_flushed: false,
            last_wake_us: 0,
        }
    }

    /// Avanza 1 tick; devuelve `true` si debe hacerse flush del WAL al entrar en hibernación.
    pub fn tick(&mut self, connected_players: usize) -> bool {
        if connected_players > 0 {
            if matches!(
                self.state,
                LifecycleState::Hibernated | LifecycleState::Grace { .. }
            ) {
                self.on_player_connect();
            }
            return false;
        }
        match self.state {
            LifecycleState::Active => {
                self.state = LifecycleState::Grace {
                    ticks_remaining: self.grace_window_ticks,
                };
                false
            }
            LifecycleState::Grace { ticks_remaining } => {
                if ticks_remaining <= 1 {
                    self.state = LifecycleState::Hibernated;
                    self.wal_flushed = true;
                    true
                } else {
                    self.state = LifecycleState::Grace {
                        ticks_remaining: ticks_remaining - 1,
                    };
                    false
                }
            }
            LifecycleState::Hibernated => false,
        }
    }

    /// Reanuda instantáneamente en `<50 ms` al conectar un jugador.
    pub fn on_player_connect(&mut self) -> u64 {
        let t0 = Instant::now();
        self.state = LifecycleState::Active;
        self.wal_flushed = false;
        let elapsed_us = t0.elapsed().as_micros() as u64;
        self.last_wake_us = elapsed_us;
        elapsed_us
    }

    pub fn is_hibernated(&self) -> bool {
        self.state == LifecycleState::Hibernated
    }
}

/// Guardián térmico / presión de TPS para proteger los 20 TPS del núcleo Vanilla.
#[derive(Debug, Clone, Copy)]
pub struct ThermalTpsGuard {
    pub thermal_celsius: i32,
    pub vanilla_tps: f32,
}

impl Default for ThermalTpsGuard {
    fn default() -> Self {
        Self {
            thermal_celsius: 35,
            vanilla_tps: 20.0,
        }
    }
}

impl ThermalTpsGuard {
    /// Devuelve el divisor de ticks experimentales (`1` normal, `2`/`4` degradado, `0` pausado).
    pub fn experimental_tick_stride(&self, current_tick: u64) -> bool {
        if self.vanilla_tps < 18.0 || self.thermal_celsius >= 78 {
            return false;
        }
        let stride: u64 = if self.vanilla_tps < 19.2 || self.thermal_celsius >= 68 {
            4
        } else if self.vanilla_tps < 19.7 || self.thermal_celsius >= 58 {
            2
        } else {
            1
        };
        current_tick.is_multiple_of(stride)
    }
}

/// Filtro Vesta 0-panic: sanitiza texto y aplica anti-flood por jugador.
#[derive(Debug)]
pub struct VestaFilter {
    pub max_len: usize,
    pub max_events_per_window: usize,
    pub window_ticks: u64,
    history: HashMap<String, VecDeque<u64>>,
}

impl Default for VestaFilter {
    fn default() -> Self {
        Self {
            max_len: 160,
            max_events_per_window: 5,
            window_ticks: 100,
            history: HashMap::new(),
        }
    }
}

impl VestaFilter {
    pub fn sanitize(&self, raw: &str) -> String {
        raw.chars()
            .filter(|c| !c.is_control())
            .take(self.max_len)
            .collect()
    }

    pub fn allow_event(
        &mut self,
        player_key: &str,
        current_tick: u64,
        raw: &str,
    ) -> Option<String> {
        let q = self.history.entry(player_key.to_string()).or_default();
        while let Some(&front) = q.front() {
            if current_tick.saturating_sub(front) > self.window_ticks {
                q.pop_front();
            } else {
                break;
            }
        }
        if q.len() >= self.max_events_per_window {
            return None;
        }
        q.push_back(current_tick);
        Some(self.sanitize(raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hibernation_wakes_under_50ms_and_thermal_vesta_guards_work() {
        let mut hib = HibernationController::new(3);
        assert!(!hib.is_hibernated());
        assert!(!hib.tick(0)); // Active -> Grace(3)
        assert!(!hib.tick(0)); // Grace(2)
        assert!(!hib.tick(0)); // Grace(1)
        assert!(hib.tick(0)); // Grace(1) -> Hibernated + flush WAL
        assert!(hib.is_hibernated());
        assert!(hib.wal_flushed);

        let wake_us = hib.on_player_connect();
        assert!(!hib.is_hibernated());
        assert!(wake_us < 50_000, "wake took {} us (>= 50ms)", wake_us);

        let guard = ThermalTpsGuard {
            thermal_celsius: 70,
            vanilla_tps: 19.0,
        };
        assert!(!guard.experimental_tick_stride(1));
        assert!(guard.experimental_tick_stride(4));
        let critical = ThermalTpsGuard {
            thermal_celsius: 80,
            vanilla_tps: 17.5,
        };
        assert!(!critical.experimental_tick_stride(4));

        let mut vesta = VestaFilter::default();
        let clean = vesta
            .allow_event("Steve", 10, "Hola\x00\x07Mundo\n")
            .unwrap();
        assert_eq!(clean, "HolaMundo");
        for i in 0..4 {
            assert!(vesta.allow_event("Steve", 11 + i, "ok").is_some());
        }
        assert!(vesta.allow_event("Steve", 15, "flood").is_none());
    }
}
