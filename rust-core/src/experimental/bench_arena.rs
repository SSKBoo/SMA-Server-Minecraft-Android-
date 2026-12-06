use crate::config::HardwareTier;
use crate::experimental::workflow::{ResourceGuard, WorkflowEngine};
use crate::perf::spatial_grid::SpatialHashGrid;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchReport {
    pub iterations: usize,
    pub scenario_a_us: u64,
    pub scenario_b_eco_us: u64,
    pub scenario_b_full_us: u64,
    pub eco_ops_executed: usize,
    pub full_ops_executed: usize,
    pub eco_within_budget: bool,
}

/// Harness determinista A/B: compara tick base (Escenario A) vs SpatialHashGrid + wf-* + ResourceGuard (Escenario B).
pub fn run_ab_benchmark(iterations: usize) -> BenchReport {
    let iters = iterations.max(1);
    let tmp = std::env::temp_dir().join(format!("bedrockdroid_bench_arena_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::create_dir_all(&tmp);

    // Escenario A: tick base sin eventos experimentales
    let t0_a = Instant::now();
    let mut acc_a = 0u64;
    for i in 0..iters {
        acc_a = acc_a.wrapping_add((i as u64).wrapping_mul(31));
    }
    std::hint::black_box(acc_a);
    let scenario_a_us = t0_a.elapsed().as_micros() as u64;

    // Escenario B (Eco)
    let eco_guard = ResourceGuard::from_profile(HardwareTier::Eco.profile(3072, 4));
    let mut grid = SpatialHashGrid::new();
    for i in 0..64i32 {
        grid.insert(i as u64 + 1, (i * 2) as f32, (i * 3) as f32);
    }
    let mut wf_eco = WorkflowEngine::new();
    let plan_eco = wf_eco.plan_action("terraform", "bench");
    let _ = wf_eco.confirm_plan(&tmp, &plan_eco.plan_id);

    let t0_eco = Instant::now();
    let mut eco_ops_executed = 0usize;
    let mut nearby_buf = Vec::with_capacity(16);
    for _ in 0..iters {
        grid.query_radius(0.0, 0.0, 32.0, &mut nearby_buf);
        eco_ops_executed += wf_eco.step_tick(&tmp, eco_guard, 0);
    }
    let scenario_b_eco_us = t0_eco.elapsed().as_micros() as u64;
    let avg_eco_us = scenario_b_eco_us / (iters as u64);
    let eco_within_budget = avg_eco_us <= eco_guard.tick_budget_us;

    // Escenario B (Full)
    let full_guard = ResourceGuard::from_profile(HardwareTier::Full.profile(12288, 8));
    let mut wf_full = WorkflowEngine::new();
    let plan_full = wf_full.plan_action("terraform", "bench_full");
    let _ = wf_full.confirm_plan(&tmp, &plan_full.plan_id);

    let t0_full = Instant::now();
    let mut full_ops_executed = 0usize;
    for _ in 0..iters {
        grid.query_radius(0.0, 0.0, 64.0, &mut nearby_buf);
        full_ops_executed += wf_full.step_tick(&tmp, full_guard, 0);
    }
    let scenario_b_full_us = t0_full.elapsed().as_micros() as u64;

    let _ = std::fs::remove_dir_all(&tmp);

    BenchReport {
        iterations: iters,
        scenario_a_us,
        scenario_b_eco_us,
        scenario_b_full_us,
        eco_ops_executed,
        full_ops_executed,
        eco_within_budget,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benchmark_arena_ab_respects_eco_budget() {
        let report = run_ab_benchmark(10);
        assert_eq!(report.iterations, 10);
        assert!(report.eco_ops_executed > 0);
        assert!(report.full_ops_executed > 0);
        assert!(
            report.eco_within_budget,
            "Eco avg tick exceeded budget: {:?}",
            report
        );
    }
}
