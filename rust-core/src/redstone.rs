use crate::world::ChunkStore;
use bytes::Bytes;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

/// Propiedad NBT tipada para calcular hashes de estado Bedrock NBTX (sin `version`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NbtProp<'a> {
    Byte(&'a str, u8),
    Int(&'a str, i32),
    Str(&'a str, &'a str),
}

impl<'a> NbtProp<'a> {
    fn name(&self) -> &'a str {
        match self {
            NbtProp::Byte(n, _) | NbtProp::Int(n, _) | NbtProp::Str(n, _) => n,
        }
    }
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for &b in bytes {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn push_nbt_str(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    out.extend_from_slice(&(b.len() as u16).to_le_bytes());
    out.extend_from_slice(b);
}

/// Calcula el hash FNV-1a 32-bit NBTX de un bloque con propiedades ordenadas alfabéticamente.
pub fn block_state_hash_nbtx_props(block_name: &str, props: &[NbtProp<'_>]) -> u32 {
    let mut sorted: Vec<NbtProp<'_>> = props.to_vec();
    sorted.sort_by(|a, b| a.name().cmp(b.name()));

    let mut nbt = Vec::with_capacity(64 + block_name.len() + sorted.len() * 24);
    nbt.push(0x0a); // Root TAG_Compound ""
    nbt.extend_from_slice(&0u16.to_le_bytes());

    // TAG_String "name"
    nbt.push(0x08);
    push_nbt_str(&mut nbt, "name");
    push_nbt_str(&mut nbt, block_name);

    // TAG_Compound "states"
    nbt.push(0x0a);
    push_nbt_str(&mut nbt, "states");
    for prop in sorted {
        match prop {
            NbtProp::Byte(k, v) => {
                nbt.push(0x01);
                push_nbt_str(&mut nbt, k);
                nbt.push(v);
            }
            NbtProp::Int(k, v) => {
                nbt.push(0x03);
                push_nbt_str(&mut nbt, k);
                nbt.extend_from_slice(&v.to_le_bytes());
            }
            NbtProp::Str(k, v) => {
                nbt.push(0x08);
                push_nbt_str(&mut nbt, k);
                push_nbt_str(&mut nbt, v);
            }
        }
    }
    nbt.push(0x00); // End "states"
    nbt.push(0x00); // End root
    fnv1a_32(&nbt)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TorchFacing {
    Top,
    North,
    South,
    East,
    West,
}

impl TorchFacing {
    pub fn as_str(self) -> &'static str {
        match self {
            TorchFacing::Top => "top",
            TorchFacing::North => "north",
            TorchFacing::South => "south",
            TorchFacing::East => "east",
            TorchFacing::West => "west",
        }
    }

    pub fn attached_offset(self) -> (i32, i32, i32) {
        match self {
            TorchFacing::Top => (0, -1, 0),
            TorchFacing::North => (0, 0, 1),
            TorchFacing::South => (0, 0, -1),
            TorchFacing::East => (-1, 0, 0),
            TorchFacing::West => (1, 0, 0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedstoneBlockKind {
    Wire {
        signal: u8,
    },
    Lever {
        open: bool,
    },
    Button {
        wooden: bool,
        pressed: bool,
        facing: u8,
    },
    PressurePlate {
        wooden: bool,
        signal: u8,
    },
    Torch {
        lit: bool,
        facing: TorchFacing,
    },
    Lamp {
        lit: bool,
    },
    RedstoneBlock,
    Door {
        iron: bool,
        open: bool,
        direction: u8,
        upper: bool,
    },
    Trapdoor {
        iron: bool,
        open: bool,
        direction: u8,
        upside_down: bool,
    },
    Repeater {
        powered: bool,
        direction: u8,
        delay: u8,
    },
    Comparator {
        powered: bool,
        direction: u8,
        subtract: bool,
        lit: bool,
    },
    Piston {
        sticky: bool,
        facing: u8,
    },
    PistonArm {
        sticky: bool,
        facing: u8,
    },
    Observer {
        facing: u8,
        powered: bool,
    },
}

impl RedstoneBlockKind {
    pub fn runtime_id(self) -> u32 {
        match self {
            RedstoneBlockKind::Wire { signal } => block_state_hash_nbtx_props(
                "minecraft:redstone_wire",
                &[NbtProp::Int("redstone_signal", (signal.min(15)) as i32)],
            ),
            RedstoneBlockKind::Lever { open } => block_state_hash_nbtx_props(
                "minecraft:lever",
                &[
                    NbtProp::Str("lever_direction", "up_east_west"),
                    NbtProp::Byte("open_bit", u8::from(open)),
                ],
            ),
            RedstoneBlockKind::Button {
                wooden,
                pressed,
                facing,
            } => block_state_hash_nbtx_props(
                if wooden {
                    "minecraft:wooden_button"
                } else {
                    "minecraft:stone_button"
                },
                &[
                    NbtProp::Byte("button_pressed_bit", u8::from(pressed)),
                    NbtProp::Int("facing_direction", (facing % 6) as i32),
                ],
            ),
            RedstoneBlockKind::PressurePlate { wooden, signal } => block_state_hash_nbtx_props(
                if wooden {
                    "minecraft:wooden_pressure_plate"
                } else {
                    "minecraft:stone_pressure_plate"
                },
                &[NbtProp::Int("redstone_signal", (signal.min(15)) as i32)],
            ),
            RedstoneBlockKind::Torch { lit, facing } => block_state_hash_nbtx_props(
                if lit {
                    "minecraft:redstone_torch"
                } else {
                    "minecraft:unlit_redstone_torch"
                },
                &[NbtProp::Str("torch_facing_direction", facing.as_str())],
            ),
            RedstoneBlockKind::Lamp { lit } => block_state_hash_nbtx_props(
                if lit {
                    "minecraft:lit_redstone_lamp"
                } else {
                    "minecraft:redstone_lamp"
                },
                &[],
            ),
            RedstoneBlockKind::RedstoneBlock => {
                block_state_hash_nbtx_props("minecraft:redstone_block", &[])
            }
            RedstoneBlockKind::Door {
                iron,
                open,
                direction,
                upper,
            } => block_state_hash_nbtx_props(
                if iron {
                    "minecraft:iron_door"
                } else {
                    "minecraft:oak_door"
                },
                &[
                    NbtProp::Int("direction", (direction % 4) as i32),
                    NbtProp::Byte("open_bit", u8::from(open)),
                    NbtProp::Byte("upper_block_bit", u8::from(upper)),
                ],
            ),
            RedstoneBlockKind::Trapdoor {
                iron,
                open,
                direction,
                upside_down,
            } => block_state_hash_nbtx_props(
                if iron {
                    "minecraft:iron_trapdoor"
                } else {
                    "minecraft:oak_trapdoor"
                },
                &[
                    NbtProp::Int("direction", (direction % 4) as i32),
                    NbtProp::Byte("open_bit", u8::from(open)),
                    NbtProp::Byte("upside_down_bit", u8::from(upside_down)),
                ],
            ),
            RedstoneBlockKind::Repeater {
                powered,
                direction,
                delay,
            } => block_state_hash_nbtx_props(
                if powered {
                    "minecraft:powered_repeater"
                } else {
                    "minecraft:unpowered_repeater"
                },
                &[
                    NbtProp::Int("direction", (direction % 4) as i32),
                    NbtProp::Int("repeater_delay", (delay.min(3)) as i32),
                ],
            ),
            RedstoneBlockKind::Comparator {
                powered,
                direction,
                subtract,
                lit,
            } => block_state_hash_nbtx_props(
                if powered {
                    "minecraft:powered_comparator"
                } else {
                    "minecraft:unpowered_comparator"
                },
                &[
                    NbtProp::Int("direction", (direction % 4) as i32),
                    NbtProp::Byte("output_lit_bit", u8::from(lit)),
                    NbtProp::Byte("output_subtract_bit", u8::from(subtract)),
                ],
            ),
            RedstoneBlockKind::Piston { sticky, facing } => block_state_hash_nbtx_props(
                if sticky {
                    "minecraft:sticky_piston"
                } else {
                    "minecraft:piston"
                },
                &[NbtProp::Int("facing_direction", (facing % 6) as i32)],
            ),
            RedstoneBlockKind::PistonArm { sticky, facing } => block_state_hash_nbtx_props(
                if sticky {
                    "minecraft:sticky_piston_arm_collision"
                } else {
                    "minecraft:piston_arm_collision"
                },
                &[NbtProp::Int("facing_direction", (facing % 6) as i32)],
            ),
            RedstoneBlockKind::Observer { facing, powered } => block_state_hash_nbtx_props(
                "minecraft:observer",
                &[
                    NbtProp::Int("facing_direction", (facing % 6) as i32),
                    NbtProp::Byte("powered_bit", u8::from(powered)),
                ],
            ),
        }
    }
}

pub struct RedstoneRegistry {
    by_id: HashMap<u32, RedstoneBlockKind>,
    bedrock_id: u32,
}

impl Default for RedstoneRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl RedstoneRegistry {
    pub fn new() -> Self {
        let mut by_id = HashMap::with_capacity(256);
        let mut register = |kind: RedstoneBlockKind| {
            by_id.insert(kind.runtime_id(), kind);
        };

        for s in 0..=15u8 {
            register(RedstoneBlockKind::Wire { signal: s });
        }
        for open in [false, true] {
            register(RedstoneBlockKind::Lever { open });
        }
        for wooden in [false, true] {
            for pressed in [false, true] {
                for facing in 0..6u8 {
                    register(RedstoneBlockKind::Button {
                        wooden,
                        pressed,
                        facing,
                    });
                }
            }
            for signal in [0u8, 15u8] {
                register(RedstoneBlockKind::PressurePlate { wooden, signal });
            }
        }
        for lit in [false, true] {
            for facing in [
                TorchFacing::Top,
                TorchFacing::North,
                TorchFacing::South,
                TorchFacing::East,
                TorchFacing::West,
            ] {
                register(RedstoneBlockKind::Torch { lit, facing });
            }
            register(RedstoneBlockKind::Lamp { lit });
        }
        register(RedstoneBlockKind::RedstoneBlock);

        for iron in [false, true] {
            for open in [false, true] {
                for dir in 0..4u8 {
                    for upper in [false, true] {
                        register(RedstoneBlockKind::Door {
                            iron,
                            open,
                            direction: dir,
                            upper,
                        });
                    }
                    for upside_down in [false, true] {
                        register(RedstoneBlockKind::Trapdoor {
                            iron,
                            open,
                            direction: dir,
                            upside_down,
                        });
                    }
                }
            }
        }
        for powered in [false, true] {
            for dir in 0..4u8 {
                for delay in 0..4u8 {
                    register(RedstoneBlockKind::Repeater {
                        powered,
                        direction: dir,
                        delay,
                    });
                }
                for subtract in [false, true] {
                    for lit in [false, true] {
                        register(RedstoneBlockKind::Comparator {
                            powered,
                            direction: dir,
                            subtract,
                            lit,
                        });
                    }
                }
            }
        }
        for sticky in [false, true] {
            for facing in 0..6u8 {
                register(RedstoneBlockKind::Piston { sticky, facing });
                register(RedstoneBlockKind::PistonArm { sticky, facing });
            }
        }
        for facing in 0..6u8 {
            for powered in [false, true] {
                register(RedstoneBlockKind::Observer { facing, powered });
            }
        }

        Self {
            by_id,
            bedrock_id: block_state_hash_nbtx_props("minecraft:bedrock", &[]),
        }
    }

    pub fn lookup(&self, runtime_id: u32) -> Option<RedstoneBlockKind> {
        self.by_id.get(&runtime_id).copied()
    }
}

#[derive(Debug, Clone)]
pub enum RedstoneUpdate {
    SetBlock {
        x: i32,
        y: i32,
        z: i32,
        runtime_id: u32,
    },
    BlockEvent {
        x: i32,
        y: i32,
        z: i32,
        event_type: i32,
        event_data: i32,
    },
    PistonBlockActorData {
        x: i32,
        y: i32,
        z: i32,
        sticky: bool,
        state: u8,
        progress: f32,
    },
    MoveBlockEntity {
        from: (i32, i32, i32),
        to: (i32, i32, i32),
        applied: bool,
    },
}

const NEIGHBORS_6: [(i32, i32, i32); 6] = [
    (1, 0, 0),
    (-1, 0, 0),
    (0, 1, 0),
    (0, -1, 0),
    (0, 0, 1),
    (0, 0, -1),
];

const HORIZ_4: [(i32, i32, i32); 4] = [
    (0, 0, 1),  // 0: South (+Z)
    (-1, 0, 0), // 1: West (-X)
    (0, 0, -1), // 2: North (-Z)
    (1, 0, 0),  // 3: East (+X)
];

fn facing6_offset(facing: u8) -> (i32, i32, i32) {
    match facing % 6 {
        0 => (0, -1, 0), // Down
        1 => (0, 1, 0),  // Up
        2 => (0, 0, -1), // North
        3 => (0, 0, 1),  // South
        4 => (-1, 0, 0), // West
        _ => (1, 0, 0),  // East
    }
}

fn dir4_back_offset(dir: u8) -> (i32, i32, i32) {
    let (dx, dy, dz) = HORIZ_4[(dir % 4) as usize];
    (-dx, dy, -dz)
}

fn dir4_front_offset(dir: u8) -> (i32, i32, i32) {
    HORIZ_4[(dir % 4) as usize]
}

fn dir4_side_offsets(dir: u8) -> [(i32, i32, i32); 2] {
    match dir % 4 {
        0 | 2 => [(-1, 0, 0), (1, 0, 0)],
        _ => [(0, 0, -1), (0, 0, 1)],
    }
}

type BlockPos = (i32, i32, i32);
pub type DimPos = (i32, i32, i32, i32);
type ScheduledTick = (u64, BlockPos);

pub const PISTON_PUSH_LIMIT: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RedstoneParity {
    #[default]
    BedrockVanilla,
    JavaTechnical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HopperState {
    pub cooldown_ticks: u8,
    pub last_transfer_tick: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DispenserState {
    pub is_dispenser: bool,
    pub was_powered: bool,
    pub facing: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CrafterState {
    pub slots_occupied: [bool; 9],
    pub disabled_slots: [bool; 9],
    pub was_powered: bool,
}

impl CrafterState {
    pub fn comparator_signal(&self) -> u8 {
        let count = (0..9)
            .filter(|&i| self.slots_occupied[i] || self.disabled_slots[i])
            .count();
        count.min(9) as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CopperBulbState {
    pub lit: bool,
    pub was_powered: bool,
}

impl CopperBulbState {
    /// T-Flip-Flop: solo cambia `lit` en flanco ascendente (`!was_powered && powered`).
    pub fn on_power_change(&mut self, powered: bool) -> bool {
        let rising = !self.was_powered && powered;
        self.was_powered = powered;
        if rising {
            self.lit = !self.lit;
            true
        } else {
            false
        }
    }

    pub fn comparator_signal(&self) -> u8 {
        if self.lit {
            15
        } else {
            0
        }
    }
}

#[inline]
pub fn facing_delta(facing: u8) -> (i32, i32, i32) {
    facing6_offset(facing)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockConductivity {
    Transparent,
    Conductive,
    Immovable,
}

pub fn block_conductivity(
    world: &ChunkStore,
    registry: &RedstoneRegistry,
    pos: BlockPos,
) -> BlockConductivity {
    let id = world.get_block(pos.0, pos.1, pos.2);
    if id == 0 || id == world.air_id() {
        return BlockConductivity::Transparent;
    }
    if id == registry.bedrock_id
        || id == block_state_hash_nbtx_props("minecraft:obsidian", &[])
        || id == block_state_hash_nbtx_props("minecraft:crying_obsidian", &[])
        || id == block_state_hash_nbtx_props("minecraft:barrier", &[])
        || id == block_state_hash_nbtx_props("minecraft:end_portal_frame", &[])
    {
        return BlockConductivity::Immovable;
    }
    if registry.lookup(id).is_some()
        || id == block_state_hash_nbtx_props("minecraft:glass", &[])
        || id == block_state_hash_nbtx_props("minecraft:slime", &[])
        || id == block_state_hash_nbtx_props("minecraft:honey_block", &[])
    {
        return BlockConductivity::Transparent;
    }
    BlockConductivity::Conductive
}

/// Rastreador de burnout (8 cambios en 60 ticks).
#[derive(Debug, Default)]
pub struct BurnoutTracker {
    history: HashMap<BlockPos, std::collections::VecDeque<u64>>,
    burned_until: HashMap<BlockPos, u64>,
}

impl BurnoutTracker {
    pub fn record_toggle(&mut self, pos: BlockPos, tick: u64) -> bool {
        if let Some(&until) = self.burned_until.get(&pos) {
            if tick < until {
                return true;
            }
            self.burned_until.remove(&pos);
        }
        let q = self.history.entry(pos).or_default();
        while let Some(&front) = q.front() {
            if tick.saturating_sub(front) > 60 {
                q.pop_front();
            } else {
                break;
            }
        }
        q.push_back(tick);
        if q.len() >= 8 {
            self.burned_until.insert(pos, tick.saturating_add(60));
            true
        } else {
            false
        }
    }

    pub fn is_burned_out(&self, pos: BlockPos, tick: u64) -> bool {
        self.burned_until
            .get(&pos)
            .map(|&until| tick < until)
            .unwrap_or(false)
    }

    pub fn remove(&mut self, pos: BlockPos) {
        self.history.remove(&pos);
        self.burned_until.remove(&pos);
    }
}

fn is_movable_block_entity(id: u32) -> bool {
    id == block_state_hash_nbtx_props("minecraft:chest", &[])
        || id == block_state_hash_nbtx_props("minecraft:furnace", &[])
        || id == block_state_hash_nbtx_props("minecraft:lit_furnace", &[])
        || id == block_state_hash_nbtx_props("minecraft:hopper", &[])
        || id == block_state_hash_nbtx_props("minecraft:dispenser", &[])
        || id == block_state_hash_nbtx_props("minecraft:dropper", &[])
        || id == block_state_hash_nbtx_props("minecraft:barrel", &[])
        || id == block_state_hash_nbtx_props("minecraft:crafter", &[])
}

/// Resuelve empuje de pistón con Slime/Honey sin adherirse entre sí, límite 12, inamovibles y Movable Block Entities.
pub fn resolve_piston_push(
    world: &ChunkStore,
    registry: &RedstoneRegistry,
    piston_pos: BlockPos,
    facing: u8,
    parity: RedstoneParity,
) -> Option<Vec<BlockPos>> {
    let (fx, fy, fz) = facing_delta(facing);
    let start = (piston_pos.0 + fx, piston_pos.1 + fy, piston_pos.2 + fz);
    let start_id = world.get_block(start.0, start.1, start.2);
    if start_id == 0 || start_id == world.air_id() {
        return Some(Vec::new());
    }

    let slime_id = block_state_hash_nbtx_props("minecraft:slime", &[]);
    let honey_id = block_state_hash_nbtx_props("minecraft:honey_block", &[]);

    let mut visited = HashSet::new();
    let mut order = Vec::new();
    let mut queue = std::collections::VecDeque::new();
    visited.insert(start);
    queue.push_back(start);

    while let Some(cur) = queue.pop_front() {
        let id = world.get_block(cur.0, cur.1, cur.2);
        if id == 0 || id == world.air_id() {
            continue;
        }
        if matches!(
            block_conductivity(world, registry, cur),
            BlockConductivity::Immovable
        ) || matches!(
            registry.lookup(id),
            Some(RedstoneBlockKind::PistonArm { .. })
        ) {
            return None;
        }
        if parity == RedstoneParity::JavaTechnical && is_movable_block_entity(id) {
            return None;
        }
        order.push(cur);
        if order.len() > PISTON_PUSH_LIMIT {
            return None;
        }

        // Bloque frente al bloque actual en dirección del empuje
        let ahead = (cur.0 + fx, cur.1 + fy, cur.2 + fz);
        let ahead_id = world.get_block(ahead.0, ahead.1, ahead.2);
        if ahead_id != 0 && ahead_id != world.air_id() && visited.insert(ahead) {
            queue.push_back(ahead);
        }

        // Adherencia Slime / Honey (no se adhieren entre sí)
        if id == slime_id || id == honey_id {
            for (dx, dy, dz) in NEIGHBORS_6 {
                let nb = (cur.0 + dx, cur.1 + dy, cur.2 + dz);
                if nb == piston_pos {
                    continue;
                }
                let nb_id = world.get_block(nb.0, nb.1, nb.2);
                if nb_id == 0 || nb_id == world.air_id() {
                    continue;
                }
                if (id == slime_id && nb_id == honey_id) || (id == honey_id && nb_id == slime_id) {
                    continue;
                }
                if visited.insert(nb) {
                    queue.push_back(nb);
                }
            }
        }
    }

    Some(order)
}

pub struct RedstoneEngine {
    pub registry: RedstoneRegistry,
    pub current_tick: u64,
    pub parity: RedstoneParity,
    tick_heap: BinaryHeap<Reverse<ScheduledTick>>,
    scheduled_set: HashSet<ScheduledTick>,
    comparator_mem: HashMap<BlockPos, u8>,
    hoppers: HashSet<BlockPos>,
    dispensers: HashMap<BlockPos, (bool, bool)>,
    piston_extended_at: HashMap<BlockPos, u64>,
    pub crafters: HashMap<DimPos, CrafterState>,
    pub copper_bulbs: HashMap<DimPos, CopperBulbState>,
    pub burnout: BurnoutTracker,
}

impl Default for RedstoneEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl RedstoneEngine {
    pub fn new() -> Self {
        Self {
            registry: RedstoneRegistry::new(),
            current_tick: 0,
            parity: RedstoneParity::BedrockVanilla,
            tick_heap: BinaryHeap::new(),
            scheduled_set: HashSet::new(),
            comparator_mem: HashMap::new(),
            hoppers: HashSet::new(),
            dispensers: HashMap::new(),
            piston_extended_at: HashMap::new(),
            crafters: HashMap::new(),
            copper_bulbs: HashMap::new(),
            burnout: BurnoutTracker::default(),
        }
    }

    pub fn set_parity(&mut self, parity: RedstoneParity) {
        self.parity = parity;
    }

    pub fn on_block_removed(&mut self, dpos: DimPos) {
        let pos = (dpos.1, dpos.2, dpos.3);
        self.hoppers.remove(&pos);
        self.dispensers.remove(&pos);
        self.comparator_mem.remove(&pos);
        self.piston_extended_at.remove(&pos);
        self.burnout.remove(pos);
        self.crafters.remove(&dpos);
        self.copper_bulbs.remove(&dpos);
    }

    pub fn notify_comparators_around(&mut self, world: &ChunkStore, dpos: DimPos) {
        let pos = (dpos.1, dpos.2, dpos.3);
        for (dx, dy, dz) in NEIGHBORS_6 {
            let np = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
            if matches!(
                self.registry.lookup(world.get_block(np.0, np.1, np.2)),
                Some(RedstoneBlockKind::Comparator { .. })
            ) {
                self.schedule_tick(np, 1);
            }
        }
    }

    pub fn register_hopper(&mut self, pos: BlockPos) {
        self.hoppers.insert(pos);
    }

    pub fn register_dispenser(&mut self, pos: BlockPos, is_dispenser: bool) {
        self.dispensers.entry(pos).or_insert((is_dispenser, false));
    }

    fn migrate_block_metadata(&mut self, from: BlockPos, to: BlockPos) {
        if self.hoppers.remove(&from) {
            self.hoppers.insert(to);
        }
        if let Some(d) = self.dispensers.remove(&from) {
            self.dispensers.insert(to, d);
        }
        if let Some(cm) = self.comparator_mem.remove(&from) {
            self.comparator_mem.insert(to, cm);
        }
        let crafter_keys: Vec<DimPos> = self
            .crafters
            .keys()
            .copied()
            .filter(|k| (k.1, k.2, k.3) == from)
            .collect();
        for k in crafter_keys {
            if let Some(c) = self.crafters.remove(&k) {
                self.crafters.insert((k.0, to.0, to.1, to.2), c);
            }
        }
        let bulb_keys: Vec<DimPos> = self
            .copper_bulbs
            .keys()
            .copied()
            .filter(|k| (k.1, k.2, k.3) == from)
            .collect();
        for k in bulb_keys {
            if let Some(b) = self.copper_bulbs.remove(&k) {
                self.copper_bulbs.insert((k.0, to.0, to.1, to.2), b);
            }
        }
    }

    pub fn schedule_tick(&mut self, pos: (i32, i32, i32), delay_ticks: u64) {
        const MAX_REDSTONE_TICKS: usize = 8192;
        let target = self.current_tick.saturating_add(delay_ticks.max(1));
        if self.tick_heap.len() < MAX_REDSTONE_TICKS && self.scheduled_set.insert((target, pos)) {
            self.tick_heap.push(Reverse((target, pos)));
        }
    }

    fn set_world_block(
        &self,
        world: &mut ChunkStore,
        pos: (i32, i32, i32),
        runtime_id: u32,
        updates: &mut Vec<RedstoneUpdate>,
    ) -> bool {
        if world.get_block(pos.0, pos.1, pos.2) == runtime_id {
            return false;
        }
        world.set_block(pos.0, pos.1, pos.2, runtime_id);
        updates.push(RedstoneUpdate::SetBlock {
            x: pos.0,
            y: pos.1,
            z: pos.2,
            runtime_id,
        });
        true
    }

    fn is_opaque_conductive(&self, world: &ChunkStore, pos: (i32, i32, i32)) -> bool {
        let id = world.get_block(pos.0, pos.1, pos.2);
        if id == 0 || id == world.air_id() {
            return false;
        }
        !matches!(
            self.registry.lookup(id),
            Some(
                RedstoneBlockKind::Wire { .. }
                    | RedstoneBlockKind::Lever { .. }
                    | RedstoneBlockKind::Button { .. }
                    | RedstoneBlockKind::PressurePlate { .. }
                    | RedstoneBlockKind::Torch { .. }
                    | RedstoneBlockKind::Door { .. }
                    | RedstoneBlockKind::Trapdoor { .. }
                    | RedstoneBlockKind::Repeater { .. }
                    | RedstoneBlockKind::Comparator { .. }
                    | RedstoneBlockKind::PistonArm { .. }
            )
        )
    }

    /// Energía fuerte emitida directamente por componentes hacia `pos`.
    fn direct_strong_power_at(&self, world: &ChunkStore, pos: (i32, i32, i32)) -> u8 {
        let mut max_p = 0u8;
        if let Some(kind) = self.registry.lookup(world.get_block(pos.0, pos.1, pos.2)) {
            match kind {
                RedstoneBlockKind::Lever { open: true }
                | RedstoneBlockKind::Button { pressed: true, .. } => return 15,
                RedstoneBlockKind::PressurePlate { signal, .. } if signal > 0 => return signal,
                _ => {}
            }
        }
        for (dx, dy, dz) in NEIGHBORS_6 {
            let np = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
            if let Some(kind) = self.registry.lookup(world.get_block(np.0, np.1, np.2)) {
                match kind {
                    RedstoneBlockKind::Torch { lit: true, .. } if (dx, dy, dz) == (0, -1, 0) => {
                        max_p = max_p.max(15);
                    }
                    RedstoneBlockKind::Lever { open: true }
                    | RedstoneBlockKind::Button { pressed: true, .. } => {
                        max_p = max_p.max(15);
                    }
                    RedstoneBlockKind::PressurePlate { signal, .. } if dy == 1 && signal > 0 => {
                        max_p = max_p.max(signal);
                    }
                    RedstoneBlockKind::Repeater {
                        powered: true,
                        direction,
                        ..
                    } => {
                        let f = dir4_front_offset(direction);
                        if (np.0 + f.0, np.1 + f.1, np.2 + f.2) == pos {
                            max_p = max_p.max(15);
                        }
                    }
                    RedstoneBlockKind::Comparator {
                        powered: true,
                        direction,
                        ..
                    } => {
                        let f = dir4_front_offset(direction);
                        if (np.0 + f.0, np.1 + f.1, np.2 + f.2) == pos {
                            let val = self.comparator_mem.get(&np).copied().unwrap_or(15);
                            max_p = max_p.max(val);
                        }
                    }
                    RedstoneBlockKind::Observer {
                        facing,
                        powered: true,
                    } => {
                        let b = facing6_offset(facing);
                        // Observer emite señal por la cara trasera (-facing)
                        if (np.0 - b.0, np.1 - b.1, np.2 - b.2) == pos {
                            max_p = max_p.max(15);
                        }
                    }
                    _ => {}
                }
            }
        }
        max_p
    }

    /// Energía total (fuerte + débil) que llega a un bloque o componente en `pos`.
    pub fn power_at(&self, world: &ChunkStore, pos: (i32, i32, i32)) -> u8 {
        match self.registry.lookup(world.get_block(pos.0, pos.1, pos.2)) {
            Some(RedstoneBlockKind::RedstoneBlock) => return 15,
            Some(RedstoneBlockKind::Wire { signal }) => return signal,
            _ => {}
        }
        let mut max_p = self.direct_strong_power_at(world, pos);
        for (dx, dy, dz) in NEIGHBORS_6 {
            let np = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
            let nid = world.get_block(np.0, np.1, np.2);
            if let Some(kind) = self.registry.lookup(nid) {
                match kind {
                    RedstoneBlockKind::RedstoneBlock => max_p = max_p.max(15),
                    RedstoneBlockKind::Wire { signal } if signal > 0 => {
                        max_p = max_p.max(signal);
                    }
                    RedstoneBlockKind::Torch { lit: true, facing } => {
                        let att = facing.attached_offset();
                        if (np.0 + att.0, np.1 + att.1, np.2 + att.2) != pos {
                            max_p = max_p.max(15);
                        }
                    }
                    RedstoneBlockKind::Lever { open: true }
                    | RedstoneBlockKind::Button { pressed: true, .. } => max_p = max_p.max(15),
                    RedstoneBlockKind::PressurePlate { signal, .. } if signal > 0 => {
                        max_p = max_p.max(signal);
                    }
                    RedstoneBlockKind::Repeater {
                        powered: true,
                        direction,
                        ..
                    } => {
                        let f = dir4_front_offset(direction);
                        if (np.0 + f.0, np.1 + f.1, np.2 + f.2) == pos {
                            max_p = max_p.max(15);
                        }
                    }
                    RedstoneBlockKind::Comparator {
                        powered: true,
                        direction,
                        ..
                    } => {
                        let f = dir4_front_offset(direction);
                        if (np.0 + f.0, np.1 + f.1, np.2 + f.2) == pos {
                            max_p = max_p.max(self.comparator_mem.get(&np).copied().unwrap_or(15));
                        }
                    }
                    RedstoneBlockKind::Observer {
                        facing,
                        powered: true,
                    } => {
                        let b = facing6_offset(facing);
                        if (np.0 - b.0, np.1 - b.1, np.2 - b.2) == pos {
                            max_p = max_p.max(15);
                        }
                    }
                    _ => {}
                }
            } else if self.is_opaque_conductive(world, np) {
                // Un bloque sólido con strong power transfiere energía débil a sus adyacentes.
                max_p = max_p.max(self.direct_strong_power_at(world, np));
            }
        }
        max_p
    }

    fn is_repeater_locked(&self, world: &ChunkStore, pos: (i32, i32, i32), dir: u8) -> bool {
        for side in dir4_side_offsets(dir) {
            let sp = (pos.0 + side.0, pos.1 + side.1, pos.2 + side.2);
            if let Some(
                RedstoneBlockKind::Repeater {
                    powered: true,
                    direction,
                    ..
                }
                | RedstoneBlockKind::Comparator {
                    powered: true,
                    direction,
                    ..
                },
            ) = self.registry.lookup(world.get_block(sp.0, sp.1, sp.2))
            {
                let f = dir4_front_offset(direction);
                if (sp.0 + f.0, sp.1 + f.1, sp.2 + f.2) == pos {
                    return true;
                }
            }
        }
        false
    }

    fn wire_seed_power(&self, world: &ChunkStore, pos: (i32, i32, i32)) -> u8 {
        let mut max_p = self.direct_strong_power_at(world, pos);
        for (dx, dy, dz) in NEIGHBORS_6 {
            let np = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
            let nid = world.get_block(np.0, np.1, np.2);
            if let Some(kind) = self.registry.lookup(nid) {
                match kind {
                    RedstoneBlockKind::RedstoneBlock => max_p = max_p.max(15),
                    RedstoneBlockKind::Torch { lit: true, facing } => {
                        let att = facing.attached_offset();
                        if (np.0 + att.0, np.1 + att.1, np.2 + att.2) != pos {
                            max_p = max_p.max(15);
                        }
                    }
                    RedstoneBlockKind::Lever { open: true }
                    | RedstoneBlockKind::Button { pressed: true, .. } => max_p = max_p.max(15),
                    RedstoneBlockKind::PressurePlate { signal, .. } if signal > 0 => {
                        max_p = max_p.max(signal);
                    }
                    RedstoneBlockKind::Repeater {
                        powered: true,
                        direction,
                        ..
                    } => {
                        let f = dir4_front_offset(direction);
                        if (np.0 + f.0, np.1 + f.1, np.2 + f.2) == pos {
                            max_p = max_p.max(15);
                        }
                    }
                    RedstoneBlockKind::Comparator {
                        powered: true,
                        direction,
                        ..
                    } => {
                        let f = dir4_front_offset(direction);
                        if (np.0 + f.0, np.1 + f.1, np.2 + f.2) == pos {
                            max_p = max_p.max(self.comparator_mem.get(&np).copied().unwrap_or(15));
                        }
                    }
                    RedstoneBlockKind::Observer {
                        facing,
                        powered: true,
                    } => {
                        let b = facing6_offset(facing);
                        if (np.0 - b.0, np.1 - b.1, np.2 - b.2) == pos {
                            max_p = max_p.max(15);
                        }
                    }
                    _ => {}
                }
            } else if self.is_opaque_conductive(world, np) {
                max_p = max_p.max(self.direct_strong_power_at(world, np));
            }
        }
        max_p
    }

    fn propagate_wires_around(
        &self,
        world: &mut ChunkStore,
        seeds: &[(i32, i32, i32)],
        updates: &mut Vec<RedstoneUpdate>,
    ) -> HashSet<(i32, i32, i32)> {
        // 1. Recolectar componente conexa de cables en un radio seguro (máx 512 cables).
        let mut wire_nodes: HashSet<(i32, i32, i32)> = HashSet::new();
        let mut q_find = VecDeque::new();
        for &s in seeds {
            for (dx, dy, dz) in NEIGHBORS_6 {
                let np = (s.0 + dx, s.1 + dy, s.2 + dz);
                if matches!(
                    self.registry.lookup(world.get_block(np.0, np.1, np.2)),
                    Some(RedstoneBlockKind::Wire { .. })
                ) && wire_nodes.insert(np)
                {
                    q_find.push_back(np);
                }
            }
            if matches!(
                self.registry.lookup(world.get_block(s.0, s.1, s.2)),
                Some(RedstoneBlockKind::Wire { .. })
            ) && wire_nodes.insert(s)
            {
                q_find.push_back(s);
            }
        }

        while let Some(p) = q_find.pop_front() {
            if wire_nodes.len() >= 512 {
                break;
            }
            for (hx, _, hz) in HORIZ_4 {
                for dy in [-1i32, 0, 1] {
                    let np = (p.0 + hx, p.1 + dy, p.2 + hz);
                    if matches!(
                        self.registry.lookup(world.get_block(np.0, np.1, np.2)),
                        Some(RedstoneBlockKind::Wire { .. })
                    ) && wire_nodes.insert(np)
                    {
                        q_find.push_back(np);
                    }
                }
            }
        }

        if wire_nodes.is_empty() {
            return HashSet::new();
        }

        // 2. BFS de propagación 0..15 desde las fuentes adyacentes a la componente.
        let mut best: HashMap<(i32, i32, i32), u8> = HashMap::with_capacity(wire_nodes.len());
        let mut bfs = VecDeque::new();
        for &wp in &wire_nodes {
            let seed_p = self.wire_seed_power(world, wp);
            best.insert(wp, seed_p);
            if seed_p > 1 {
                bfs.push_back((wp, seed_p));
            }
        }

        while let Some((p, sig)) = bfs.pop_front() {
            if sig <= 1 {
                continue;
            }
            let next_sig = sig - 1;
            for (hx, _, hz) in HORIZ_4 {
                for dy in [-1i32, 0, 1] {
                    let np = (p.0 + hx, p.1 + dy, p.2 + hz);
                    if !wire_nodes.contains(&np) {
                        continue;
                    }
                    let cur = best.get(&np).copied().unwrap_or(0);
                    if next_sig > cur {
                        best.insert(np, next_sig);
                        bfs.push_back((np, next_sig));
                    }
                }
            }
        }

        let mut affected_neighbors = HashSet::new();
        for (wp, sig) in best {
            let new_id = RedstoneBlockKind::Wire { signal: sig }.runtime_id();
            if self.set_world_block(world, wp, new_id, updates) {
                for (dx, dy, dz) in NEIGHBORS_6 {
                    affected_neighbors.insert((wp.0 + dx, wp.1 + dy, wp.2 + dz));
                }
            }
        }
        affected_neighbors
    }

    /// Recalcula componentes inmediatos o programa sus ticks en `pos`.
    fn evaluate_position(
        &mut self,
        world: &mut ChunkStore,
        pos: (i32, i32, i32),
        updates: &mut Vec<RedstoneUpdate>,
    ) {
        let Some(kind) = self.registry.lookup(world.get_block(pos.0, pos.1, pos.2)) else {
            return;
        };
        match kind {
            RedstoneBlockKind::Lamp { lit } => {
                let should_lit = self.power_at(world, pos) > 0;
                if should_lit != lit {
                    self.set_world_block(
                        world,
                        pos,
                        RedstoneBlockKind::Lamp { lit: should_lit }.runtime_id(),
                        updates,
                    );
                }
            }
            RedstoneBlockKind::Door {
                iron,
                open,
                direction,
                upper,
            } => {
                let p_low = self.power_at(world, pos);
                let p_other = self.power_at(
                    world,
                    (pos.0, if upper { pos.1 - 1 } else { pos.1 + 1 }, pos.2),
                );
                let should_open = p_low.max(p_other) > 0;
                if should_open != open {
                    self.set_world_block(
                        world,
                        pos,
                        RedstoneBlockKind::Door {
                            iron,
                            open: should_open,
                            direction,
                            upper,
                        }
                        .runtime_id(),
                        updates,
                    );
                }
            }
            RedstoneBlockKind::Trapdoor {
                iron,
                open,
                direction,
                upside_down,
            } => {
                let should_open = self.power_at(world, pos) > 0;
                if should_open != open {
                    self.set_world_block(
                        world,
                        pos,
                        RedstoneBlockKind::Trapdoor {
                            iron,
                            open: should_open,
                            direction,
                            upside_down,
                        }
                        .runtime_id(),
                        updates,
                    );
                }
            }
            RedstoneBlockKind::Torch { lit, facing } => {
                let att = facing.attached_offset();
                let att_pos = (pos.0 + att.0, pos.1 + att.1, pos.2 + att.2);
                let should_lit = self.power_at(world, att_pos) == 0;
                if should_lit != lit {
                    self.schedule_tick(pos, 2);
                }
            }
            RedstoneBlockKind::Repeater {
                powered,
                direction,
                delay,
            } => {
                if self.is_repeater_locked(world, pos, direction) {
                    return;
                }
                let back = dir4_back_offset(direction);
                let back_pos = (pos.0 + back.0, pos.1 + back.1, pos.2 + back.2);
                let should_power = self.power_at(world, back_pos) > 0;
                if should_power != powered {
                    let ticks = ((delay as u64) + 1) * 2;
                    self.schedule_tick(pos, ticks);
                }
            }
            RedstoneBlockKind::Comparator { direction, .. } => {
                let back = dir4_back_offset(direction);
                let back_p = self.power_at(world, (pos.0 + back.0, pos.1 + back.1, pos.2 + back.2));
                let sides = dir4_side_offsets(direction);
                let side_p = self
                    .power_at(
                        world,
                        (pos.0 + sides[0].0, pos.1 + sides[0].1, pos.2 + sides[0].2),
                    )
                    .max(self.power_at(
                        world,
                        (pos.0 + sides[1].0, pos.1 + sides[1].1, pos.2 + sides[1].2),
                    ));
                let _ = (back_p, side_p);
                self.schedule_tick(pos, 2);
            }
            RedstoneBlockKind::Piston { sticky, facing } => {
                let powered = self.is_piston_powered(world, pos, facing);
                let front = facing6_offset(facing);
                let fpos = (pos.0 + front.0, pos.1 + front.1, pos.2 + front.2);
                let extended = matches!(
                    self.registry
                        .lookup(world.get_block(fpos.0, fpos.1, fpos.2)),
                    Some(RedstoneBlockKind::PistonArm { .. })
                );
                if powered && !extended {
                    self.try_extend_piston(world, pos, sticky, facing, updates);
                } else if !powered && extended {
                    self.try_retract_piston(world, pos, sticky, facing, updates);
                }
            }
            _ => {}
        }
    }

    fn is_piston_powered(&self, world: &ChunkStore, pos: (i32, i32, i32), facing: u8) -> bool {
        let front = facing6_offset(facing);
        for (dx, dy, dz) in NEIGHBORS_6 {
            if (dx, dy, dz) == front {
                continue;
            }
            let np = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
            if self.power_at(world, np) > 0 {
                // Evitar auto-alimentación desde bloques sin fuente real: chequeamos wire/source directo.
                let nid = world.get_block(np.0, np.1, np.2);
                if self.registry.lookup(nid).is_some() || self.direct_strong_power_at(world, np) > 0
                {
                    return true;
                }
            }
        }
        false
    }

    fn try_extend_piston(
        &mut self,
        world: &mut ChunkStore,
        pos: (i32, i32, i32),
        sticky: bool,
        facing: u8,
        updates: &mut Vec<RedstoneUpdate>,
    ) {
        let Some(order) = resolve_piston_push(world, &self.registry, pos, facing, self.parity)
        else {
            return;
        };
        let (fx, fy, fz) = facing6_offset(facing);
        let moves: Vec<(BlockPos, BlockPos, u32)> = order
            .iter()
            .map(|&cp| {
                let id = world.get_block(cp.0, cp.1, cp.2);
                let dst = (cp.0 + fx, cp.1 + fy, cp.2 + fz);
                (cp, dst, id)
            })
            .collect();
        let dst_set: HashSet<BlockPos> = moves.iter().map(|&(_, dst, _)| dst).collect();
        let head_pos = (pos.0 + fx, pos.1 + fy, pos.2 + fz);

        let mut affected = Vec::with_capacity(moves.len() * 2 + 1);
        for &(cp, _, _) in &moves {
            if cp != head_pos && !dst_set.contains(&cp) {
                self.set_world_block(world, cp, world.air_id(), updates);
            }
        }
        for &(cp, dst, id) in moves.iter().rev() {
            self.set_world_block(world, dst, id, updates);
            affected.push(cp);
            affected.push(dst);
            if is_movable_block_entity(id) {
                self.migrate_block_metadata(cp, dst);
                updates.push(RedstoneUpdate::MoveBlockEntity {
                    from: cp,
                    to: dst,
                    applied: false,
                });
            }
        }
        self.set_world_block(
            world,
            head_pos,
            RedstoneBlockKind::PistonArm { sticky, facing }.runtime_id(),
            updates,
        );
        affected.push(head_pos);
        updates.push(RedstoneUpdate::BlockEvent {
            x: pos.0,
            y: pos.1,
            z: pos.2,
            event_type: 0,
            event_data: 1,
        });
        updates.push(RedstoneUpdate::PistonBlockActorData {
            x: pos.0,
            y: pos.1,
            z: pos.2,
            sticky,
            state: 1,
            progress: 0.0,
        });
        self.piston_extended_at.insert(pos, self.current_tick);
        self.schedule_tick(pos, 2);
        self.propagate_moved_blocks(world, pos, &affected, updates);
    }

    fn try_retract_piston(
        &mut self,
        world: &mut ChunkStore,
        pos: (i32, i32, i32),
        sticky: bool,
        facing: u8,
        updates: &mut Vec<RedstoneUpdate>,
    ) {
        let (fx, fy, fz) = facing6_offset(facing);
        let head_pos = (pos.0 + fx, pos.1 + fy, pos.2 + fz);
        self.set_world_block(world, head_pos, world.air_id(), updates);
        let mut affected = vec![head_pos];

        let one_tick_pulse = self
            .piston_extended_at
            .remove(&pos)
            .map(|t| self.current_tick.saturating_sub(t) == 1)
            .unwrap_or(false);
        if sticky && !one_tick_pulse {
            let pull_pos = (pos.0 + fx * 2, pos.1 + fy * 2, pos.2 + fz * 2);
            let pull_id = world.get_block(pull_pos.0, pull_pos.1, pull_pos.2);
            let immovable = matches!(
                block_conductivity(world, &self.registry, pull_pos),
                BlockConductivity::Immovable
            );
            let blocked_be =
                self.parity == RedstoneParity::JavaTechnical && is_movable_block_entity(pull_id);
            if pull_id != 0
                && pull_id != world.air_id()
                && !immovable
                && !blocked_be
                && !matches!(
                    self.registry.lookup(pull_id),
                    Some(RedstoneBlockKind::PistonArm { .. })
                )
            {
                self.set_world_block(world, head_pos, pull_id, updates);
                self.set_world_block(world, pull_pos, world.air_id(), updates);
                affected.push(pull_pos);
                if is_movable_block_entity(pull_id) {
                    self.migrate_block_metadata(pull_pos, head_pos);
                    updates.push(RedstoneUpdate::MoveBlockEntity {
                        from: pull_pos,
                        to: head_pos,
                        applied: false,
                    });
                }
            }
        }
        updates.push(RedstoneUpdate::BlockEvent {
            x: pos.0,
            y: pos.1,
            z: pos.2,
            event_type: 0,
            event_data: 0,
        });
        updates.push(RedstoneUpdate::PistonBlockActorData {
            x: pos.0,
            y: pos.1,
            z: pos.2,
            sticky,
            state: 3,
            progress: 1.0,
        });
        self.piston_extended_at.insert(pos, self.current_tick);
        self.schedule_tick(pos, 2);
        self.propagate_moved_blocks(world, pos, &affected, updates);
    }

    fn propagate_moved_blocks(
        &mut self,
        world: &mut ChunkStore,
        piston_pos: (i32, i32, i32),
        affected: &[(i32, i32, i32)],
        updates: &mut Vec<RedstoneUpdate>,
    ) {
        for &ap in affected {
            self.notify_observers_watching(world, ap);
        }
        let extra = self.propagate_wires_around(world, affected, updates);
        let mut to_eval: HashSet<(i32, i32, i32)> = affected.iter().copied().collect();
        for &ap in affected {
            for (dx, dy, dz) in NEIGHBORS_6 {
                to_eval.insert((ap.0 + dx, ap.1 + dy, ap.2 + dz));
            }
        }
        to_eval.extend(extra);
        to_eval.remove(&piston_pos);
        for ep in to_eval {
            self.evaluate_position(world, ep, updates);
        }
    }

    fn notify_observers_watching(&mut self, world: &ChunkStore, changed_pos: (i32, i32, i32)) {
        for (dx, dy, dz) in NEIGHBORS_6 {
            let np = (changed_pos.0 + dx, changed_pos.1 + dy, changed_pos.2 + dz);
            if let Some(RedstoneBlockKind::Observer {
                facing,
                powered: false,
            }) = self.registry.lookup(world.get_block(np.0, np.1, np.2))
            {
                let f = facing6_offset(facing);
                if (np.0 + f.0, np.1 + f.1, np.2 + f.2) == changed_pos {
                    self.schedule_tick(np, 2);
                }
            }
        }
    }

    /// Llamar en cada colocación/rotura de bloque para propagar redstone y notificar 6 vecinos.
    pub fn on_block_changed(
        &mut self,
        world: &mut ChunkStore,
        pos: (i32, i32, i32),
    ) -> Vec<RedstoneUpdate> {
        let mut updates = Vec::new();
        self.notify_observers_watching(world, pos);

        let mut seeds = vec![pos];
        for (dx, dy, dz) in NEIGHBORS_6 {
            seeds.push((pos.0 + dx, pos.1 + dy, pos.2 + dz));
        }

        let extra_neighbors = self.propagate_wires_around(world, &seeds, &mut updates);
        let mut to_eval: HashSet<(i32, i32, i32)> = seeds.iter().copied().collect();
        for s in seeds {
            if self.is_opaque_conductive(world, s) {
                for (dx, dy, dz) in NEIGHBORS_6 {
                    to_eval.insert((s.0 + dx, s.1 + dy, s.2 + dz));
                }
            }
        }
        to_eval.extend(extra_neighbors);
        for p in to_eval {
            self.evaluate_position(world, p, &mut updates);
        }
        updates
    }

    /// Maneja clic derecho (`ClickBlock`) sobre palanca, botón, puerta, trampilla, repetidor o comparador.
    pub fn on_player_interact(
        &mut self,
        world: &mut ChunkStore,
        pos: (i32, i32, i32),
    ) -> (bool, Vec<RedstoneUpdate>) {
        let mut updates = Vec::new();
        let Some(kind) = self.registry.lookup(world.get_block(pos.0, pos.1, pos.2)) else {
            return (false, updates);
        };
        let new_id = match kind {
            RedstoneBlockKind::Lever { open } => {
                RedstoneBlockKind::Lever { open: !open }.runtime_id()
            }
            RedstoneBlockKind::Button {
                wooden,
                pressed: false,
                facing,
            } => {
                let delay = if wooden { 30 } else { 20 };
                self.schedule_tick(pos, delay);
                RedstoneBlockKind::Button {
                    wooden,
                    pressed: true,
                    facing,
                }
                .runtime_id()
            }
            RedstoneBlockKind::Door {
                iron: false,
                open,
                direction,
                upper,
            } => RedstoneBlockKind::Door {
                iron: false,
                open: !open,
                direction,
                upper,
            }
            .runtime_id(),
            RedstoneBlockKind::Trapdoor {
                iron: false,
                open,
                direction,
                upside_down,
            } => RedstoneBlockKind::Trapdoor {
                iron: false,
                open: !open,
                direction,
                upside_down,
            }
            .runtime_id(),
            RedstoneBlockKind::Repeater {
                powered,
                direction,
                delay,
            } => RedstoneBlockKind::Repeater {
                powered,
                direction,
                delay: (delay + 1) % 4,
            }
            .runtime_id(),
            RedstoneBlockKind::Comparator {
                powered,
                direction,
                subtract,
                lit,
            } => RedstoneBlockKind::Comparator {
                powered,
                direction,
                subtract: !subtract,
                lit,
            }
            .runtime_id(),
            _ => return (false, updates),
        };
        self.set_world_block(world, pos, new_id, &mut updates);
        let mut cascade = self.on_block_changed(world, pos);
        updates.append(&mut cascade);
        (true, updates)
    }

    /// Drena todos los block ticks vencidos al ritmo de 20 TPS.
    pub fn drain_tick(&mut self, world: &mut ChunkStore) -> Vec<RedstoneUpdate> {
        self.drain_tick_budgeted(world, 512, None, None, None)
    }

    /// Drena ticks de redstone incluyendo tolvas (cada 8 ticks), dispensadores/droppers y comparadores leyendo contenedores.
    pub fn drain_tick_with_containers(
        &mut self,
        world: &mut ChunkStore,
        containers: Option<&mut crate::containers::ContainerStore>,
        drops: Option<&mut crate::drops::DropWorld>,
        projectiles: Option<&mut crate::projectiles::ProjectileWorld>,
    ) -> Vec<RedstoneUpdate> {
        self.drain_tick_budgeted(world, 512, containers, drops, projectiles)
    }

    /// Drena ticks de redstone con presupuesto acotado (`budget`) en Overworld.
    pub fn drain_tick_budgeted(
        &mut self,
        world: &mut ChunkStore,
        budget: usize,
        containers: Option<&mut crate::containers::ContainerStore>,
        drops: Option<&mut crate::drops::DropWorld>,
        projectiles: Option<&mut crate::projectiles::ProjectileWorld>,
    ) -> Vec<RedstoneUpdate> {
        self.drain_tick_budgeted_in_dim(
            crate::dimensions::DimensionId::Overworld,
            world,
            budget,
            containers,
            drops,
            projectiles,
        )
    }

    /// Drena ticks de redstone con presupuesto acotado (`budget`) aislado por dimensión (`Overworld`, `Nether`, `TheEnd`).
    pub fn drain_tick_budgeted_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        world: &mut ChunkStore,
        budget: usize,
        containers: Option<&mut crate::containers::ContainerStore>,
        mut drops: Option<&mut crate::drops::DropWorld>,
        mut projectiles: Option<&mut crate::projectiles::ProjectileWorld>,
    ) -> Vec<RedstoneUpdate> {
        let dim_id = dim.as_i32();
        self.current_tick = self.current_tick.saturating_add(1);
        let max_due = budget.max(1);
        let mut updates = Vec::new();
        let mut due = Vec::new();
        let mut overflow = Vec::new();
        while let Some(&Reverse((tick, pos))) = self.tick_heap.peek() {
            if tick > self.current_tick {
                break;
            }
            self.tick_heap.pop();
            self.scheduled_set.remove(&(tick, pos));
            if due.len() < max_due {
                due.push(pos);
            } else {
                overflow.push(pos);
            }
        }
        for pos in overflow {
            self.schedule_tick(pos, 1);
        }

        let mut changed_positions = Vec::new();
        for pos in due {
            let Some(kind) = self.registry.lookup(world.get_block(pos.0, pos.1, pos.2)) else {
                continue;
            };
            match kind {
                RedstoneBlockKind::Torch { lit, facing } => {
                    if self.burnout.is_burned_out(pos, self.current_tick) {
                        continue;
                    }
                    let att = facing.attached_offset();
                    let should_lit =
                        self.power_at(world, (pos.0 + att.0, pos.1 + att.1, pos.2 + att.2)) == 0;
                    if should_lit != lit
                        && self.set_world_block(
                            world,
                            pos,
                            RedstoneBlockKind::Torch {
                                lit: should_lit,
                                facing,
                            }
                            .runtime_id(),
                            &mut updates,
                        )
                    {
                        self.burnout.record_toggle(pos, self.current_tick);
                        changed_positions.push(pos);
                    }
                }
                RedstoneBlockKind::Button {
                    wooden,
                    pressed: true,
                    facing,
                } => {
                    if self.set_world_block(
                        world,
                        pos,
                        RedstoneBlockKind::Button {
                            wooden,
                            pressed: false,
                            facing,
                        }
                        .runtime_id(),
                        &mut updates,
                    ) {
                        changed_positions.push(pos);
                    }
                }
                RedstoneBlockKind::Repeater {
                    powered,
                    direction,
                    delay,
                } => {
                    if self.is_repeater_locked(world, pos, direction) {
                        continue;
                    }
                    let back = dir4_back_offset(direction);
                    let should_power =
                        self.power_at(world, (pos.0 + back.0, pos.1 + back.1, pos.2 + back.2)) > 0;
                    if should_power != powered
                        && self.set_world_block(
                            world,
                            pos,
                            RedstoneBlockKind::Repeater {
                                powered: should_power,
                                direction,
                                delay,
                            }
                            .runtime_id(),
                            &mut updates,
                        )
                    {
                        changed_positions.push(pos);
                    }
                }
                RedstoneBlockKind::Comparator {
                    direction,
                    subtract,
                    ..
                } => {
                    let back = dir4_back_offset(direction);
                    let back_pos = (pos.0 + back.0, pos.1 + back.1, pos.2 + back.2);
                    let back_dpos = (dim_id, back_pos.0, back_pos.1, back_pos.2);
                    let container_p = containers
                        .as_deref()
                        .map(|cs| cs.comparator_signal_at(back_dpos))
                        .unwrap_or(0);
                    let crafter_p = self
                        .crafters
                        .get(&back_dpos)
                        .map(CrafterState::comparator_signal)
                        .unwrap_or(0);
                    let bulb_p = self
                        .copper_bulbs
                        .get(&back_dpos)
                        .map(CopperBulbState::comparator_signal)
                        .unwrap_or(0);
                    let back_p = self
                        .power_at(world, back_pos)
                        .max(container_p)
                        .max(crafter_p)
                        .max(bulb_p);
                    let sides = dir4_side_offsets(direction);
                    let side_p = self
                        .power_at(
                            world,
                            (pos.0 + sides[0].0, pos.1 + sides[0].1, pos.2 + sides[0].2),
                        )
                        .max(self.power_at(
                            world,
                            (pos.0 + sides[1].0, pos.1 + sides[1].1, pos.2 + sides[1].2),
                        ));
                    let out_p = if subtract {
                        back_p.saturating_sub(side_p)
                    } else if back_p >= side_p {
                        back_p
                    } else {
                        0
                    };
                    let prev_out = self.comparator_mem.get(&pos).copied().unwrap_or(0);
                    self.comparator_mem.insert(pos, out_p);
                    let active = out_p > 0;
                    let block_changed = self.set_world_block(
                        world,
                        pos,
                        RedstoneBlockKind::Comparator {
                            powered: active,
                            direction,
                            subtract,
                            lit: active,
                        }
                        .runtime_id(),
                        &mut updates,
                    );
                    if block_changed || prev_out != out_p {
                        changed_positions.push(pos);
                    }
                }
                RedstoneBlockKind::Observer { facing, powered } => {
                    let next_powered = !powered;
                    if self.set_world_block(
                        world,
                        pos,
                        RedstoneBlockKind::Observer {
                            facing,
                            powered: next_powered,
                        }
                        .runtime_id(),
                        &mut updates,
                    ) {
                        changed_positions.push(pos);
                        if next_powered {
                            self.schedule_tick(pos, 2);
                        }
                    }
                }
                RedstoneBlockKind::Piston { sticky, facing } => {
                    let front = facing6_offset(facing);
                    let fpos = (pos.0 + front.0, pos.1 + front.1, pos.2 + front.2);
                    let extended = matches!(
                        self.registry
                            .lookup(world.get_block(fpos.0, fpos.1, fpos.2)),
                        Some(RedstoneBlockKind::PistonArm { .. })
                    );
                    let (state, progress) = if extended {
                        (2u8, 1.0f32)
                    } else {
                        (0u8, 0.0f32)
                    };
                    updates.push(RedstoneUpdate::PistonBlockActorData {
                        x: pos.0,
                        y: pos.1,
                        z: pos.2,
                        sticky,
                        state,
                        progress,
                    });
                }
                _ => {}
            }
        }

        let mut seen_cascades = HashSet::new();
        let cascade_limit = max_due;
        for (idx, cp) in changed_positions.into_iter().enumerate() {
            if idx >= cascade_limit {
                self.schedule_tick(cp, 1);
                continue;
            }
            if seen_cascades.insert(cp) {
                let mut cascade = self.on_block_changed(world, cp);
                updates.append(&mut cascade);
            }
        }

        // Copper Bulb (T-Flip-Flop en flanco ascendente)
        let bulb_keys: Vec<DimPos> = self
            .copper_bulbs
            .keys()
            .copied()
            .filter(|k| k.0 == dim_id)
            .collect();
        let mut bulb_toggled = Vec::new();
        for dpos in bulb_keys {
            let pos = (dpos.1, dpos.2, dpos.3);
            let now_powered = self.power_at(world, pos) > 0;
            if let Some(bulb) = self.copper_bulbs.get_mut(&dpos) {
                if bulb.on_power_change(now_powered) {
                    bulb_toggled.push((dpos, bulb.lit));
                }
            }
        }
        for (dpos, lit) in bulb_toggled {
            let pos = (dpos.1, dpos.2, dpos.3);
            let bulb_rid = block_state_hash_nbtx_props(
                "minecraft:copper_bulb",
                &[NbtProp::Byte("lit", u8::from(lit))],
            );
            let _ = self.set_world_block(world, pos, bulb_rid, &mut updates);
            self.notify_comparators_around(world, dpos);
        }

        if let Some(cs) = containers {
            for u in updates.iter_mut() {
                if let RedstoneUpdate::MoveBlockEntity { from, to, applied } = u {
                    if !*applied {
                        cs.move_container(
                            (dim_id, from.0, from.1, from.2),
                            (dim_id, to.0, to.1, to.2),
                        );
                        *applied = true;
                    }
                }
            }
            if self.current_tick.is_multiple_of(8) {
                let hopper_list: Vec<BlockPos> = self.hoppers.iter().copied().collect();
                for hpos in hopper_list {
                    if self.power_at(world, hpos) > 0 {
                        continue;
                    }
                    let above = (hpos.0, hpos.1 + 1, hpos.2);
                    if let Some(taken) = cs.take_one_from_in_dim(dim, above) {
                        if !cs.insert_one_into_in_dim(dim, hpos, taken) {
                            let _ = cs.insert_one_into_in_dim(dim, above, taken);
                        }
                    } else if let Some(dw) = drops.as_deref_mut() {
                        if let Some(d) = dw.take_drop_at(above.0, above.1, above.2) {
                            let item = crate::inventory::InvSlot {
                                network_id: d.network_id,
                                count: 1,
                                block_runtime_id: d.block_runtime_id,
                                stack_network_id: 0,
                                damage: 0,
                                enchants: [None; 3],
                            };
                            if !cs.insert_one_into_in_dim(dim, hpos, item) {
                                let _ = dw.spawn_drop(
                                    d.network_id,
                                    d.block_runtime_id,
                                    d.count,
                                    (d.x, d.y, d.z),
                                    (d.vx, d.vy, d.vz),
                                    0,
                                );
                            } else if d.count > 1 {
                                let _ = dw.spawn_drop(
                                    d.network_id,
                                    d.block_runtime_id,
                                    d.count - 1,
                                    (d.x, d.y, d.z),
                                    (d.vx, d.vy, d.vz),
                                    0,
                                );
                            }
                        }
                    }
                    let below = (hpos.0, hpos.1 - 1, hpos.2);
                    if let Some(taken) = cs.take_one_from_in_dim(dim, hpos) {
                        if !cs.insert_one_into_in_dim(dim, below, taken) {
                            let _ = cs.insert_one_into_in_dim(dim, hpos, taken);
                        }
                    }
                }
            }

            let disp_list: Vec<(BlockPos, bool, bool)> = self
                .dispensers
                .iter()
                .map(|(&p, &(is_d, was))| (p, is_d, was))
                .collect();
            for (dpos, is_disp, was_powered) in disp_list {
                let now_powered = self.power_at(world, dpos) > 0;
                if !was_powered && now_powered {
                    if let Some(item) = cs.take_one_from_in_dim(dim, dpos) {
                        if is_disp && item.network_id == 262 {
                            if let Some(pw) = projectiles.as_deref_mut() {
                                let _ = pw.spawn_arrow(
                                    1,
                                    dpos.0 as f32 + 0.5,
                                    dpos.1 as f32 + 0.5,
                                    dpos.2 as f32 + 1.1,
                                    0.0,
                                    0.1,
                                    1.2,
                                );
                            }
                        } else if let Some(dw) = drops.as_deref_mut() {
                            let _ = dw.spawn_drop(
                                item.network_id,
                                item.block_runtime_id,
                                item.count,
                                (
                                    dpos.0 as f32 + 0.5,
                                    dpos.1 as f32 + 0.5,
                                    dpos.2 as f32 + 1.2,
                                ),
                                (0.0, 0.15, 0.25),
                                0,
                            );
                        }
                    }
                }
                self.dispensers.insert(dpos, (is_disp, now_powered));
            }

            // Crafter auto-crafteo en flanco ascendente de redstone
            let crafter_keys: Vec<DimPos> = self
                .crafters
                .keys()
                .copied()
                .filter(|k| k.0 == dim_id)
                .collect();
            for dpos in crafter_keys {
                let pos = (dpos.1, dpos.2, dpos.3);
                let now_powered = self.power_at(world, pos) > 0;
                let was_powered = self
                    .crafters
                    .get(&dpos)
                    .map(|c| c.was_powered)
                    .unwrap_or(false);
                if let Some(slots) = cs.crafter_in_dim(dim, pos) {
                    if let Some(st) = self.crafters.get_mut(&dpos) {
                        for i in 0..9 {
                            st.slots_occupied[i] = !slots[i].is_empty();
                        }
                        st.was_powered = now_powered;
                    }
                } else if let Some(st) = self.crafters.get_mut(&dpos) {
                    st.was_powered = now_powered;
                }
                if !was_powered && now_powered {
                    let crafted_opt =
                        crate::crafting::try_craft_from_grid(cs.crafter_mut_in_dim(dim, pos));
                    if let Some(slots_after) = cs.crafter_in_dim(dim, pos) {
                        if let Some(st) = self.crafters.get_mut(&dpos) {
                            for i in 0..9 {
                                st.slots_occupied[i] = !slots_after[i].is_empty();
                            }
                        }
                    }
                    if let Some(crafted) = crafted_opt {
                        let front = (pos.0, pos.1, pos.2 + 1);
                        let mut rem = crafted.count;
                        for _ in 0..crafted.count {
                            let one = crate::inventory::InvSlot {
                                count: 1,
                                ..crafted
                            };
                            if cs.insert_one_into_in_dim(dim, front, one) {
                                rem = rem.saturating_sub(1);
                            } else {
                                break;
                            }
                        }
                        if rem > 0 {
                            if let Some(dw) = drops.as_deref_mut() {
                                let _ = dw.spawn_drop(
                                    crafted.network_id,
                                    crafted.block_runtime_id,
                                    rem,
                                    (pos.0 as f32 + 0.5, pos.1 as f32 + 0.5, pos.2 as f32 + 1.2),
                                    (0.0, 0.15, 0.2),
                                    0,
                                );
                            }
                        }
                        self.notify_comparators_around(world, dpos);
                    }
                }
            }
        }
        updates
    }
}

/// Construye `BlockEventPacket` (0x1a / 26) para animación de pistones.
pub fn build_v2225_block_event_bytes(
    x: i32,
    y: i32,
    z: i32,
    event_type: i32,
    event_data: i32,
) -> Bytes {
    fn enc_u32(mut v: u32, out: &mut Vec<u8>) {
        loop {
            let mut b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }
    #[inline]
    fn zz32(v: i32) -> u32 {
        ((v << 1) ^ (v >> 31)) as u32
    }

    let mut raw = Vec::with_capacity(24);
    enc_u32(0x1a, &mut raw);
    enc_u32(zz32(x), &mut raw);
    enc_u32(zz32(y), &mut raw);
    enc_u32(zz32(z), &mut raw);
    enc_u32(zz32(event_type), &mut raw);
    enc_u32(zz32(event_data), &mut raw);
    Bytes::from(raw)
}

/// Construye `BlockActorDataPacket` (0x38 / 56) con NBT `PistonArm` para animación suave en cliente Bedrock.
pub fn build_v2225_piston_block_actor_data_bytes(
    x: i32,
    y: i32,
    z: i32,
    sticky: bool,
    state: u8,
    progress: f32,
) -> Bytes {
    fn enc_u32(mut v: u32, out: &mut Vec<u8>) {
        loop {
            let mut b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }
    #[inline]
    fn zz32(v: i32) -> u32 {
        ((v << 1) ^ (v >> 31)) as u32
    }
    fn push_nbt_net_str(out: &mut Vec<u8>, s: &str, enc_fn: fn(u32, &mut Vec<u8>)) {
        enc_fn(s.len() as u32, out);
        out.extend_from_slice(s.as_bytes());
    }

    let mut raw = Vec::with_capacity(128);
    enc_u32(0x38, &mut raw); // BlockActorDataPacket
    enc_u32(zz32(x), &mut raw);
    enc_u32(zz32(y), &mut raw);
    enc_u32(zz32(z), &mut raw);

    // Network NBT (varuint strings, zigzag varint ints, LE floats)
    raw.push(0x0a);
    enc_u32(0, &mut raw);

    raw.push(0x08);
    push_nbt_net_str(&mut raw, "id", enc_u32);
    push_nbt_net_str(&mut raw, "PistonArm", enc_u32);

    for (k, v) in [("x", x), ("y", y), ("z", z)] {
        raw.push(0x03);
        push_nbt_net_str(&mut raw, k, enc_u32);
        enc_u32(zz32(v), &mut raw);
    }
    for (k, v) in [
        ("Sticky", u8::from(sticky)),
        ("State", state),
        ("NewState", state),
        ("isMovable", 1u8),
    ] {
        raw.push(0x01);
        push_nbt_net_str(&mut raw, k, enc_u32);
        raw.push(v);
    }
    for (k, v) in [("Progress", progress), ("LastProgress", progress)] {
        raw.push(0x05);
        push_nbt_net_str(&mut raw, k, enc_u32);
        raw.extend_from_slice(&v.to_le_bytes());
    }
    raw.push(0x00); // TAG_End
    Bytes::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nbtx_hashes_differ_by_property_state() {
        let w0 = RedstoneBlockKind::Wire { signal: 0 }.runtime_id();
        let w15 = RedstoneBlockKind::Wire { signal: 15 }.runtime_id();
        let lamp_off = RedstoneBlockKind::Lamp { lit: false }.runtime_id();
        let lamp_on = RedstoneBlockKind::Lamp { lit: true }.runtime_id();
        assert_ne!(w0, w15);
        assert_ne!(lamp_off, lamp_on);
    }

    #[test]
    fn r1_lever_propagates_wire_and_lights_lamp() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = RedstoneEngine::new();

        let lever = RedstoneBlockKind::Lever { open: false }.runtime_id();
        let wire0 = RedstoneBlockKind::Wire { signal: 0 }.runtime_id();
        let lamp = RedstoneBlockKind::Lamp { lit: false }.runtime_id();
        world.set_block(0, 64, 0, lever);
        world.set_block(1, 64, 0, wire0);
        world.set_block(2, 64, 0, wire0);
        world.set_block(3, 64, 0, lamp);

        let (handled, _) = engine.on_player_interact(&mut world, (0, 64, 0));
        assert!(handled);
        assert_eq!(
            world.get_block(1, 64, 0),
            RedstoneBlockKind::Wire { signal: 15 }.runtime_id()
        );
        assert_eq!(
            world.get_block(2, 64, 0),
            RedstoneBlockKind::Wire { signal: 14 }.runtime_id()
        );
        assert_eq!(
            world.get_block(3, 64, 0),
            RedstoneBlockKind::Lamp { lit: true }.runtime_id()
        );
    }

    #[test]
    fn r1_torch_inverts_with_2_tick_delay() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = RedstoneEngine::new();

        // Bloque conductor en (0, 64, 0), antorcha arriba en (0, 65, 0), palanca en (-1, 64, 0)
        world.set_block(0, 64, 0, 1);
        world.set_block(
            0,
            65,
            0,
            RedstoneBlockKind::Torch {
                lit: true,
                facing: TorchFacing::Top,
            }
            .runtime_id(),
        );
        world.set_block(
            -1,
            64,
            0,
            RedstoneBlockKind::Lever { open: false }.runtime_id(),
        );
        engine.on_player_interact(&mut world, (-1, 64, 0));

        // En tick 1 todavía encendida; en tick 2 se apaga.
        engine.drain_tick(&mut world);
        assert_eq!(
            world.get_block(0, 65, 0),
            RedstoneBlockKind::Torch {
                lit: true,
                facing: TorchFacing::Top
            }
            .runtime_id()
        );
        engine.drain_tick(&mut world);
        assert_eq!(
            world.get_block(0, 65, 0),
            RedstoneBlockKind::Torch {
                lit: false,
                facing: TorchFacing::Top
            }
            .runtime_id()
        );
    }

    #[test]
    fn r2_repeater_delay_and_comparator_subtract() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = RedstoneEngine::new();

        // Repeater mirando al Este (dir=3) con delay=1 (4 ticks)
        world.set_block(0, 64, 0, RedstoneBlockKind::RedstoneBlock.runtime_id());
        world.set_block(
            1,
            64,
            0,
            RedstoneBlockKind::Repeater {
                powered: false,
                direction: 3,
                delay: 1,
            }
            .runtime_id(),
        );
        engine.on_block_changed(&mut world, (0, 64, 0));
        for _ in 0..3 {
            engine.drain_tick(&mut world);
            assert_eq!(
                world.get_block(1, 64, 0),
                RedstoneBlockKind::Repeater {
                    powered: false,
                    direction: 3,
                    delay: 1
                }
                .runtime_id()
            );
        }
        engine.drain_tick(&mut world);
        assert_eq!(
            world.get_block(1, 64, 0),
            RedstoneBlockKind::Repeater {
                powered: true,
                direction: 3,
                delay: 1
            }
            .runtime_id()
        );

        // Comparador en modo resta: back=15, side=14 -> salida=1
        world.set_block(10, 64, 0, RedstoneBlockKind::RedstoneBlock.runtime_id());
        world.set_block(
            11,
            64,
            0,
            RedstoneBlockKind::Comparator {
                powered: false,
                direction: 3,
                subtract: true,
                lit: false,
            }
            .runtime_id(),
        );
        world.set_block(11, 64, -3, RedstoneBlockKind::RedstoneBlock.runtime_id());
        world.set_block(
            11,
            64,
            -2,
            RedstoneBlockKind::Wire { signal: 0 }.runtime_id(),
        );
        world.set_block(
            11,
            64,
            -1,
            RedstoneBlockKind::Wire { signal: 0 }.runtime_id(),
        );
        engine.on_block_changed(&mut world, (11, 64, -2));
        engine.drain_tick(&mut world);
        engine.drain_tick(&mut world);
        assert_eq!(engine.comparator_mem.get(&(11, 64, 0)).copied(), Some(1));
    }

    #[test]
    fn r3_sticky_piston_pushes_and_pulls_and_observer_pulses() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = RedstoneEngine::new();

        // Sticky piston mirando al Este (facing=5) en (0, 64, 0), piedra en (1, 64, 0)
        world.set_block(
            0,
            64,
            0,
            RedstoneBlockKind::Piston {
                sticky: true,
                facing: 5,
            }
            .runtime_id(),
        );
        world.set_block(1, 64, 0, 1);
        world.set_block(
            -1,
            64,
            0,
            RedstoneBlockKind::Lever { open: false }.runtime_id(),
        );
        engine.on_player_interact(&mut world, (-1, 64, 0));

        // Extendido: brazo en (1, 64, 0) y piedra empujada a (2, 64, 0)
        assert_eq!(
            world.get_block(1, 64, 0),
            RedstoneBlockKind::PistonArm {
                sticky: true,
                facing: 5
            }
            .runtime_id()
        );
        assert_eq!(world.get_block(2, 64, 0), 1);

        // Retraer: piedra regresa a (1, 64, 0)
        engine.on_player_interact(&mut world, (-1, 64, 0));
        assert_eq!(world.get_block(1, 64, 0), 1);
        assert_eq!(world.get_block(2, 64, 0), 0);

        // Observer mirando al Este (facing=5) en (10, 64, 0) detecta cambio en (11, 64, 0)
        world.set_block(
            10,
            64,
            0,
            RedstoneBlockKind::Observer {
                facing: 5,
                powered: false,
            }
            .runtime_id(),
        );
        world.set_block(11, 64, 0, 1);
        engine.on_block_changed(&mut world, (11, 64, 0));
        engine.drain_tick(&mut world);
        engine.drain_tick(&mut world);
        assert_eq!(
            world.get_block(10, 64, 0),
            RedstoneBlockKind::Observer {
                facing: 5,
                powered: true
            }
            .runtime_id()
        );
        engine.drain_tick(&mut world);
        engine.drain_tick(&mut world);
        assert_eq!(
            world.get_block(10, 64, 0),
            RedstoneBlockKind::Observer {
                facing: 5,
                powered: false
            }
            .runtime_id()
        );
    }

    #[test]
    fn r2_comparator_nonzero_drop_updates_downstream_wire() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = RedstoneEngine::new();

        // Back=15 -> Comparator(subtract=true) en (1,64,0) -> Wire en (2,64,0)
        world.set_block(0, 64, 0, RedstoneBlockKind::RedstoneBlock.runtime_id());
        world.set_block(
            1,
            64,
            0,
            RedstoneBlockKind::Comparator {
                powered: false,
                direction: 3,
                subtract: true,
                lit: false,
            }
            .runtime_id(),
        );
        world.set_block(2, 64, 0, RedstoneBlockKind::Wire { signal: 0 }.runtime_id());
        engine.on_block_changed(&mut world, (0, 64, 0));
        engine.drain_tick(&mut world);
        engine.drain_tick(&mut world);
        assert_eq!(
            world.get_block(2, 64, 0),
            RedstoneBlockKind::Wire { signal: 15 }.runtime_id()
        );

        // Ahora aplicamos señal lateral=14 en (1,64,-1) -> salida cae de 15 a 1 (ambos > 0)
        world.set_block(1, 64, -3, RedstoneBlockKind::RedstoneBlock.runtime_id());
        world.set_block(
            1,
            64,
            -2,
            RedstoneBlockKind::Wire { signal: 0 }.runtime_id(),
        );
        world.set_block(
            1,
            64,
            -1,
            RedstoneBlockKind::Wire { signal: 0 }.runtime_id(),
        );
        engine.on_block_changed(&mut world, (1, 64, -2));
        engine.drain_tick(&mut world);
        engine.drain_tick(&mut world);
        assert_eq!(engine.comparator_mem.get(&(1, 64, 0)).copied(), Some(1));
        assert_eq!(
            world.get_block(2, 64, 0),
            RedstoneBlockKind::Wire { signal: 1 }.runtime_id()
        );
    }

    #[test]
    fn r3_piston_pushing_redstone_block_energizes_downstream_circuit() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = RedstoneEngine::new();

        // Sticky piston en (0,64,0) mirando al Este, RedstoneBlock en (1,64,0), Wire en (3,64,0), Lamp en (4,64,0)
        world.set_block(
            0,
            64,
            0,
            RedstoneBlockKind::Piston {
                sticky: true,
                facing: 5,
            }
            .runtime_id(),
        );
        world.set_block(1, 64, 0, RedstoneBlockKind::RedstoneBlock.runtime_id());
        world.set_block(3, 64, 0, RedstoneBlockKind::Wire { signal: 0 }.runtime_id());
        world.set_block(
            4,
            64,
            0,
            RedstoneBlockKind::Lamp { lit: false }.runtime_id(),
        );
        world.set_block(
            -1,
            64,
            0,
            RedstoneBlockKind::Lever { open: false }.runtime_id(),
        );

        // Extender: empuja RedstoneBlock a (2,64,0), energizando Wire (3,64,0)=15 y Lamp (4,64,0)=lit
        let (_, updates) = engine.on_player_interact(&mut world, (-1, 64, 0));
        assert_eq!(
            world.get_block(2, 64, 0),
            RedstoneBlockKind::RedstoneBlock.runtime_id()
        );
        assert_eq!(
            world.get_block(3, 64, 0),
            RedstoneBlockKind::Wire { signal: 15 }.runtime_id()
        );
        assert_eq!(
            world.get_block(4, 64, 0),
            RedstoneBlockKind::Lamp { lit: true }.runtime_id()
        );
        assert!(updates.iter().any(|u| matches!(
            u,
            RedstoneUpdate::PistonBlockActorData {
                x: 0,
                y: 64,
                z: 0,
                sticky: true,
                state: 1,
                ..
            }
        )));
        engine.drain_tick(&mut world);
        let settle = engine.drain_tick(&mut world);
        assert!(settle.iter().any(|u| matches!(
            u,
            RedstoneUpdate::PistonBlockActorData {
                x: 0,
                y: 64,
                z: 0,
                sticky: true,
                state: 2,
                ..
            }
        )));

        // Retraer: jala RedstoneBlock de vuelta a (1,64,0) y apaga Wire/Lamp
        engine.on_player_interact(&mut world, (-1, 64, 0));
        assert_eq!(
            world.get_block(3, 64, 0),
            RedstoneBlockKind::Wire { signal: 0 }.runtime_id()
        );
        assert_eq!(
            world.get_block(4, 64, 0),
            RedstoneBlockKind::Lamp { lit: false }.runtime_id()
        );
    }

    #[test]
    fn hopper_transfers_and_blocks_on_redstone_and_comparator_reads_chest() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = RedstoneEngine::new();
        let mut cs = crate::containers::ContainerStore::new();

        // Cofre en (0, 65, 0) -> Tolva en (0, 64, 0) -> Cofre en (0, 63, 0)
        cs.chest_mut((0, 65, 0))[0] = crate::inventory::InvSlot {
            network_id: 4,
            count: 4,
            block_runtime_id: 0,
            stack_network_id: 1,
            damage: 0,
            enchants: [None; 3],
        };
        let _ = cs.hopper_mut((0, 64, 0));
        let _ = cs.chest_mut((0, 63, 0));
        engine.register_hopper((0, 64, 0));

        // Comparador en (1, 65, 0) leyendo el cofre (0, 65, 0) (direction=3 => back = (-1,0,0))
        world.set_block(
            1,
            65,
            0,
            RedstoneBlockKind::Comparator {
                powered: false,
                direction: 3,
                subtract: false,
                lit: false,
            }
            .runtime_id(),
        );
        engine.schedule_tick((1, 65, 0), 1);

        // 8 ticks: comparador lee el cofre (> 0) y la tolva transfiere 1 ítem
        for _ in 0..8 {
            engine.drain_tick_with_containers(&mut world, Some(&mut cs), None, None);
        }
        assert!(engine.comparator_mem.get(&(1, 65, 0)).copied().unwrap_or(0) >= 1);
        assert_eq!(cs.chest((0, 65, 0)).unwrap()[0].count, 3);
        assert_eq!(cs.chest((0, 63, 0)).unwrap()[0].count, 1);

        // Bloquear tolva con RedstoneBlock al lado (-1, 64, 0)
        world.set_block(-1, 64, 0, RedstoneBlockKind::RedstoneBlock.runtime_id());
        for _ in 0..8 {
            engine.drain_tick_with_containers(&mut world, Some(&mut cs), None, None);
        }
        assert_eq!(cs.chest((0, 65, 0)).unwrap()[0].count, 3);
    }

    #[test]
    fn sticky_piston_one_tick_pulse_drops_block_without_duplication_or_loops() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = RedstoneEngine::new();
        let sticky_piston = RedstoneBlockKind::Piston {
            sticky: true,
            facing: 5, // +X
        }
        .runtime_id();
        world.set_block(0, 65, 0, sticky_piston);
        world.set_block(1, 65, 0, 999);

        // Pulso de 1 tick: activar en tick 0 y apagar en tick 1
        world.set_block(-1, 65, 0, RedstoneBlockKind::RedstoneBlock.runtime_id());
        engine.on_block_changed(&mut world, (-1, 65, 0));
        assert_eq!(world.get_block(2, 65, 0), 999);

        engine.drain_tick(&mut world); // current_tick = 1
        world.set_block(-1, 65, 0, 0);
        engine.on_block_changed(&mut world, (-1, 65, 0));

        // Al retraerse tras un pulso de 1 tick, el bloque queda soltado en (2, 65, 0) sin duplicarse en (1, 65, 0)
        assert_eq!(world.get_block(1, 65, 0), 0);
        assert_eq!(world.get_block(2, 65, 0), 999);
    }

    #[test]
    fn resolve_piston_push_slime_honey_limit_12_and_movable_entities() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let reg = RedstoneRegistry::new();
        let slime = block_state_hash_nbtx_props("minecraft:slime", &[]);
        let honey = block_state_hash_nbtx_props("minecraft:honey_block", &[]);
        let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);

        // Slime en (1,65,0) + piedra adherida en (1,66,0) + Honey adyacente en (1,65,1) que NO debe adherirse
        world.set_block(1, 65, 0, slime);
        world.set_block(1, 66, 0, 1);
        world.set_block(1, 65, 1, honey);
        let pushed =
            resolve_piston_push(&world, &reg, (0, 65, 0), 5, RedstoneParity::BedrockVanilla)
                .expect("slime push debe resolverse");
        assert!(pushed.contains(&(1, 65, 0)));
        assert!(pushed.contains(&(1, 66, 0)));
        assert!(!pushed.contains(&(1, 65, 1)));

        // Movable Block Entities: BedrockVanilla permite cofre, JavaTechnical lo rechaza
        let mut w2 = ChunkStore::flat_for_test(0, 1, 2);
        w2.set_block(1, 64, 0, chest);
        assert!(
            resolve_piston_push(&w2, &reg, (0, 64, 0), 5, RedstoneParity::BedrockVanilla).is_some()
        );
        assert!(
            resolve_piston_push(&w2, &reg, (0, 64, 0), 5, RedstoneParity::JavaTechnical).is_none()
        );

        // Límite 12 bloques: 13 bloques en línea debe abortar
        let mut w3 = ChunkStore::flat_for_test(0, 1, 2);
        for x in 1..=13 {
            w3.set_block(x, 64, 0, 1);
        }
        assert!(
            resolve_piston_push(&w3, &reg, (0, 64, 0), 5, RedstoneParity::BedrockVanilla).is_none()
        );
    }

    #[test]
    fn crafter_copper_bulb_burnout_and_budgeted_drain_without_drops() {
        let mut crafter = CrafterState::default();
        crafter.slots_occupied[0] = true;
        crafter.disabled_slots[4] = true;
        assert_eq!(crafter.comparator_signal(), 2);

        let mut bulb = CopperBulbState::default();
        assert_eq!(bulb.comparator_signal(), 0);
        assert!(bulb.on_power_change(true));
        assert_eq!(bulb.comparator_signal(), 15);
        assert!(!bulb.on_power_change(true)); // mantener señal no alterna
        assert!(!bulb.on_power_change(false));
        assert!(bulb.on_power_change(true)); // nuevo flanco ascendente apaga
        assert_eq!(bulb.comparator_signal(), 0);

        let mut burnout = BurnoutTracker::default();
        for t in 1..=7 {
            assert!(!burnout.record_toggle((0, 64, 0), t * 2));
        }
        assert!(burnout.record_toggle((0, 64, 0), 16));
        assert!(burnout.is_burned_out((0, 64, 0), 30));

        // drain_tick_budgeted con budget=1 procesa 1 y re-encola el restante al siguiente tick
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = RedstoneEngine::new();
        engine.schedule_tick((1, 64, 0), 1);
        engine.schedule_tick((2, 64, 0), 1);
        let _ = engine.drain_tick_budgeted(&mut world, 1, None, None, None);
        assert_eq!(engine.scheduled_set.len(), 1);
        let _ = engine.drain_tick_budgeted(&mut world, 1, None, None, None);
        assert_eq!(engine.scheduled_set.len(), 0);
    }

    #[test]
    fn slime_piston_moves_chest_and_copper_bulb_and_crafter_tick_live() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = RedstoneEngine::new();
        let mut cs = crate::containers::ContainerStore::new();
        let mut drops = crate::drops::DropWorld::new();

        // 1) Pistón + Slime + Cofre en (1,65,1) movido a (2,65,1) con su contenido intacto
        let slime = block_state_hash_nbtx_props("minecraft:slime", &[]);
        let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
        world.set_block(
            0,
            65,
            0,
            RedstoneBlockKind::Piston {
                sticky: false,
                facing: 5,
            }
            .runtime_id(),
        );
        world.set_block(1, 65, 0, slime);
        world.set_block(1, 65, 1, chest);
        cs.chest_mut((1, 65, 1))[0] = crate::inventory::InvSlot {
            network_id: 264,
            count: 3,
            ..Default::default()
        };
        world.set_block(-1, 65, 0, RedstoneBlockKind::RedstoneBlock.runtime_id());
        let updates = engine.on_block_changed(&mut world, (-1, 65, 0));
        for u in updates {
            if let RedstoneUpdate::MoveBlockEntity { from, to, .. } = u {
                cs.move_container((0, from.0, from.1, from.2), (0, to.0, to.1, to.2));
            }
        }
        assert_eq!(world.get_block(2, 65, 0), slime);
        assert_eq!(world.get_block(2, 65, 1), chest);
        assert_eq!(cs.chest((2, 65, 1)).unwrap()[0].network_id, 264);

        // 2) CopperBulb: flanco ascendente enciende y da señal 15 al comparador
        let bulb_pos = (10, 65, 10);
        world.set_block(
            bulb_pos.0,
            bulb_pos.1,
            bulb_pos.2,
            block_state_hash_nbtx_props("minecraft:copper_bulb", &[NbtProp::Byte("lit", 0)]),
        );
        engine
            .copper_bulbs
            .entry((0, bulb_pos.0, bulb_pos.1, bulb_pos.2))
            .or_default();
        world.set_block(10, 65, 9, RedstoneBlockKind::RedstoneBlock.runtime_id());
        engine.drain_tick_with_containers(&mut world, Some(&mut cs), Some(&mut drops), None);
        assert!(engine.copper_bulbs[&(0, 10, 65, 10)].lit);

        // 3) Crafter: flanco ascendente craftea oak_planks y emite drop con block_runtime_id != 0
        let cpos = (20, 65, 20);
        world.set_block(
            cpos.0,
            cpos.1,
            cpos.2,
            block_state_hash_nbtx_props("minecraft:crafter", &[]),
        );
        engine
            .crafters
            .entry((0, cpos.0, cpos.1, cpos.2))
            .or_default();
        cs.crafter_mut(cpos)[0] = crate::inventory::InvSlot {
            network_id: 17,
            count: 1,
            ..Default::default()
        };
        world.set_block(20, 65, 19, RedstoneBlockKind::RedstoneBlock.runtime_id());
        engine.drain_tick_with_containers(&mut world, Some(&mut cs), Some(&mut drops), None);
        assert!(cs.crafter(cpos).unwrap()[0].is_empty());
        assert_eq!(drops.items().len(), 1);
        let dropped_planks = &drops.items()[0];
        assert_eq!(dropped_planks.network_id, 5);
        assert_eq!(dropped_planks.count, 4);
        assert_ne!(dropped_planks.block_runtime_id, 0);
    }
}
