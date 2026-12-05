use std::collections::HashMap;
use std::path::Path;

use crate::packs::resolve_safe_pack_path;

pub const FUEL_PER_EVENT: u64 = 50_000;
pub const MAX_WASM_MEMORY_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_WASM_PAGES: u32 = (MAX_WASM_MEMORY_BYTES / 65_536) as u32;
pub const MAX_WASM_PLUGINS: usize = 16;
pub const MAX_WASM_BINARY_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_WASM_LOCALS: usize = 4096;
pub const MAX_WASM_SECTION_ITEMS: u32 = 4096;
const MAX_WASM_STACK: usize = 4096;
const MAX_CALL_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WasmTrap {
    OutOfFuel,
    MemoryOutOfBounds,
    StackOverflow,
    StackUnderflow,
    CallDepthExceeded,
    Unreachable,
    InvalidModule(String),
}

#[derive(Clone, Debug, Default)]
pub struct HostActionLog {
    pub logs: Vec<String>,
    pub chats: Vec<String>,
    pub commands: Vec<String>,
    pub block_sets: Vec<(i32, i32, i32, i32)>,
    pub item_gives: Vec<(i32, i32, i32)>,
}

pub trait WasmHostCallbacks {
    fn on_log(&mut self, plugin: &str, msg: &str);
    fn on_broadcast_chat(&mut self, msg: &str);
    fn on_get_block(&self, x: i32, y: i32, z: i32) -> i32;
    fn on_set_block(&mut self, x: i32, y: i32, z: i32, id: i32);
    fn on_give_item(&mut self, player_id: i32, item_id: i32, count: i32);
    fn on_run_command(&mut self, cmd: &str);
}

#[derive(Default)]
pub struct RecordingHostCallbacks {
    pub actions: HostActionLog,
    pub blocks: HashMap<(i32, i32, i32), i32>,
}

impl WasmHostCallbacks for RecordingHostCallbacks {
    fn on_log(&mut self, plugin: &str, msg: &str) {
        self.actions.logs.push(format!("[{}] {}", plugin, msg));
    }
    fn on_broadcast_chat(&mut self, msg: &str) {
        self.actions.chats.push(msg.to_string());
    }
    fn on_get_block(&self, x: i32, y: i32, z: i32) -> i32 {
        self.blocks.get(&(x, y, z)).copied().unwrap_or(0)
    }
    fn on_set_block(&mut self, x: i32, y: i32, z: i32, id: i32) {
        self.blocks.insert((x, y, z), id);
        self.actions.block_sets.push((x, y, z, id));
    }
    fn on_give_item(&mut self, player_id: i32, item_id: i32, count: i32) {
        self.actions.item_gives.push((player_id, item_id, count));
    }
    fn on_run_command(&mut self, cmd: &str) {
        self.actions.commands.push(cmd.to_string());
    }
}

#[derive(Clone, Debug)]
struct FuncType {
    params: usize,
    _results: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HostImport {
    Log,
    BroadcastChat,
    GetBlock,
    SetBlock,
    GiveItem,
    RunCommand,
}

#[derive(Clone, Debug)]
struct LocalFunc {
    type_idx: usize,
    locals_count: usize,
    body: Vec<u8>,
}

#[derive(Clone, Debug)]
struct WasmModule {
    types: Vec<FuncType>,
    imports: Vec<(usize, HostImport)>,
    funcs: Vec<LocalFunc>,
    exports: HashMap<String, usize>,
    initial_pages: u32,
    data_segments: Vec<(usize, Vec<u8>)>,
}

fn read_leb_u32(bytes: &[u8], pos: &mut usize) -> Result<u32, WasmTrap> {
    let mut res = 0u32;
    let mut shift = 0u32;
    for _ in 0..5 {
        let b = *bytes
            .get(*pos)
            .ok_or_else(|| WasmTrap::InvalidModule("EOF leyendo LEB128 u32".into()))?;
        *pos += 1;
        res |= u32::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Ok(res);
        }
        shift += 7;
    }
    Err(WasmTrap::InvalidModule("LEB128 u32 excede 5 bytes".into()))
}

