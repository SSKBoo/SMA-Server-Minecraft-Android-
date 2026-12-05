use rstar::{RTree, RTreeObject, AABB};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ZoneKind {
    PlayerClaim,
    SafeHub,
    PvpArena,
    DungeonLock,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClaimRegion {
    pub id: u64,
    pub owner: String,
    pub kind: ZoneKind,
    pub dimension: i32,
    pub min: [i32; 3],
    pub max: [i32; 3],
    pub trusted: HashSet<String>,
}

impl RTreeObject for ClaimRegion {
    type Envelope = AABB<[i32; 3]>;

    fn envelope(&self) -> Self::Envelope {
        AABB::from_corners(self.min, self.max)
    }
}

/// Índice espacial `rstar::RTree` O(log N) para territorios, zonas PvP/SafeHub y permisos de construcción.
#[derive(Default)]
pub struct ClaimsIndex {
    next_id: u64,
    tree: RTree<ClaimRegion>,
}

impl ClaimsIndex {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            tree: RTree::new(),
        }
    }

    pub fn count(&self) -> usize {
        self.tree.size()
    }

    pub fn create_claim(
        &mut self,
        owner: &str,
        kind: ZoneKind,
        dimension: i32,
        min: [i32; 3],
        max: [i32; 3],
    ) -> Result<ClaimRegion, String> {
        let lo = [min[0].min(max[0]), min[1].min(max[1]), min[2].min(max[2])];
        let hi = [min[0].max(max[0]), min[1].max(max[1]), min[2].max(max[2])];
        let query = AABB::from_corners(lo, hi);

        if self
            .tree
            .locate_in_envelope_intersecting(&query)
            .any(|existing| existing.dimension == dimension)
        {
            return Err("el área solicitada se solapa con otro territorio protegido".to_string());
        }

        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        let region = ClaimRegion {
            id,
            owner: owner.to_string(),
            kind,
            dimension,
            min: lo,
            max: hi,
            trusted: HashSet::new(),
        };
        self.tree.insert(region.clone());
        Ok(region)
    }

    pub fn region_at(&self, dimension: i32, x: i32, y: i32, z: i32) -> Option<&ClaimRegion> {
        let pt = AABB::from_point([x, y, z]);
        self.tree
            .locate_in_envelope_intersecting(&pt)
            .find(|r| r.dimension == dimension)
    }

    pub fn can_modify_block(&self, actor: &str, dimension: i32, x: i32, y: i32, z: i32) -> bool {
        let Some(reg) = self.region_at(dimension, x, y, z) else {
            return true;
        };
        if reg.owner.eq_ignore_ascii_case(actor) || reg.trusted.contains(actor) {
            return true;
        }
        false
    }

    pub fn is_pvp_allowed(&self, dimension: i32, x: i32, y: i32, z: i32) -> bool {
        match self.region_at(dimension, x, y, z) {
            Some(r) => r.kind == ZoneKind::PvpArena,
            None => true,
        }
    }

    pub fn remove_claim_at(&mut self, actor: &str, dimension: i32, x: i32, y: i32, z: i32) -> bool {
        let Some(target) = self
            .region_at(dimension, x, y, z)
            .filter(|r| r.owner.eq_ignore_ascii_case(actor))
            .cloned()
        else {
            return false;
        };
        self.tree.remove(&target).is_some()
    }

    pub fn trust_player_at(
        &mut self,
        owner: &str,
        target_player: &str,
        dimension: i32,
        x: i32,
        y: i32,
        z: i32,
    ) -> bool {
        let Some(mut reg) = self
            .region_at(dimension, x, y, z)
            .filter(|r| r.owner.eq_ignore_ascii_case(owner))
            .cloned()
        else {
            return false;
        };
        self.tree.remove(&reg);
        reg.trusted.insert(target_player.to_string());
        self.tree.insert(reg);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rstar_claims_enforce_permissions_overlap_trust_and_pvp() {
        let mut claims = ClaimsIndex::new();
        let c = claims
            .create_claim(
                "Steve",
                ZoneKind::PlayerClaim,
                0,
                [-10, 0, -10],
                [10, 255, 10],
            )
            .unwrap();
        assert_eq!(c.owner, "Steve");
        assert!(claims.can_modify_block("Steve", 0, 0, 64, 0));
        assert!(!claims.can_modify_block("Griefer", 0, 0, 64, 0));
        assert!(!claims.is_pvp_allowed(0, 0, 64, 0));

        // Solapamiento rechazado
        assert!(claims
            .create_claim("Alex", ZoneKind::PlayerClaim, 0, [5, 0, 5], [20, 128, 20])
            .is_err());

        // Trust permite editar
        assert!(claims.trust_player_at("Steve", "Alex", 0, 0, 64, 0));
        assert!(claims.can_modify_block("Alex", 0, 0, 64, 0));

        // Zona PvP arena
        claims
            .create_claim("Server", ZoneKind::PvpArena, 0, [50, 0, 50], [80, 200, 80])
            .unwrap();
        assert!(claims.is_pvp_allowed(0, 65, 64, 65));
    }
}
