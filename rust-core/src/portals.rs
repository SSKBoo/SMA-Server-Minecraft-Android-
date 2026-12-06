use crate::dimensions::DimensionId;
use crate::world::ChunkStore;

/// Escala 8:1 entre Overworld y Nether.
pub fn scale_portal_coords(
    from: DimensionId,
    to: DimensionId,
    x: i32,
    y: i32,
    z: i32,
) -> (i32, i32, i32) {
    match (from, to) {
        (DimensionId::Overworld, DimensionId::Nether) => {
            (x.div_euclid(8), y.clamp(4, 120), z.div_euclid(8))
        }
        (DimensionId::Nether, DimensionId::Overworld) => {
            (x.saturating_mul(8), y.clamp(4, 250), z.saturating_mul(8))
        }
        (_, DimensionId::TheEnd) => (0, 64, 0),
        _ => (x, y, z),
    }
}

/// Detecta si alrededor de `(ix, iy, iz)` existe un marco rectangular de `obsidian_id` (>= 4×5 exterior, >= 2×3 interior)
/// y rellena el interior con `portal_id`. Devuelve las posiciones encendidas.
pub fn try_light_nether_portal(
    store: &mut ChunkStore,
    ix: i32,
    iy: i32,
    iz: i32,
    obsidian_id: u32,
    portal_id: u32,
) -> Vec<(i32, i32, i32)> {
    // Probar orientación en eje X (z constante) o eje Z (x constante)
    for along_x in [true, false] {
        if let Some(lit) = try_light_axis(store, ix, iy, iz, obsidian_id, portal_id, along_x) {
            return lit;
        }
    }
    Vec::new()
}

fn try_light_axis(
    store: &mut ChunkStore,
    ix: i32,
    iy: i32,
    iz: i32,
    obsidian_id: u32,
    portal_id: u32,
    along_x: bool,
) -> Option<Vec<(i32, i32, i32)>> {
    let get = |s: &ChunkStore, du: i32, dy: i32| -> u32 {
        if along_x {
            s.get_block(ix + du, iy + dy, iz)
        } else {
            s.get_block(ix, iy + dy, iz + du)
        }
    };

    // Buscar bordes izquierdo/derecho e inferior/superior del hueco interior (máximo 6×6)
    let mut left = 0i32;
    while left > -6 && get(store, left - 1, 0) != obsidian_id {
        if store.is_solid(
            if along_x { ix + left - 1 } else { ix },
            iy,
            if along_x { iz } else { iz + left - 1 },
        ) {
            return None;
        }
        left -= 1;
    }
    let mut right = 0i32;
    while right < 6 && get(store, right + 1, 0) != obsidian_id {
        right += 1;
    }
    let width = right - left + 1;
    if !(2..=6).contains(&width) {
        return None;
    }

    let mut bottom = 0i32;
    while bottom > -6 && get(store, 0, bottom - 1) != obsidian_id {
        bottom -= 1;
    }
    let mut top = 0i32;
    while top < 6 && get(store, 0, top + 1) != obsidian_id {
        top += 1;
    }
    let height = top - bottom + 1;
    if !(3..=6).contains(&height) {
        return None;
    }

    // Validar marco de obsidiana (arriba, abajo, izquierda, derecha)
    for du in left..=right {
        if get(store, du, bottom - 1) != obsidian_id || get(store, du, top + 1) != obsidian_id {
            return None;
        }
    }
    for dy in bottom..=top {
        if get(store, left - 1, dy) != obsidian_id || get(store, right + 1, dy) != obsidian_id {
            return None;
        }
    }

    let mut lit = Vec::new();
    for du in left..=right {
        for dy in bottom..=top {
            let (wx, wy, wz) = if along_x {
                (ix + du, iy + dy, iz)
            } else {
                (ix, iy + dy, iz + du)
            };
            store.set_block(wx, wy, wz, portal_id);
            lit.push((wx, wy, wz));
        }
    }
    Some(lit)
}

/// Garantiza una plataforma segura de 3×3 en `(tx, ty - 1, tz)` con espacio libre de aire arriba.
pub fn ensure_safe_platform(store: &mut ChunkStore, tx: i32, ty: i32, tz: i32, floor_id: u32) {
    let air_id = store.air_id();
    for dx in -1..=1 {
        for dz in -1..=1 {
            store.set_block(tx + dx, ty - 1, tz + dz, floor_id);
            store.set_block(tx + dx, ty, tz + dz, air_id);
            store.set_block(tx + dx, ty + 1, tz + dz, air_id);
        }
    }
}

/// Devuelve las 9 coordenadas de chunk del anillo 3×3 centrado en `(tx, tz)` ordenadas por distancia radial.
pub fn prewarm_portal_ring_coords(tx: i32, tz: i32) -> Vec<(i32, i32)> {
    let base_cx = tx.div_euclid(16);
    let base_cz = tz.div_euclid(16);
    let mut coords = Vec::with_capacity(9);
    for dx in -1..=1 {
        for dz in -1..=1 {
            coords.push((base_cx + dx, base_cz + dz));
        }
    }
    coords.sort_by_key(|&(cx, cz)| {
        let rx = cx - base_cx;
        let rz = cz - base_cz;
        (rx * rx + rz * rz, rx.abs(), rz.abs())
    });
    coords
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nether_portal_lights_4x5_obsidian_frame_and_scales_8_to_1() {
        const OBSIDIAN: u32 = 49;
        const PORTAL: u32 = 90;
        let mut store = ChunkStore::flat_for_test(0, 1, 2);

        // Marco 4×5 en X = 0..=3, Y = 64..=68, Z = 5 (interior 2×3: X=1..=2, Y=65..=67)
        for x in 0..=3 {
            store.set_block(x, 64, 5, OBSIDIAN);
            store.set_block(x, 68, 5, OBSIDIAN);
        }
        for y in 64..=68 {
            store.set_block(0, y, 5, OBSIDIAN);
            store.set_block(3, y, 5, OBSIDIAN);
        }

        let lit = try_light_nether_portal(&mut store, 1, 65, 5, OBSIDIAN, PORTAL);
        assert_eq!(lit.len(), 6);
        assert_eq!(store.get_block(2, 67, 5), PORTAL);

        let nether_pos =
            scale_portal_coords(DimensionId::Overworld, DimensionId::Nether, 80, 64, -16);
        assert_eq!(nether_pos, (10, 64, -2));
        let back_ow = scale_portal_coords(DimensionId::Nether, DimensionId::Overworld, 10, 64, -2);
        assert_eq!(back_ow, (80, 64, -16));
    }
}