fn read_leb_i32(bytes: &[u8], pos: &mut usize) -> Result<i32, WasmTrap> {
    let mut res = 0i32;
    let mut shift = 0u32;
    for _ in 0..5 {
        let b = *bytes
            .get(*pos)
            .ok_or_else(|| WasmTrap::InvalidModule("EOF leyendo LEB128 i32".into()))?;
        *pos += 1;
        res |= i32::from(b & 0x7f) << shift;
        shift += 7;
        if (b & 0x80) == 0 {
            if shift < 32 && (b & 0x40) != 0 {
                res |= !0i32 << shift;
            }
            return Ok(res);
        }
    }
    Err(WasmTrap::InvalidModule("LEB128 i32 excede 5 bytes".into()))
}

fn read_wasm_str(bytes: &[u8], pos: &mut usize) -> Result<String, WasmTrap> {
    let len = read_leb_u32(bytes, pos)? as usize;
    let end = pos
        .checked_add(len)
        .filter(|&e| e <= bytes.len())
        .ok_or_else(|| WasmTrap::InvalidModule("String WASM fuera de rango".into()))?;
    let s = std::str::from_utf8(&bytes[*pos..end])
        .map_err(|_| WasmTrap::InvalidModule("UTF-8 inválido en módulo WASM".into()))?
        .to_string();
    *pos = end;
    Ok(s)
}

