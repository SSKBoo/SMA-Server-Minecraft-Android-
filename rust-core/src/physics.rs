use crate::redstone::block_state_hash_nbtx_props;
use crate::world::ChunkStore;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const PLAYER_EYE_HEIGHT: f32 = 1.62;
pub const PLAYER_EYE_HEIGHT_SNEAK: f32 = 1.27;
pub const PLAYER_AABB_HALF_WIDTH: f32 = 0.3;
pub const PLAYER_AABB_HEIGHT: f32 = 1.8;
pub const PLAYER_AABB_SNEAK_HEIGHT: f32 = 1.5;
pub const PLAYER_STEP_HEIGHT: f32 = 0.6;
pub const GRAVITY: f32 = 0.08;
pub const VERTICAL_DRAG: f32 = 0.98;
pub const JUMP_VELOCITY: f32 = 0.42;
pub const TERMINAL_VELOCITY: f32 = -3.92;
pub const VOID_Y_LIMIT: f32 = -64.0;
pub const CORRECTION_TOLERANCE: f32 = 0.35;
pub const MAX_HORIZ_DELTA_PER_TICK: f32 = 1.25;

const AABB_EPS: f32 = 1e-4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockAabb {
    pub min_x: f32,
    pub min_y: f32,
    pub min_z: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub max_z: f32,
}

impl BlockAabb {
    pub const fn new(
        min_x: f32,
        min_y: f32,
        min_z: f32,
        max_x: f32,
        max_y: f32,
        max_z: f32,
    ) -> Self {
        Self {
            min_x,
            min_y,
            min_z,
            max_x,
            max_y,
            max_z,
        }
    }

    pub fn intersects_player(&self, player: &PlayerAabb, bx: i32, by: i32, bz: i32) -> bool {
        let fx = bx as f32;
        let fy = by as f32;
        let fz = bz as f32;
        player.max_x - AABB_EPS > fx + self.min_x
            && player.min_x + AABB_EPS < fx + self.max_x
            && player.max_y - AABB_EPS > fy + self.min_y
            && player.min_y + AABB_EPS < fy + self.max_y
            && player.max_z - AABB_EPS > fz + self.min_z
            && player.min_z + AABB_EPS < fz + self.max_z
    }
}

/// Tabla de cajas AABB parciales (clean-room) según nombre y estado/meta del bloque.
pub fn block_collision_boxes(block_name: &str, meta_or_state: u32) -> Vec<BlockAabb> {
    let name = block_name
        .strip_prefix("minecraft:")
        .unwrap_or(block_name)
        .to_ascii_lowercase();

    if matches!(
        name.as_str(),
        "air"
            | "cave_air"
            | "void_air"
            | "water"
            | "flowing_water"
            | "lava"
            | "flowing_lava"
            | "poppy"
            | "dandelion"
            | "short_grass"
            | "tallgrass"
            | "torch"
            | "soul_torch"
            | "redstone_torch"
            | "redstone_wire"
            | "ladder"
            | "vine"
            | "lever"
            | "stone_button"
            | "oak_button"
            | "seagrass"
            | "kelp"
    ) {
        return Vec::new();
    }

    if name.ends_with("_slab") {
        return if (meta_or_state & 1) == 1 {
            vec![BlockAabb::new(0.0, 0.5, 0.0, 1.0, 1.0, 1.0)]
        } else {
            vec![BlockAabb::new(0.0, 0.0, 0.0, 1.0, 0.5, 1.0)]
        };
    }

    if name.ends_with("_stairs") {
        let upside_down = (meta_or_state & 4) != 0;
        let base = if upside_down {
            BlockAabb::new(0.0, 0.5, 0.0, 1.0, 1.0, 1.0)
        } else {
            BlockAabb::new(0.0, 0.0, 0.0, 1.0, 0.5, 1.0)
        };
        let (sy0, sy1) = if upside_down { (0.0, 0.5) } else { (0.5, 1.0) };
        let step = match meta_or_state & 3 {
            0 => BlockAabb::new(0.5, sy0, 0.0, 1.0, sy1, 1.0), // +X
            1 => BlockAabb::new(0.0, sy0, 0.0, 0.5, sy1, 1.0), // -X
            2 => BlockAabb::new(0.0, sy0, 0.5, 1.0, sy1, 1.0), // +Z
            _ => BlockAabb::new(0.0, sy0, 0.0, 1.0, sy1, 0.5), // -Z
        };
        return vec![base, step];
    }

    if (name.ends_with("_fence") && !name.contains("gate")) || name.ends_with("_wall") {
        return vec![BlockAabb::new(0.125, 0.0, 0.125, 0.875, 1.5, 0.875)];
    }

    if name.ends_with("_trapdoor") {
        let open = (meta_or_state & 4) != 0;
        if !open {
            let top = (meta_or_state & 2) != 0;
            return if top {
                vec![BlockAabb::new(0.0, 0.8125, 0.0, 1.0, 1.0, 1.0)]
            } else {
                vec![BlockAabb::new(0.0, 0.0, 0.0, 1.0, 0.1875, 1.0)]
            };
        }
        return match meta_or_state & 3 {
            0 => vec![BlockAabb::new(0.8125, 0.0, 0.0, 1.0, 1.0, 1.0)],
            1 => vec![BlockAabb::new(0.0, 0.0, 0.0, 0.1875, 1.0, 1.0)],
            2 => vec![BlockAabb::new(0.0, 0.0, 0.8125, 1.0, 1.0, 1.0)],
            _ => vec![BlockAabb::new(0.0, 0.0, 0.0, 1.0, 1.0, 0.1875)],
        };
    }

    if name.ends_with("_carpet") {
        return vec![BlockAabb::new(0.0, 0.0, 0.0, 1.0, 0.0625, 1.0)];
    }

    if name == "snow_layer" {
        let layers = ((meta_or_state & 7) + 1) as f32;
        return vec![BlockAabb::new(
            0.0,
            0.0,
            0.0,
            1.0,
            (layers * 0.125).min(1.0),
            1.0,
        )];
    }

    if name == "bed" || name.ends_with("_bed") {
        return vec![BlockAabb::new(0.0, 0.0, 0.0, 1.0, 0.5625, 1.0)];
    }

    vec![BlockAabb::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0)]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockPhysicsModifier {
    pub friction: f32,
    pub climbable: bool,
    pub in_water: bool,
    pub honey_drag: bool,
}

