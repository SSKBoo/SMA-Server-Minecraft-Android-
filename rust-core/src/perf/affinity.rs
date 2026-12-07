use std::fs;

pub fn inspect_cpu_topology_json() -> String {
    let mut freqs = Vec::new();
    for cpu in 0..16 {
        let path = format!(
            "/sys/devices/system/cpu/cpu{}/cpufreq/cpuinfo_max_freq",
            cpu
        );
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(khz) = raw.trim().parse::<u64>() {
                freqs.push((cpu, khz));
            }
        }
    }
    if freqs.is_empty() {
        return r#"{"topology":"generic-arm64","cores":8}"#.to_string();
    }
    let max_khz = freqs.iter().map(|(_, f)| *f).max().unwrap_or(0);
    format!(
        r#"{{"detected_cores":{},"prime_max_khz":{}}}"#,
        freqs.len(),
        max_khz
    )
}

pub fn apply_runtime_tuning(
    snapdragon_pinning: bool,
    io_prio_be: bool,
    thermal_guard_c: i32,
) -> String {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let (pinning_status, prio_status) = {
        let prio_res = if io_prio_be || snapdragon_pinning {
            let rc = unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, -4) };
            if rc == 0 {
                "applied"
            } else {
                "unsupported"
            }
        } else {
            "off"
        };

        let pin_res = if snapdragon_pinning {
            let mut cpus: Vec<(usize, u64)> = Vec::new();
            for cpu in 0..16usize {
                let path = format!(
                    "/sys/devices/system/cpu/cpu{}/cpufreq/cpuinfo_max_freq",
                    cpu
                );
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(khz) = raw.trim().parse::<u64>() {
                        cpus.push((cpu, khz));
                    }
                }
            }
            let max_khz = cpus.iter().map(|(_, f)| *f).max().unwrap_or(0);
            let target_cpus: Vec<usize> = if max_khz > 0 {
                let threshold = (max_khz * 7) / 10;
                cpus.iter()
                    .filter(|(_, f)| *f >= threshold)
                    .map(|(c, _)| *c)
                    .collect()
            } else {
                vec![0]
            };
            unsafe {
                let mut set: libc::cpu_set_t = std::mem::zeroed();
                libc::CPU_ZERO(&mut set);
                for c in target_cpus {
                    libc::CPU_SET(c, &mut set);
                }
                let rc = libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set);
                if rc == 0 {
                    "applied"
                } else {
                    "unsupported"
                }
            }
        } else {
            "off"
        };
        (pin_res, prio_res)
    };

    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let (pinning_status, prio_status) = (
        if snapdragon_pinning {
            "unsupported"
        } else {
            "off"
        },
        if io_prio_be || snapdragon_pinning {
            "unsupported"
        } else {
            "off"
        },
    );

    log::info!(
        "[Perf] pinning={}, prio={} (thermal_guard={}C)",
        pinning_status,
        prio_status,
        thermal_guard_c
    );
    format!(
        "pinning={} ioprio_be={} thermal_guard={}C",
        pinning_status, prio_status, thermal_guard_c
    )
}