fn parse_wasm_module(bytes: &[u8]) -> Result<WasmModule, WasmTrap> {
    if bytes.len() > MAX_WASM_BINARY_BYTES {
        return Err(WasmTrap::InvalidModule("Binario WASM excede 8 MiB".into()));
    }
    if bytes.len() < 8 || &bytes[0..8] != b"\0asm\x01\0\0\0" {
        return Err(WasmTrap::InvalidModule("Cabecera WASM inválida".into()));
    }

    let mut types = Vec::new();
    let mut imports = Vec::new();
    let mut func_type_indices = Vec::new();
    let mut funcs = Vec::new();
    let mut exports = HashMap::new();
    let mut initial_pages = 1u32;
    let mut data_segments = Vec::new();

    let mut pos = 8usize;
    while pos < bytes.len() {
        let sec_id = bytes[pos];
        pos += 1;
        let sec_len = read_leb_u32(bytes, &mut pos)? as usize;
        let sec_end = pos
            .checked_add(sec_len)
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| WasmTrap::InvalidModule("Sección WASM truncada".into()))?;
        let sec = &bytes[pos..sec_end];
        pos = sec_end;

        let mut sp = 0usize;
        match sec_id {
            1 => {
                // Type section
                let count = read_leb_u32(sec, &mut sp)?;
                for _ in 0..count {
                    let form = *sec
                        .get(sp)
                        .ok_or_else(|| WasmTrap::InvalidModule("EOF type".into()))?;
                    sp += 1;
                    if form != 0x60 {
                        return Err(WasmTrap::InvalidModule("Tipo no-func".into()));
                    }
                    let params = read_leb_u32(sec, &mut sp)? as usize;
                    sp = sp
                        .checked_add(params)
                        .filter(|&e| e <= sec.len())
                        .ok_or_else(|| WasmTrap::InvalidModule("EOF params".into()))?;
                    let results = read_leb_u32(sec, &mut sp)? as usize;
                    sp = sp
                        .checked_add(results)
                        .filter(|&e| e <= sec.len())
                        .ok_or_else(|| WasmTrap::InvalidModule("EOF results".into()))?;
                    types.push(FuncType {
                        params,
                        _results: results,
                    });
                }
            }
            2 => {
                // Import section
                let count = read_leb_u32(sec, &mut sp)?;
                for _ in 0..count {
                    let _mod_name = read_wasm_str(sec, &mut sp)?;
                    let field_name = read_wasm_str(sec, &mut sp)?;
                    let kind = *sec
                        .get(sp)
                        .ok_or_else(|| WasmTrap::InvalidModule("EOF import kind".into()))?;
                    sp += 1;
                    if kind == 0x00 {
                        let type_idx = read_leb_u32(sec, &mut sp)? as usize;
                        let ft = types.get(type_idx).ok_or_else(|| {
                            WasmTrap::InvalidModule("type_idx de HostImport fuera de rango".into())
                        })?;
                        let (host, expected_params) = match field_name.as_str() {
                            "host_log" => (HostImport::Log, 2),
                            "host_broadcast_chat" => (HostImport::BroadcastChat, 2),
                            "host_get_block" => (HostImport::GetBlock, 3),
                            "host_set_block" => (HostImport::SetBlock, 4),
                            "host_give_item" => (HostImport::GiveItem, 3),
                            "host_run_command" => (HostImport::RunCommand, 2),
                            other => {
                                return Err(WasmTrap::InvalidModule(format!(
                                    "Import ABI no permitido: {}",
                                    other
                                )))
                            }
                        };
                        if ft.params != expected_params {
                            return Err(WasmTrap::InvalidModule(format!(
                                "Aridad inválida para {}: esperada {}, recibida {}",
                                field_name, expected_params, ft.params
                            )));
                        }
                        imports.push((type_idx, host));
                    } else {
                        return Err(WasmTrap::InvalidModule(
                            "Solo imports func soportados".into(),
                        ));
                    }
                }
            }
            3 => {
                // Function section
                let count = read_leb_u32(sec, &mut sp)?;
                if count > MAX_WASM_SECTION_ITEMS {
                    return Err(WasmTrap::InvalidModule("Demasiadas funciones WASM".into()));
                }
                for _ in 0..count {
                    func_type_indices.push(read_leb_u32(sec, &mut sp)? as usize);
                }
            }
            5 => {
                // Memory section
                let count = read_leb_u32(sec, &mut sp)?;
                if count > 0 {
                    let flags = *sec
                        .get(sp)
                        .ok_or_else(|| WasmTrap::InvalidModule("EOF mem flags".into()))?;
                    sp += 1;
                    initial_pages = read_leb_u32(sec, &mut sp)?;
                    if initial_pages > MAX_WASM_PAGES {
                        return Err(WasmTrap::InvalidModule(
                            "Memoria inicial WASM excede 4 MiB".into(),
                        ));
                    }
                    if (flags & 0x01) != 0 {
                        let _max = read_leb_u32(sec, &mut sp)?;
                    }
                }
            }
            7 => {
                // Export section
                let count = read_leb_u32(sec, &mut sp)?;
                for _ in 0..count {
                    let name = read_wasm_str(sec, &mut sp)?;
                    let kind = *sec
                        .get(sp)
                        .ok_or_else(|| WasmTrap::InvalidModule("EOF export kind".into()))?;
                    sp += 1;
                    let idx = read_leb_u32(sec, &mut sp)? as usize;
                    if kind == 0x00 {
                        exports.insert(name, idx);
                    }
                }
            }
            10 => {
                // Code section
                let count = read_leb_u32(sec, &mut sp)? as usize;
                if count != func_type_indices.len() {
                    return Err(WasmTrap::InvalidModule(
                        "Desajuste Function/Code count".into(),
                    ));
                }
                for &type_idx in func_type_indices.iter().take(count) {
                    let body_len = read_leb_u32(sec, &mut sp)? as usize;
                    let body_end = sp
                        .checked_add(body_len)
                        .filter(|&e| e <= sec.len())
                        .ok_or_else(|| WasmTrap::InvalidModule("Code body truncado".into()))?;
                    let body_slice = &sec[sp..body_end];
                    sp = body_end;
                    let mut bp = 0usize;
                    let local_decls = read_leb_u32(body_slice, &mut bp)?;
                    if local_decls > MAX_WASM_LOCALS as u32 {
                        return Err(WasmTrap::InvalidModule("Exceso de local_decls WASM".into()));
                    }
                    let mut locals_count = 0usize;
                    for _ in 0..local_decls {
                        let n = read_leb_u32(body_slice, &mut bp)? as usize;
                        let _vt = body_slice
                            .get(bp)
                            .ok_or_else(|| WasmTrap::InvalidModule("EOF local type".into()))?;
                        bp += 1;
                        locals_count = locals_count.saturating_add(n);
                        if locals_count > MAX_WASM_LOCALS {
                            return Err(WasmTrap::InvalidModule(
                                "Exceso de variables locales WASM".into(),
                            ));
                        }
                    }
                    funcs.push(LocalFunc {
                        type_idx,
                        locals_count,
                        body: body_slice[bp..].to_vec(),
                    });
                }
            }
            11 => {
                // Data section (active segments with i32.const offset)
                let count = read_leb_u32(sec, &mut sp)?;
                if count > MAX_WASM_SECTION_ITEMS {
                    return Err(WasmTrap::InvalidModule(
                        "Demasiados segmentos Data WASM".into(),
                    ));
                }
                for _ in 0..count {
                    let flags = read_leb_u32(sec, &mut sp)?;
                    if flags != 0 {
                        return Err(WasmTrap::InvalidModule(
                            "Data flags != 0 no soportados".into(),
                        ));
                    }
                    let op = *sec
                        .get(sp)
                        .ok_or_else(|| WasmTrap::InvalidModule("EOF data expr".into()))?;
                    sp += 1;
                    let offset = if op == 0x41 {
                        read_leb_i32(sec, &mut sp)?.max(0) as usize
                    } else {
                        0
                    };
                    if sec.get(sp) == Some(&0x0b) {
                        sp += 1;
                    }
                    let dlen = read_leb_u32(sec, &mut sp)? as usize;
                    let dend = sp
                        .checked_add(dlen)
                        .filter(|&e| e <= sec.len())
                        .ok_or_else(|| WasmTrap::InvalidModule("Data truncado".into()))?;
                    data_segments.push((offset, sec[sp..dend].to_vec()));
                    sp = dend;
                }
            }
            _ => {}
        }
    }

    Ok(WasmModule {
        types,
        imports,
        funcs,
        exports,
        initial_pages,
        data_segments,
    })
}

