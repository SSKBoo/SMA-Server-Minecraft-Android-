use std::path::Path;

use crate::packs::{extract_all_zip_entries_safe, resolve_safe_pack_path, PackKind, PackRegistry};

pub const MAX_SCRIPT_OPS_PER_TICK: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptEventKind {
    ChatSend,
    PlayerBreakBlock,
    PlayerPlaceBlock,
    Interval,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptAction {
    SendMessage(String),
    RunCommand(String),
}

#[derive(Clone, Debug)]
pub struct ScriptHandler {
    pub kind: ScriptEventKind,
    pub interval_ticks: u64,
    pub actions: Vec<ScriptAction>,
}

#[derive(Clone, Debug, Default)]
pub struct ScriptRunOutcome {
    pub ops_executed: usize,
    pub truncated_by_quota: bool,
    pub messages: Vec<String>,
    pub commands: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ScriptHost {
    pub handlers: Vec<ScriptHandler>,
    pub script_files: usize,
}

fn extract_quoted_arg(call: &str) -> Option<String> {
    let start = call.find('(')?;
    let rest = &call[start + 1..];
    for quote in ['"', '\'', '`'] {
        if let Some(q1) = rest.find(quote) {
            let after = &rest[q1 + 1..];
            if let Some(q2) = after.find(quote) {
                return Some(after[..q2].to_string());
            }
        }
    }
    None
}

fn parse_actions_from_body(body: &str) -> Vec<ScriptAction> {
    let mut actions = Vec::new();
    for line in body.lines().flat_map(|l| l.split(';')) {
        let t = line.trim();
        if t.contains("world.sendMessage(") {
            if let Some(msg) = extract_quoted_arg(t) {
                actions.push(ScriptAction::SendMessage(msg));
            }
        } else if t.contains(".runCommand(") {
            if let Some(cmd) = extract_quoted_arg(t) {
                actions.push(ScriptAction::RunCommand(cmd));
            }
        }
    }
    actions
}

impl ScriptHost {
    pub fn load_from_pack_registry(pack_reg: &PackRegistry, base_dir: &Path) -> Self {
        let mut host = Self::default();
        for pack in &pack_reg.packs {
            if pack.kind != PackKind::Behavior {
                continue;
            }
            if let Ok(entries) = extract_all_zip_entries_safe(&pack.data) {
                for (name, bytes) in entries {
                    if name.ends_with(".js") || name.ends_with(".mjs") {
                        if let Ok(src) = std::str::from_utf8(&bytes) {
                            host.ingest_script(src);
                        }
                    }
                }
            }
        }

        let bp_dir = base_dir.join("behavior_packs");
        if let Ok(read) = std::fs::read_dir(&bp_dir) {
            for entry in read.flatten() {
                let p = entry.path();
                if p.is_dir() && resolve_safe_pack_path(&bp_dir, &p).is_ok() {
                    host.scan_folder(&p);
                }
            }
        }
        host
    }

    fn scan_folder(&mut self, dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                self.scan_folder(&path);
            } else if meta.is_file() {
                let is_js = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("js") || e.eq_ignore_ascii_case("mjs"));
                if is_js {
                    if let Ok(src) = std::fs::read_to_string(&path) {
                        self.ingest_script(&src);
                    }
                }
            }
        }
    }

    pub fn ingest_script(&mut self, source: &str) {
        self.script_files += 1;
        let markers = [
            (
                "world.afterEvents.chatSend.subscribe(",
                ScriptEventKind::ChatSend,
            ),
            (
                "world.afterEvents.playerBreakBlock.subscribe(",
                ScriptEventKind::PlayerBreakBlock,
            ),
            (
                "world.afterEvents.playerPlaceBlock.subscribe(",
                ScriptEventKind::PlayerPlaceBlock,
            ),
            ("system.runInterval(", ScriptEventKind::Interval),
        ];

        for (marker, kind) in markers {
            let mut search_from = 0usize;
            while let Some(pos) = source[search_from..].find(marker) {
                let abs = search_from + pos + marker.len();
                let Some(brace_open) = source[abs..].find('{') else {
                    break;
                };
                let body_start = abs + brace_open + 1;
                let mut depth = 1usize;
                let mut body_end = body_start;
                for (i, ch) in source[body_start..].char_indices() {
                    if ch == '{' {
                        depth += 1;
                    } else if ch == '}' {
                        depth -= 1;
                        if depth == 0 {
                            body_end = body_start + i;
                            break;
                        }
                    }
                }
                if depth != 0 {
                    break;
                }
                let body = &source[body_start..body_end];
                let actions = parse_actions_from_body(body);
                let interval_ticks = if kind == ScriptEventKind::Interval {
                    source[body_end..]
                        .split(')')
                        .next()
                        .and_then(|s| s.split(',').nth(1))
                        .and_then(|n| n.trim().parse::<u64>().ok())
                        .unwrap_or(20)
                        .max(1)
                } else {
                    0
                };
                if !actions.is_empty() {
                    self.handlers.push(ScriptHandler {
                        kind,
                        interval_ticks,
                        actions,
                    });
                }
                search_from = body_end + 1;
            }
        }
    }

    pub fn emit_event(
        &self,
        kind: ScriptEventKind,
        tick: u64,
        context: &[(&str, &str)],
    ) -> ScriptRunOutcome {
        let mut out = ScriptRunOutcome::default();
        for h in &self.handlers {
            if h.kind != kind {
                continue;
            }
            if kind == ScriptEventKind::Interval && !tick.is_multiple_of(h.interval_ticks) {
                continue;
            }
            for act in &h.actions {
                if out.ops_executed >= MAX_SCRIPT_OPS_PER_TICK {
                    out.truncated_by_quota = true;
                    return out;
                }
                out.ops_executed += 1;
                match act {
                    ScriptAction::SendMessage(tmpl) => {
                        let mut msg = tmpl.clone();
                        for (k, v) in context {
                            msg = msg.replace(k, v);
                        }
                        out.messages.push(msg);
                    }
                    ScriptAction::RunCommand(tmpl) => {
                        let mut cmd = tmpl.clone();
                        for (k, v) in context {
                            cmd = cmd.replace(k, v);
                        }
                        out.commands.push(cmd);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_engine_runs_minecraft_server_events_and_enforces_ops_quota() {
        let js = r#"
            import { world, system } from "@minecraft/server";
            world.afterEvents.chatSend.subscribe((ev) => {
                world.sendMessage("Eco: ${ev.message}");
            });
            world.afterEvents.playerBreakBlock.subscribe((ev) => {
                dimension.runCommand("/say Bloque roto en ${ev.pos}");
            });
            system.runInterval(() => {
                world.sendMessage("Intervalo OK");
            }, 20);
        "#;
        let mut host = ScriptHost::default();
        host.ingest_script(js);
        assert_eq!(host.handlers.len(), 3);

        let chat = host.emit_event(ScriptEventKind::ChatSend, 1, &[("${ev.message}", "Hola")]);
        assert_eq!(chat.messages, vec!["Eco: Hola"]);

        let brk = host.emit_event(
            ScriptEventKind::PlayerBreakBlock,
            1,
            &[("${ev.pos}", "1,64,1")],
        );
        assert_eq!(brk.commands, vec!["/say Bloque roto en 1,64,1"]);

        let tick20 = host.emit_event(ScriptEventKind::Interval, 20, &[]);
        assert_eq!(tick20.messages, vec!["Intervalo OK"]);

        // Cuota MAX_SCRIPT_OPS_PER_TICK = 1024
        let mut big = String::from("system.runInterval(() => {\n");
        for _ in 0..1500 {
            big.push_str("  world.sendMessage(\"ping\");\n");
        }
        big.push_str("}, 1);");
        let mut big_host = ScriptHost::default();
        big_host.ingest_script(&big);
        let res = big_host.emit_event(ScriptEventKind::Interval, 1, &[]);
        assert_eq!(res.ops_executed, MAX_SCRIPT_OPS_PER_TICK);
        assert!(res.truncated_by_quota);
    }
}