impl Default for BlockPhysicsModifier {
    fn default() -> Self {
        Self {
            friction: 0.60,
            climbable: false,
            in_water: false,
            honey_drag: false,
        }
    }
}

struct PartialAabbCache {
    boxes: HashMap<u32, Vec<BlockAabb>>,
    ice_ids: [u32; 3],
    honey_id: u32,
    climb_ids: [u32; 2],
    water_ids: [u32; 2],
}

fn partial_aabb_cache() -> &'static PartialAabbCache {
    static CACHE: OnceLock<PartialAabbCache> = OnceLock::new();
    CACHE.get_or_init(|| {
        let mut boxes = HashMap::new();
        for name in [
            "minecraft:air",
            "minecraft:water",
            "minecraft:flowing_water",
            "minecraft:lava",
            "minecraft:flowing_lava",
            "minecraft:torch",
            "minecraft:soul_torch",
            "minecraft:redstone_torch",
            "minecraft:redstone_wire",
            "minecraft:ladder",
            "minecraft:vine",
            "minecraft:poppy",
            "minecraft:dandelion",
            "minecraft:short_grass",
            "minecraft:tallgrass",
        ] {
            boxes.insert(block_state_hash_nbtx_props(name, &[]), Vec::new());
        }
        for slab in [
            "minecraft:stone_slab",
            "minecraft:oak_slab",
            "minecraft:cobblestone_slab",
            "minecraft:smooth_stone_slab",
        ] {
            boxes.insert(
                block_state_hash_nbtx_props(slab, &[]),
                block_collision_boxes(slab, 0),
            );
        }
        for stair in [
            "minecraft:oak_stairs",
            "minecraft:stone_stairs",
            "minecraft:cobblestone_stairs",
        ] {
            boxes.insert(
                block_state_hash_nbtx_props(stair, &[]),
                block_collision_boxes(stair, 0),
            );
        }
        for fence in ["minecraft:oak_fence", "minecraft:cobblestone_wall"] {
            boxes.insert(
                block_state_hash_nbtx_props(fence, &[]),
                block_collision_boxes(fence, 0),
            );
        }
        boxes.insert(
            block_state_hash_nbtx_props("minecraft:white_carpet", &[]),
            block_collision_boxes("minecraft:white_carpet", 0),
        );
        boxes.insert(
            block_state_hash_nbtx_props("minecraft:bed", &[]),
            block_collision_boxes("minecraft:bed", 0),
        );

        PartialAabbCache {
            boxes,
            ice_ids: [
                block_state_hash_nbtx_props("minecraft:ice", &[]),
                block_state_hash_nbtx_props("minecraft:packed_ice", &[]),
                block_state_hash_nbtx_props("minecraft:blue_ice", &[]),
            ],
            honey_id: block_state_hash_nbtx_props("minecraft:honey_block", &[]),
            climb_ids: [
                block_state_hash_nbtx_props("minecraft:ladder", &[]),
                block_state_hash_nbtx_props("minecraft:vine", &[]),
            ],
            water_ids: [
                block_state_hash_nbtx_props("minecraft:water", &[]),
                block_state_hash_nbtx_props("minecraft:flowing_water", &[]),
            ],
        }
    })
}