#[derive(Clone, Debug)]
struct BlockFrame {
    is_loop: bool,
    start_pc: usize,
    end_pc: usize,
}

fn find_matching_end(code: &[u8], start_pc: usize) -> usize {
    let mut depth = 1usize;
    let mut pc = start_pc;
    while pc < code.len() {
        let op = code[pc];
        pc += 1;
        match op {
            0x02..=0x04 => {
                depth += 1;
                pc += 1; // blocktype
            }
            0x0b => {
                depth -= 1;
                if depth == 0 {
                    return pc;
                }
            }
            0x0c | 0x0d | 0x10 | 0x20 | 0x21 | 0x22 | 0x41 => {
                let _ = read_leb_u32(code, &mut pc);
            }
            _ => {}
        }
    }
    code.len()
}

pub struct WasmPluginInstance {
    pub name: String,
    pub trap_count: u64,
    pub last_trap: Option<String>,
    module: WasmModule,
    memory: Vec<u8>,
}

impl WasmPluginInstance {
    pub fn from_bytes(name: String, bytes: &[u8]) -> Result<Self, String> {
        let module = parse_wasm_module(bytes).map_err(|e| format!("{:?}", e))?;
        let mem_bytes = (module.initial_pages as usize)
            .saturating_mul(65_536)
            .min(MAX_WASM_MEMORY_BYTES);
        let mut memory = vec![0u8; mem_bytes];
        for (off, seg) in &module.data_segments {
            if let Some(end) = off.checked_add(seg.len()) {
                if end <= memory.len() {
                    memory[*off..end].copy_from_slice(seg);
                }
            }
        }
        Ok(Self {
            name,
            trap_count: 0,
            last_trap: None,
            module,
            memory,
        })
    }

    pub fn memory_bytes(&self) -> usize {
        self.memory.len()
    }

    fn read_mem_str(&self, ptr: i32, len: i32) -> Result<String, WasmTrap> {
        if ptr < 0 || len < 0 {
            return Err(WasmTrap::MemoryOutOfBounds);
        }
        let start = ptr as usize;
        let end = start
            .checked_add(len as usize)
            .filter(|&e| e <= self.memory.len())
            .ok_or(WasmTrap::MemoryOutOfBounds)?;
        Ok(String::from_utf8_lossy(&self.memory[start..end]).to_string())
    }