pub fn block_collision_boxes_for_id(world: &ChunkStore, bx: i32, by: i32, bz: i32) -> &[BlockAabb] {
    static FULL_BOX: [BlockAabb; 1] = [BlockAabb::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0)];
    static EMPTY: [BlockAabb; 0] = [];
    let id = world.get_block(bx, by, bz);
    if id == 0 || id == world.air_id() {
        return &EMPTY;
    }
    if let Some(custom) = partial_aabb_cache().boxes.get(&id) {
        return custom.as_slice();
    }
    if world.is_solid(bx, by, bz) {
        &FULL_BOX
    } else {
        &EMPTY
    }
}

pub fn block_physics_modifier(
    world: &ChunkStore,
    x: f32,
    feet_y: f32,
    z: f32,
) -> BlockPhysicsModifier {
    let c = partial_aabb_cache();
    let bx = x.floor() as i32;
    let by = feet_y.floor() as i32;
    let bz = z.floor() as i32;
    let at_feet = world.get_block(bx, by, bz);
    let below = world.get_block(bx, by - 1, bz);

    let mut m = BlockPhysicsModifier::default();
    if below == c.ice_ids[0] || below == c.ice_ids[1] {
        m.friction = 0.98;
    } else if below == c.ice_ids[2] {
        m.friction = 0.989;
    }
    if below == c.honey_id || at_feet == c.honey_id {
        m.honey_drag = true;
        m.friction = 0.40;
    }
    if at_feet == c.climb_ids[0] || at_feet == c.climb_ids[1] {
        m.climbable = true;
    }
    if at_feet == c.water_ids[0] || at_feet == c.water_ids[1] {
        m.in_water = true;
    }
    m
}

#[inline]
pub fn eye_to_feet(eye_y: f32) -> f32 {
    eye_y - PLAYER_EYE_HEIGHT
}

#[inline]
pub fn feet_to_eye(feet_y: f32) -> f32 {
    feet_y + PLAYER_EYE_HEIGHT
}

#[inline]
pub fn eye_to_feet_for(eye_y: f32, sneaking: bool) -> f32 {
    eye_y
        - if sneaking {
            PLAYER_EYE_HEIGHT_SNEAK
        } else {
            PLAYER_EYE_HEIGHT
        }
}

#[inline]
pub fn feet_to_eye_for(feet_y: f32, sneaking: bool) -> f32 {
    feet_y
        + if sneaking {
            PLAYER_EYE_HEIGHT_SNEAK
        } else {
            PLAYER_EYE_HEIGHT
        }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerAabb {
    pub min_x: f32,
    pub min_y: f32,
    pub min_z: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub max_z: f32,
}

impl PlayerAabb {
    pub fn from_feet(x: f32, feet_y: f32, z: f32, sneaking: bool) -> Self {
        let height = if sneaking {
            PLAYER_AABB_SNEAK_HEIGHT
        } else {
            PLAYER_AABB_HEIGHT
        };
        Self {
            min_x: x - PLAYER_AABB_HALF_WIDTH,
            min_y: feet_y,
            min_z: z - PLAYER_AABB_HALF_WIDTH,
            max_x: x + PLAYER_AABB_HALF_WIDTH,
            max_y: feet_y + height,
            max_z: z + PLAYER_AABB_HALF_WIDTH,
        }
    }

    pub fn intersects_solid(&self, world: &ChunkStore) -> bool {
        let min_bx = (self.min_x + AABB_EPS).floor() as i32;
        let max_bx = (self.max_x - AABB_EPS).floor() as i32;
        let min_by = (self.min_y + AABB_EPS).floor() as i32 - 1;
        let max_by = (self.max_y - AABB_EPS).floor() as i32;
        let min_bz = (self.min_z + AABB_EPS).floor() as i32;
        let max_bz = (self.max_z - AABB_EPS).floor() as i32;

        for by in min_by..=max_by {
            for bx in min_bx..=max_bx {
                for bz in min_bz..=max_bz {
                    for box_part in block_collision_boxes_for_id(world, bx, by, bz) {
                        if box_part.intersects_player(self, bx, by, bz) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// Devuelve `true` si cualquier esquina/celda bajo la base AABB apoya sobre una caja AABB sólida.
    pub fn is_on_ground(&self, world: &ChunkStore) -> bool {
        let probe_y = (self.min_y - 0.02).floor() as i32;
        let min_bx = (self.min_x + AABB_EPS).floor() as i32;
        let max_bx = (self.max_x - AABB_EPS).floor() as i32;
        let min_bz = (self.min_z + AABB_EPS).floor() as i32;
        let max_bz = (self.max_z - AABB_EPS).floor() as i32;

        for by in [probe_y, self.min_y.floor() as i32] {
            for bx in min_bx..=max_bx {
                for bz in min_bz..=max_bz {
                    for box_part in block_collision_boxes_for_id(world, bx, by, bz) {
                        let top = by as f32 + box_part.max_y;
                        let horiz_overlap = self.max_x - AABB_EPS > bx as f32 + box_part.min_x
                            && self.min_x + AABB_EPS < bx as f32 + box_part.max_x
                            && self.max_z - AABB_EPS > bz as f32 + box_part.min_z
                            && self.min_z + AABB_EPS < bz as f32 + box_part.max_z;
                        if horiz_overlap && (self.min_y - top).abs() <= 0.05 {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// Devuelve el techo sólido más alto debajo de `max_feet_y` dentro de la huella XZ de la AABB.
    pub fn supporting_floor_y(&self, world: &ChunkStore, max_feet_y: f32) -> Option<f32> {
        let min_bx = (self.min_x + AABB_EPS).floor() as i32;
        let max_bx = (self.max_x - AABB_EPS).floor() as i32;
        let min_bz = (self.min_z + AABB_EPS).floor() as i32;
        let max_bz = (self.max_z - AABB_EPS).floor() as i32;
        let start_by = (max_feet_y - AABB_EPS).floor() as i32;
        let min_by = (VOID_Y_LIMIT as i32).min(start_by);

        let mut best_top: Option<f32> = None;
        for by in (min_by..=start_by).rev() {
            for bx in min_bx..=max_bx {
                for bz in min_bz..=max_bz {
                    for box_part in block_collision_boxes_for_id(world, bx, by, bz) {
                        let horiz_overlap = self.max_x - AABB_EPS > bx as f32 + box_part.min_x
                            && self.min_x + AABB_EPS < bx as f32 + box_part.max_x
                            && self.max_z - AABB_EPS > bz as f32 + box_part.min_z
                            && self.min_z + AABB_EPS < bz as f32 + box_part.max_z;
                        if horiz_overlap {
                            let top = by as f32 + box_part.max_y;
                            if top <= max_feet_y + 0.05 {
                                best_top = Some(best_top.map_or(top, |b| b.max(top)));
                            }
                        }
                    }
                }
            }
            if best_top.is_some() {
                return best_top;
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PlayerPhysicsState {
    pub initialized: bool,
    pub feet_y: f32,
    pub vy: f32,
    pub grounded: bool,
    pub prev_jump_held: bool,
    pub fall_distance: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct MovementInput {
    pub prev_x: f32,
    pub prev_z: f32,
    pub x: f32,
    pub eye_y: f32,
    pub z: f32,
    pub jump_held: bool,
    pub sneaking: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MovementResolution {
    pub x: f32,
    pub eye_y: f32,
    pub z: f32,
    pub delta_x: f32,
    pub delta_y: f32,
    pub delta_z: f32,
    pub on_ground: bool,
    pub needs_correction: bool,
    pub fall_damage: f32,
}

/// Flanco ascendente del salto: evita impulsos repetidos mientras el botón está pulsado.
#[inline]
pub fn is_jump_edge(held: bool, prev_held: bool) -> bool {
    held && !prev_held
}

/// Intenta resolver un desplazamiento en un eje horizontal, permitiendo escalón automático `<= 0.6`.
fn try_step_horizontal(
    world: &ChunkStore,
    x: f32,
    feet_y: f32,
    z: f32,
    sneaking: bool,
) -> Option<f32> {
    let aabb = PlayerAabb::from_feet(x, feet_y, z, sneaking);
    if !aabb.intersects_solid(world) {
        return Some(feet_y);
    }
    // Intentar escalón automático hasta PLAYER_STEP_HEIGHT (0.6).
    let stepped_y = (feet_y + PLAYER_STEP_HEIGHT).floor();
    if stepped_y - feet_y <= PLAYER_STEP_HEIGHT + 0.01 {
        let stepped = PlayerAabb::from_feet(x, stepped_y, z, sneaking);
        if !stepped.intersects_solid(world) {
            return Some(stepped_y);
        }
    }
    None
}

/// Ejecuta un tick de física Bedrock + colisión AABB separada por ejes (`Y -> X -> Z`).
pub fn step_player_movement(
    world: &ChunkStore,
    state: &mut PlayerPhysicsState,
    input: MovementInput,
) -> MovementResolution {
    // 0. Guard contra NaN / Inf (evita DoS por bucles i32::MAX y envenenamiento de estado).
    if !input.x.is_finite()
        || !input.eye_y.is_finite()
        || !input.z.is_finite()
        || !input.prev_x.is_finite()
        || !input.prev_z.is_finite()
    {
        let safe_x = if input.prev_x.is_finite() {
            input.prev_x
        } else {
            0.0
        };
        let safe_z = if input.prev_z.is_finite() {
            input.prev_z
        } else {
            0.0
        };
        let safe_y = if state.feet_y.is_finite() {
            state.feet_y
        } else {
            64.0
        };
        state.feet_y = safe_y;
        state.vy = 0.0;
        return MovementResolution {
            x: safe_x,
            eye_y: feet_to_eye_for(safe_y, input.sneaking),
            z: safe_z,
            delta_x: 0.0,
            delta_y: 0.0,
            delta_z: 0.0,
            on_ground: state.grounded,
            needs_correction: true,
            fall_damage: 0.0,
        };
    }

    let client_feet_y = eye_to_feet_for(input.eye_y, input.sneaking);
    let jump_edge = is_jump_edge(input.jump_held, state.prev_jump_held);
    state.prev_jump_held = input.jump_held;

    if !state.initialized {
        state.initialized = true;
        state.feet_y = client_feet_y;
        state.vy = 0.0;
        state.grounded = PlayerAabb::from_feet(input.x, client_feet_y, input.z, input.sneaking)
            .is_on_ground(world);
    }

    let prev_feet_y = state.feet_y;
    let was_grounded = state.grounded;

    // 1. Eje Y: física Bedrock (gravedad 0.08 + drag vertical 0.98), modificadores de bloque y soporte AABB.
    let env_mod = block_physics_modifier(world, input.prev_x, state.feet_y, input.prev_z);
    let mut jumped_this_tick = false;
    if env_mod.climbable {
        state.vy = if input.jump_held {
            0.20
        } else if input.sneaking {
            0.0
        } else {
            -0.15
        };
        state.feet_y += state.vy;
        state.grounded = false;
        state.fall_distance = 0.0;
    } else if env_mod.in_water {
        if input.jump_held {
            state.vy = (state.vy + 0.04).clamp(-0.20, 0.25);
        } else {
            state.vy = ((state.vy - 0.02) * 0.80).clamp(-0.35, 0.25);
        }
        state.feet_y += state.vy;
        state.grounded = false;
        state.fall_distance = 0.0;
    } else {
        if jump_edge && state.grounded {
            state.vy = JUMP_VELOCITY;
            state.grounded = false;
            state.fall_distance = 0.0;
            jumped_this_tick = true;
        }

        if jumped_this_tick && (client_feet_y - state.feet_y).abs() <= 0.05 {
            // El cliente envió el flanco de salto antes de mover Y en este tick.
        } else if !state.grounded || state.vy > 0.0 {
            state.feet_y += state.vy;
            state.vy = ((state.vy - GRAVITY) * VERTICAL_DRAG).max(TERMINAL_VELOCITY);
            if env_mod.honey_drag {
                state.vy = state.vy.max(-0.13);
            }
        }
    }

    // Colisión con techo si sube (vy > 0)
    if state.vy > 0.0 {
        let head_aabb =
            PlayerAabb::from_feet(input.prev_x, state.feet_y, input.prev_z, input.sneaking);
        if head_aabb.intersects_solid(world) {
            state.feet_y = prev_feet_y;
            state.vy = 0.0;
        }
    }

    // Colisión vertical hacia abajo con el suelo bajo la huella AABB.
    let vert_aabb = PlayerAabb::from_feet(input.prev_x, state.feet_y, input.prev_z, input.sneaking);
    if state.vy <= 0.0 {
        if let Some(floor_y) = vert_aabb.supporting_floor_y(world, state.feet_y + 0.05) {
            if state.feet_y <= floor_y + 0.02 {
                state.feet_y = floor_y;
                state.vy = 0.0;
                state.grounded = true;
            } else {
                state.grounded = false;
            }
        } else {
            state.grounded = false;
        }
    }

    // 2. Ejes horizontales separados: X luego Z (con escalón automático <= 0.6).
    let check_y = if client_feet_y >= VOID_Y_LIMIT
        && (state.feet_y - client_feet_y).abs() <= CORRECTION_TOLERANCE
    {
        client_feet_y
    } else {
        state.feet_y
    };

    let raw_dx = input.x - input.prev_x;
    let raw_dz = input.z - input.prev_z;
    let horiz_dist = raw_dx.hypot(raw_dz);
    let speed_exceeded = horiz_dist > MAX_HORIZ_DELTA_PER_TICK;
    let target_x = if speed_exceeded {
        input.prev_x
    } else {
        input.x
    };
    let target_z = if speed_exceeded {
        input.prev_z
    } else {
        input.z
    };

    let (resolved_x, x_blocked, y_after_x) = if let Some(ny) =
        try_step_horizontal(world, target_x, check_y, input.prev_z, input.sneaking)
    {
        (target_x, false, ny)
    } else {
        (input.prev_x, true, check_y)
    };

    let (resolved_z, z_blocked, y_after_xz) = if let Some(ny) =
        try_step_horizontal(world, resolved_x, y_after_x, target_z, input.sneaking)
    {
        (target_z, false, ny)
    } else {
        (input.prev_z, true, y_after_x)
    };

    // Actualizar estado grounded en la nueva posición XZ.
    let final_aabb = PlayerAabb::from_feet(resolved_x, y_after_xz, resolved_z, input.sneaking);
    let on_ground_at_resolved = final_aabb.is_on_ground(world);
    if state.vy <= 0.0 && on_ground_at_resolved {
        state.grounded = true;
        state.vy = 0.0;
        state.feet_y = y_after_xz;
    } else if !on_ground_at_resolved && state.grounded {
        // Salió del borde o se rompió el bloque bajo sus pies: empieza a caer.
        state.grounded = false;
    }

    // 3. Política de corrección sin rubber-banding.
    let client_aabb = PlayerAabb::from_feet(resolved_x, client_feet_y, resolved_z, input.sneaking);
    let client_penetrating = client_aabb.intersects_solid(world);
    let void_fall = client_feet_y < VOID_Y_LIMIT;
    let vertical_desync = (state.feet_y - client_feet_y).abs() > CORRECTION_TOLERANCE;

    let needs_correction = speed_exceeded
        || x_blocked
        || z_blocked
        || void_fall
        || client_penetrating
        || vertical_desync;

    let out_feet_y = if void_fall {
        state.feet_y = state.feet_y.max(VOID_Y_LIMIT);
        state.feet_y
    } else if needs_correction {
        state.feet_y
    } else {
        if on_ground_at_resolved && !jumped_this_tick && state.vy <= 0.0 {
            state.feet_y = client_feet_y;
            state.vy = 0.0;
        } else if jumped_this_tick && client_feet_y > prev_feet_y {
            let observed_dy = (client_feet_y - prev_feet_y).clamp(0.0, JUMP_VELOCITY);
            state.feet_y = client_feet_y;
            state.vy = ((observed_dy - GRAVITY) * VERTICAL_DRAG).max(TERMINAL_VELOCITY);
        }
        client_feet_y
    };

    let mut fall_damage = 0.0f32;
    if !state.grounded && state.feet_y < prev_feet_y {
        state.fall_distance += prev_feet_y - state.feet_y;
    }
    if state.grounded && !was_grounded {
        if state.fall_distance > 3.0 {
            fall_damage = (state.fall_distance - 3.0).floor();
        }
        state.fall_distance = 0.0;
    } else if state.grounded {
        state.fall_distance = 0.0;
    }

    MovementResolution {
        x: resolved_x,
        eye_y: feet_to_eye_for(out_feet_y, input.sneaking),
        z: resolved_z,
        delta_x: if speed_exceeded || x_blocked {
            0.0
        } else {
            raw_dx
        },
        delta_y: state.vy,
        delta_z: if speed_exceeded || z_blocked {
            0.0
        } else {
            raw_dz
        },
        on_ground: state.grounded,
        needs_correction,
        fall_damage,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_world() -> ChunkStore {
        // air=0, stone=1, dirt=2
        ChunkStore::flat_for_test(0, 1, 2)
    }

    #[test]
    fn eye_feet_offset_on_grass_emits_zero_corrections() {
        let world = test_world();
        let mut state = PlayerPhysicsState::default();

        // Jugador parado sobre grass/dirt y=63 (superficie en 64.0) enviando ojos en 65.62.
        let res = step_player_movement(
            &world,
            &mut state,
            MovementInput {
                prev_x: 0.5,
                prev_z: 0.5,
                x: 0.5,
                eye_y: 65.62,
                z: 0.5,
                jump_held: false,
                sneaking: false,
            },
        );

        assert!((eye_to_feet(res.eye_y) - 64.0).abs() < 1e-4);
        assert!(res.on_ground);
        assert!(!res.needs_correction);
    }

    #[test]
    fn clean_jump_arc_produces_zero_rubber_band_corrections() {
        let world = test_world();
        let mut state = PlayerPhysicsState::default();

        // Tick inicial en suelo.
        let init = step_player_movement(
            &world,
            &mut state,
            MovementInput {
                prev_x: 0.5,
                prev_z: 0.5,
                x: 0.5,
                eye_y: 65.62,
                z: 0.5,
                jump_held: false,
                sneaking: false,
            },
        );
        assert!(!init.needs_correction);

        // Simulación del cliente con física Bedrock estándar (0.42 impulso, 0.08 gravedad, 0.98 drag).
        let mut client_feet_y = 64.0f32;
        let mut client_vy = JUMP_VELOCITY;
        let mut corrections = 0usize;

        for tick in 0..20 {
            let res = step_player_movement(
                &world,
                &mut state,
                MovementInput {
                    prev_x: 0.5,
                    prev_z: 0.5,
                    x: 0.5,
                    eye_y: feet_to_eye(client_feet_y),
                    z: 0.5,
                    jump_held: tick == 0,
                    sneaking: false,
                },
            );
            if res.needs_correction {
                corrections += 1;
            }
            client_feet_y += client_vy;
            client_vy = ((client_vy - GRAVITY) * VERTICAL_DRAG).max(TERMINAL_VELOCITY);
            if client_feet_y <= 64.0 {
                client_feet_y = 64.0;
                client_vy = 0.0;
            }
        }

        assert_eq!(
            corrections, 0,
            "el arco de salto limpio no debe disparar correcciones"
        );
    }

    #[test]
    fn aabb_edge_support_keeps_player_on_ground() {
        let mut world = test_world();
        // Dejamos sólido en x=0, z=0, y=63 y rompemos x=1, z=0, y=63 (aire).
        world.set_block(1, 63, 0, 0);

        // Centro en x=0.75 (sobre el bloque de aire x=1), pero AABB [0.45..1.05] aún pisa x=0.
        let aabb = PlayerAabb::from_feet(0.75, 64.0, 0.5, false);
        assert!(aabb.is_on_ground(&world));

        let mut state = PlayerPhysicsState::default();
        let res = step_player_movement(
            &world,
            &mut state,
            MovementInput {
                prev_x: 0.75,
                prev_z: 0.5,
                x: 0.75,
                eye_y: 65.62,
                z: 0.5,
                jump_held: false,
                sneaking: false,
            },
        );
        assert!(res.on_ground);
        assert!(!res.needs_correction);
    }

    #[test]
    fn lateral_wall_blocks_only_colliding_axis_and_broken_floor_allows_fall() {
        let mut world = test_world();
        // Pared sólida en x=1, y=64..65, z=0..=1.
        world.set_block(1, 64, 0, 1);
        world.set_block(1, 65, 0, 1);
        world.set_block(1, 64, 1, 1);
        world.set_block(1, 65, 1, 1);

        let mut state = PlayerPhysicsState::default();
        let _ = step_player_movement(
            &world,
            &mut state,
            MovementInput {
                prev_x: 0.5,
                prev_z: 0.5,
                x: 0.5,
                eye_y: 65.62,
                z: 0.5,
                jump_held: false,
                sneaking: false,
            },
        );

        // Intenta moverse hacia +X (contra pared) y +Z (libre).
        let res = step_player_movement(
            &world,
            &mut state,
            MovementInput {
                prev_x: 0.5,
                prev_z: 0.5,
                x: 0.9,
                eye_y: 65.62,
                z: 0.8,
                jump_held: false,
                sneaking: false,
            },
        );

        assert!(res.needs_correction);
        assert!(
            (res.x - 0.5).abs() < 1e-4,
            "X bloqueado debe mantenerse en prev_x"
        );
        assert!((res.z - 0.8).abs() < 1e-4, "Z libre debe avanzar");
        assert_eq!(res.delta_x, 0.0);
        assert!(
            (res.delta_z - 0.3).abs() < 1e-4,
            "delta_z libre debe preservarse"
        );

        // Romper el bloque bajo los pies en ChunkStore actualiza is_solid=false y permite caer.
        world.set_block(0, 63, 0, 0);
        assert!(!world.is_solid(0, 63, 0));

        let fall = step_player_movement(
            &world,
            &mut state,
            MovementInput {
                prev_x: 0.5,
                prev_z: 0.5,
                x: 0.5,
                eye_y: 65.62,
                z: 0.5,
                jump_held: false,
                sneaking: false,
            },
        );
        assert!(!fall.on_ground);
    }

    #[test]
    fn aabb_partial_boxes_slabs_stairs_fences_work() {
        let lower_slab = block_collision_boxes("minecraft:stone_slab", 0);
        assert_eq!(lower_slab.len(), 1);
        assert!((lower_slab[0].max_y - 0.5).abs() < 1e-4);

        let upper_slab = block_collision_boxes("minecraft:stone_slab", 1);
        assert!((upper_slab[0].min_y - 0.5).abs() < 1e-4);

        let stairs = block_collision_boxes("minecraft:oak_stairs", 0);
        assert_eq!(stairs.len(), 2);

        let fence = block_collision_boxes("minecraft:oak_fence", 0);
        assert!((fence[0].max_y - 1.5).abs() < 1e-4);

        let carpet = block_collision_boxes("minecraft:white_carpet", 0);
        assert!((carpet[0].max_y - 0.0625).abs() < 1e-4);

        let bed = block_collision_boxes("minecraft:bed", 0);
        assert!((bed[0].max_y - 0.5625).abs() < 1e-4);

        assert!(block_collision_boxes("minecraft:torch", 0).is_empty());
        assert!(block_collision_boxes("minecraft:water", 0).is_empty());

        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let slab_id = block_state_hash_nbtx_props("minecraft:stone_slab", &[]);
        world.set_block(2, 64, 2, slab_id);
        let standing_on_slab = PlayerAabb::from_feet(2.5, 64.5, 2.5, false);
        assert!(standing_on_slab.is_on_ground(&world));
        assert!(!standing_on_slab.intersects_solid(&world));

        let fence_id = block_state_hash_nbtx_props("minecraft:oak_fence", &[]);
        world.set_block(4, 64, 4, fence_id);
        let jumping_over_fence = PlayerAabb::from_feet(4.5, 65.2, 4.5, false);
        assert!(jumping_over_fence.intersects_solid(&world));
    }

    #[test]
    fn physics_ice_honey_ladder_and_water_swimming_work() {
        let mut world = ChunkStore::flat_for_test(0, 1, 2);
        let ice_id = block_state_hash_nbtx_props("minecraft:blue_ice", &[]);
        let honey_id = block_state_hash_nbtx_props("minecraft:honey_block", &[]);
        let ladder_id = block_state_hash_nbtx_props("minecraft:ladder", &[]);
        let water_id = block_state_hash_nbtx_props("minecraft:water", &[]);

        world.set_block(1, 63, 1, ice_id);
        assert!(block_physics_modifier(&world, 1.5, 64.0, 1.5).friction > 0.98);

        world.set_block(2, 63, 2, honey_id);
        assert!(block_physics_modifier(&world, 2.5, 64.0, 2.5).honey_drag);

        world.set_block(3, 64, 3, ladder_id);
        let mut ladder_state = PlayerPhysicsState {
            initialized: true,
            feet_y: 64.0,
            ..Default::default()
        };
        let climb = step_player_movement(
            &world,
            &mut ladder_state,
            MovementInput {
                prev_x: 3.5,
                prev_z: 3.5,
                x: 3.5,
                eye_y: feet_to_eye(64.2),
                z: 3.5,
                jump_held: true,
                sneaking: false,
            },
        );
        assert!(climb.eye_y > feet_to_eye(64.0));

        world.set_block(5, 64, 5, water_id);
        let mut water_state = PlayerPhysicsState {
            initialized: true,
            feet_y: 64.0,
            ..Default::default()
        };
        let swim = step_player_movement(
            &world,
            &mut water_state,
            MovementInput {
                prev_x: 5.5,
                prev_z: 5.5,
                x: 5.5,
                eye_y: feet_to_eye(64.04),
                z: 5.5,
                jump_held: true,
                sneaking: false,
            },
        );
        assert!(!swim.needs_correction);
    }
}