    fn write_scratch(&mut self, offset: usize, text: &str) -> Result<(i32, i32), WasmTrap> {
        let bytes = text.as_bytes();
        let end = offset
            .checked_add(bytes.len())
            .filter(|&e| e <= self.memory.len())
            .ok_or(WasmTrap::MemoryOutOfBounds)?;
        self.memory[offset..end].copy_from_slice(bytes);
        Ok((offset as i32, bytes.len() as i32))
    }

    pub fn call_hook(
        &mut self,
        hook_name: &str,
        args: &[i32],
        host: &mut dyn WasmHostCallbacks,
    ) -> Result<(), WasmTrap> {
        let Some(&func_idx) = self.module.exports.get(hook_name) else {
            return Ok(());
        };
        let mut fuel = FUEL_PER_EVENT;
        let mut stack = Vec::with_capacity(64);
        for &a in args {
            stack.push(a);
        }
        let res = self.exec_func(func_idx, &mut stack, &mut fuel, 0, host);
        if let Err(ref trap) = res {
            self.trap_count = self.trap_count.saturating_add(1);
            self.last_trap = Some(format!("{}: {:?}", hook_name, trap));
        }
        res
    }

    fn exec_func(
        &mut self,
        func_idx: usize,
        stack: &mut Vec<i32>,
        fuel: &mut u64,
        depth: usize,
        host: &mut dyn WasmHostCallbacks,
    ) -> Result<(), WasmTrap> {
        if depth >= MAX_CALL_DEPTH {
            return Err(WasmTrap::CallDepthExceeded);
        }
        if func_idx < self.module.imports.len() {
            let (type_idx, import) = self.module.imports[func_idx];
            let params = self
                .module
                .types
                .get(type_idx)
                .map(|t| t.params)
                .unwrap_or(0);
            if stack.len() < params {
                return Err(WasmTrap::StackUnderflow);
            }
            let base = stack.len() - params;
            let p: Vec<i32> = stack.drain(base..).collect();
            match import {
                HostImport::Log => {
                    let msg = self.read_mem_str(p[0], p[1])?;
                    host.on_log(&self.name, &msg);
                }
                HostImport::BroadcastChat => {
                    let msg = self.read_mem_str(p[0], p[1])?;
                    host.on_broadcast_chat(&msg);
                }
                HostImport::GetBlock => {
                    let val = host.on_get_block(p[0], p[1], p[2]);
                    stack.push(val);
                }
                HostImport::SetBlock => {
                    host.on_set_block(p[0], p[1], p[2], p[3]);
                }
                HostImport::GiveItem => {
                    host.on_give_item(p[0], p[1], p[2]);
                }
                HostImport::RunCommand => {
                    let cmd = self.read_mem_str(p[0], p[1])?;
                    host.on_run_command(&cmd);
                }
            }
            return Ok(());
        }

        let local_idx = func_idx - self.module.imports.len();
        let func = self
            .module
            .funcs
            .get(local_idx)
            .ok_or_else(|| WasmTrap::InvalidModule("Índice de función inválido".into()))?
            .clone();
        let param_count = self
            .module
            .types
            .get(func.type_idx)
            .map(|t| t.params)
            .unwrap_or(0);
        if stack.len() < param_count {
            return Err(WasmTrap::StackUnderflow);
        }
        let mut locals = vec![0i32; param_count + func.locals_count];
        for i in (0..param_count).rev() {
            locals[i] = stack.pop().ok_or(WasmTrap::StackUnderflow)?;
        }

        let code = &func.body;
        let mut pc = 0usize;
        let mut frames: Vec<BlockFrame> = Vec::new();
        while pc < code.len() {
            if *fuel == 0 {
                return Err(WasmTrap::OutOfFuel);
            }
            *fuel -= 1;
            let op = code[pc];
            pc += 1;
            match op {
                0x00 => return Err(WasmTrap::Unreachable),
                0x01 => {} // nop
                0x02 | 0x03 => {
                    let _block_type = code.get(pc).copied().unwrap_or(0x40);
                    pc += 1;
                    let end_pc = find_matching_end(code, pc);
                    frames.push(BlockFrame {
                        is_loop: op == 0x03,
                        start_pc: pc,
                        end_pc,
                    });
                }
                0x0b => {
                    if frames.pop().is_none() {
                        return Ok(());
                    }
                }
                0x0c | 0x0d => {
                    let label = read_leb_u32(code, &mut pc)? as usize;
                    let do_branch = if op == 0x0d {
                        stack.pop().ok_or(WasmTrap::StackUnderflow)? != 0
                    } else {
                        true
                    };
                    if do_branch {
                        if label >= frames.len() {
                            return Ok(());
                        }
                        let target_idx = frames.len() - 1 - label;
                        let target = frames[target_idx].clone();
                        frames.truncate(target_idx + 1);
                        if target.is_loop {
                            pc = target.start_pc;
                        } else {
                            frames.pop();
                            pc = target.end_pc;
                        }
                    }
                }
                0x0f => return Ok(()), // return
                0x10 => {
                    let target = read_leb_u32(code, &mut pc)? as usize;
                    self.exec_func(target, stack, fuel, depth + 1, host)?;
                }
                0x1a => {
                    stack.pop().ok_or(WasmTrap::StackUnderflow)?;
                }
                0x20 => {
                    let idx = read_leb_u32(code, &mut pc)? as usize;
                    let v = *locals.get(idx).ok_or(WasmTrap::StackUnderflow)?;
                    if stack.len() >= MAX_WASM_STACK {
                        return Err(WasmTrap::StackOverflow);
                    }
                    stack.push(v);
                }
                0x21 => {
                    let idx = read_leb_u32(code, &mut pc)? as usize;
                    let v = stack.pop().ok_or(WasmTrap::StackUnderflow)?;
                    if let Some(slot) = locals.get_mut(idx) {
                        *slot = v;
                    }
                }
                0x41 => {
                    let v = read_leb_i32(code, &mut pc)?;
                    if stack.len() >= MAX_WASM_STACK {
                        return Err(WasmTrap::StackOverflow);
                    }
                    stack.push(v);
                }
                0x46 => {
                    let b = stack.pop().ok_or(WasmTrap::StackUnderflow)?;
                    let a = stack.pop().ok_or(WasmTrap::StackUnderflow)?;
                    stack.push(i32::from(a == b));
                }
                0x48 => {
                    let b = stack.pop().ok_or(WasmTrap::StackUnderflow)?;
                    let a = stack.pop().ok_or(WasmTrap::StackUnderflow)?;
                    stack.push(i32::from(a < b));
                }
                0x6a => {
                    let b = stack.pop().ok_or(WasmTrap::StackUnderflow)?;
                    let a = stack.pop().ok_or(WasmTrap::StackUnderflow)?;
                    stack.push(a.wrapping_add(b));
                }
                0x6b => {
                    let b = stack.pop().ok_or(WasmTrap::StackUnderflow)?;
                    let a = stack.pop().ok_or(WasmTrap::StackUnderflow)?;
                    stack.push(a.wrapping_sub(b));
                }
                _ => return Err(WasmTrap::InvalidModule(format!("Opcode {:#x}", op))),
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct PluginHost {
    pub plugins: Vec<WasmPluginInstance>,
}

impl PluginHost {
    pub fn load_from_world_dir(world_dir: &Path) -> Self {
        let mut plugins = Vec::new();
        let dir = world_dir.join("plugins");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Self { plugins };
        };
        for entry in entries.flatten() {
            if plugins.len() >= MAX_WASM_PLUGINS {
                break;
            }
            let path = entry.path();
            if path
                .extension()
                .and_then(|s| s.to_str())
                .is_none_or(|e| !e.eq_ignore_ascii_case("wasm"))
            {
                continue;
            }
            if resolve_safe_pack_path(&dir, &path).is_err() {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || meta.len() > MAX_WASM_BINARY_BYTES as u64 {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "plugin.wasm".to_string());
            if let Ok(inst) = WasmPluginInstance::from_bytes(name, &bytes) {
                plugins.push(inst);
            }
        }
        Self { plugins }
    }

    pub fn dispatch_load(&mut self, host: &mut dyn WasmHostCallbacks) {
        for p in &mut self.plugins {
            let _ = p.call_hook("on_load", &[], host);
        }
    }

    pub fn dispatch_tick(&mut self, tick: i32, host: &mut dyn WasmHostCallbacks) {
        for p in &mut self.plugins {
            let _ = p.call_hook("on_tick", &[tick], host);
        }
    }

    pub fn dispatch_player_join(&mut self, player_id: i32, host: &mut dyn WasmHostCallbacks) {
        for p in &mut self.plugins {
            let _ = p.call_hook("on_player_join", &[player_id], host);
        }
    }

    pub fn dispatch_player_chat(&mut self, msg: &str, host: &mut dyn WasmHostCallbacks) {
        for p in &mut self.plugins {
            if let Ok((ptr, len)) = p.write_scratch(0, msg) {
                let _ = p.call_hook("on_player_chat", &[ptr, len], host);
            }
        }
    }

    pub fn dispatch_block_break(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        block_id: i32,
        host: &mut dyn WasmHostCallbacks,
    ) {
        for p in &mut self.plugins {
            let _ = p.call_hook("on_block_break", &[x, y, z, block_id], host);
        }
    }

    pub fn dispatch_block_place(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        block_id: i32,
        host: &mut dyn WasmHostCallbacks,
    ) {
        for p in &mut self.plugins {
            let _ = p.call_hook("on_block_place", &[x, y, z, block_id], host);
        }
    }

    pub fn dispatch_command(&mut self, cmd: &str, host: &mut dyn WasmHostCallbacks) {
        for p in &mut self.plugins {
            if let Ok((ptr, len)) = p.write_scratch(0, cmd) {
                let _ = p.call_hook("on_command", &[ptr, len], host);
            }
        }
    }

    pub fn status_report(&self) -> String {
        if self.plugins.is_empty() {
            return "Plugins WASM: 0 cargados".to_string();
        }
        let items: Vec<String> = self
            .plugins
            .iter()
            .map(|p| {
                format!(
                    "{} (mem={}KiB, traps={})",
                    p.name,
                    p.memory_bytes() / 1024,
                    p.trap_count
                )
            })
            .collect();
        format!(
            "Plugins WASM ({}): {}",
            self.plugins.len(),
            items.join(", ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_leb_u32(mut v: u32, out: &mut Vec<u8>) {
        loop {
            if (v & !0x7f) == 0 {
                out.push(v as u8);
                return;
            }
            out.push(((v & 0x7f) | 0x80) as u8);
            v >>= 7;
        }
    }

    fn wasm_section(id: u8, payload: &[u8]) -> Vec<u8> {
        let mut s = vec![id];
        push_leb_u32(payload.len() as u32, &mut s);
        s.extend_from_slice(payload);
        s
    }

    fn build_hello_plugin_wasm() -> Vec<u8> {
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        // Type 0: () -> () ; Type 1: (i32, i32) -> () ; Type 2: (i32, i32, i32, i32) -> ()
        let types = [
            3, 0x60, 0, 0, // type 0
            0x60, 2, 0x7f, 0x7f, 0, // type 1
            0x60, 4, 0x7f, 0x7f, 0x7f, 0x7f, 0, // type 2
        ];
        wasm.extend_from_slice(&wasm_section(1, &types));

        // Imports: 0 = host_log(i32,i32), 1 = host_set_block(i32,i32,i32,i32)
        let mut imp = vec![2];
        for (name, tid) in [("host_log", 1u8), ("host_set_block", 2u8)] {
            imp.push(3);
            imp.extend_from_slice(b"env");
            imp.push(name.len() as u8);
            imp.extend_from_slice(name.as_bytes());
            imp.push(0x00);
            imp.push(tid);
        }
        wasm.extend_from_slice(&wasm_section(2, &imp));

        // Functions: func 2 = on_load (type 0), func 3 = on_block_break (type 2)
        wasm.extend_from_slice(&wasm_section(3, &[2, 0, 2]));
        // Memory: 1 page (64 KiB)
        wasm.extend_from_slice(&wasm_section(5, &[1, 0, 1]));
        // Exports
        let mut exp = vec![2];
        for (name, idx) in [("on_load", 2u8), ("on_block_break", 3u8)] {
            exp.push(name.len() as u8);
            exp.extend_from_slice(name.as_bytes());
            exp.push(0x00);
            exp.push(idx);
        }
        wasm.extend_from_slice(&wasm_section(7, &exp));

        // Code: on_load calls host_log(0, 5); on_block_break calls host_set_block(1, 63, 1, 7)
        let b1 = [0u8, 0x41, 0, 0x41, 5, 0x10, 0, 0x0b];
        let b2 = [0u8, 0x41, 1, 0x41, 0x3f, 0x41, 1, 0x41, 7, 0x10, 1, 0x0b];
        let mut code = vec![2];
        code.push(b1.len() as u8);
        code.extend_from_slice(&b1);
        code.push(b2.len() as u8);
        code.extend_from_slice(&b2);
        wasm.extend_from_slice(&wasm_section(10, &code));

        // Data: "hello" at offset 0
        let data = [1u8, 0, 0x41, 0, 0x0b, 5, b'h', b'e', b'l', b'l', b'o'];
        wasm.extend_from_slice(&wasm_section(11, &data));
        wasm
    }

    fn build_infinite_loop_wasm() -> Vec<u8> {
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        wasm.extend_from_slice(&wasm_section(1, &[1, 0x60, 1, 0x7f, 0])); // (i32) -> ()
        wasm.extend_from_slice(&wasm_section(3, &[1, 0]));
        wasm.extend_from_slice(&wasm_section(5, &[1, 0, 1]));
        let mut exp = vec![1, 7];
        exp.extend_from_slice(b"on_tick");
        exp.push(0x00);
        exp.push(0);
        wasm.extend_from_slice(&wasm_section(7, &exp));
        // loop { br 0 }
        let body = [0u8, 0x03, 0x40, 0x0c, 0x00, 0x0b, 0x0b];
        let mut code = vec![1, body.len() as u8];
        code.extend_from_slice(&body);
        wasm.extend_from_slice(&wasm_section(10, &code));
        wasm
    }

    #[test]
    fn wasm_plugin_runs_hooks_and_cuts_infinite_loop_via_fuel() {
        let mut host = RecordingHostCallbacks::default();
        let mut ph = PluginHost {
            plugins: vec![
                WasmPluginInstance::from_bytes("hello.wasm".into(), &build_hello_plugin_wasm())
                    .expect("load hello"),
                WasmPluginInstance::from_bytes("loop.wasm".into(), &build_infinite_loop_wasm())
                    .expect("load loop"),
            ],
        };

        ph.dispatch_load(&mut host);
        assert_eq!(host.actions.logs, vec!["[hello.wasm] hello"]);

        ph.dispatch_block_break(1, 63, 1, 2, &mut host);
        assert_eq!(host.actions.block_sets, vec![(1, 63, 1, 7)]);

        ph.dispatch_tick(1, &mut host);
        assert_eq!(ph.plugins[0].trap_count, 0);
        assert_eq!(ph.plugins[1].trap_count, 1);
        assert!(ph.plugins[1]
            .last_trap
            .as_deref()
            .is_some_and(|s| s.contains("OutOfFuel")));
    }

    #[test]
    fn wasm_host_import_with_wrong_arity_is_rejected_without_panic() {
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        // Type 0: () -> () — aridad incorrecta para host_log (espera 2)
        wasm.extend_from_slice(&wasm_section(1, &[1, 0x60, 0, 0]));
        let mut imp = vec![1, 3];
        imp.extend_from_slice(b"env");
        imp.push(8);
        imp.extend_from_slice(b"host_log");
        imp.push(0x00);
        imp.push(0); // type 0 (0 params instead of 2)
        wasm.extend_from_slice(&wasm_section(2, &imp));

        assert!(WasmPluginInstance::from_bytes("bad_arity.wasm".into(), &wasm).is_err());
    }
}
