//! Pure swarm coordination logic shared by both Tier 0 (Carpet) and Tier 1 (Azalea) bots.
//!
//! Includes:
//! - Wave 1–3 task definitions
//! - Spatial [`ReservationBoard`] so 20+ bots never fight over the same block/chest/entity
//! - [`ChunkBudgetTracker`] guarding server RAM against scattered bots loading too many chunks

pub mod planners;

pub use planners::{
    CraftPlan, CraftPlanner, CraftStep, FuelType, GuardZone, Recipe, SchematicSlice, WorkZone,
    partition_farm_area, plan_schematic_slices,
};

use std::collections::{HashMap, HashSet};

/// Integer block coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    pub const fn chunk(self) -> ChunkPos {
        ChunkPos {
            x: self.x.div_euclid(16),
            z: self.z.div_euclid(16),
        }
    }
}

/// Chunk coordinate (`block / 16` floored).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

/// Target that a bot can exclusively lease on the [`ReservationBoard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClaimKey {
    Block(BlockPos),
    Chest(BlockPos),
    Entity(u32),
    Chunk(ChunkPos),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Lease {
    owner: String,
    expires_at_tick: u64,
}

/// Cooperative lock table preventing multiple bots from colliding on the same resource.
#[derive(Debug, Default)]
pub struct ReservationBoard {
    leases: HashMap<ClaimKey, Lease>,
}

impl ReservationBoard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Attempt to claim `key` for `bot_id` until `current_tick + ttl_ticks`.
    /// Succeeds if unowned, expired, or already owned by the same bot.
    pub fn try_claim(
        &mut self,
        key: ClaimKey,
        bot_id: &str,
        current_tick: u64,
        ttl_ticks: u64,
    ) -> bool {
        if let Some(existing) = self.leases.get(&key)
            && existing.expires_at_tick > current_tick
            && existing.owner != bot_id
        {
            return false;
        }
        self.leases.insert(
            key,
            Lease {
                owner: bot_id.to_owned(),
                expires_at_tick: current_tick.saturating_add(ttl_ticks),
            },
        );
        true
    }

    /// Release all leases held by `bot_id`.
    pub fn release_bot(&mut self, bot_id: &str) {
        self.leases.retain(|_, lease| lease.owner != bot_id);
    }

    /// Remove expired leases.
    pub fn gc_expired(&mut self, current_tick: u64) {
        self.leases.retain(|_, lease| lease.expires_at_tick > current_tick);
    }

    pub fn active_count(&self) -> usize {
        self.leases.len()
    }
}

/// Tracks the union of chunks kept loaded by all active bots against a hard RAM-driven cap.
#[derive(Debug, Clone)]
pub struct ChunkBudgetTracker {
    pub view_distance: i32,
    pub max_unique_chunks: usize,
    bot_positions: HashMap<String, ChunkPos>,
}

impl ChunkBudgetTracker {
    pub fn new(view_distance: i32, max_unique_chunks: usize) -> Self {
        Self {
            view_distance: view_distance.max(0),
            max_unique_chunks,
            bot_positions: HashMap::new(),
        }
    }

    pub fn update_bot(&mut self, bot_id: impl Into<String>, pos: ChunkPos) {
        self.bot_positions.insert(bot_id.into(), pos);
    }

    pub fn remove_bot(&mut self, bot_id: &str) {
        self.bot_positions.remove(bot_id);
    }

    /// Count unique chunks loaded across all tracked bots (accounting for overlap).
    pub fn unique_loaded_chunks(&self) -> usize {
        let mut set = HashSet::new();
        for center in self.bot_positions.values() {
            for dx in -self.view_distance..=self.view_distance {
                for dz in -self.view_distance..=self.view_distance {
                    set.insert(ChunkPos {
                        x: center.x + dx,
                        z: center.z + dz,
                    });
                }
            }
        }
        set.len()
    }

    /// True when the union of loaded chunks exceeds `max_unique_chunks`.
    pub fn over_budget(&self) -> bool {
        self.unique_loaded_chunks() > self.max_unique_chunks
    }

    /// Check whether assigning `bot_id` to `target` stays inside the chunk budget.
    pub fn would_allow(&self, bot_id: &str, target: ChunkPos) -> bool {
        let mut sim = self.clone();
        sim.update_bot(bot_id, target);
        !sim.over_budget()
    }
}

/// Implementation wave for a task type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskWave {
    Wave1,
    Wave2,
    Wave3,
}

/// Complete worker bot task catalog across Waves 1–3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BotTask {
    // Wave 1: Navigation, AFK/chunk loading, mining, hauling
    Idle,
    Goto(BlockPos),
    Follow { target: String },
    AfkAction { action: String, interval_ticks: u32 },
    Mine { block_id: String, count: Option<u32> },
    Quarry { from: BlockPos, to: BlockPos, deposit_chest: Option<BlockPos> },
    Deposit { chest: BlockPos },
    Withdraw { item_id: String, count: u32, chest: BlockPos },
    SortStorage { zone_min: BlockPos, zone_max: BlockPos },

    // Wave 2: Farming, forestry, crafting, smelting, trading
    Farm { area_min: BlockPos, area_max: BlockPos },
    ChopTrees { area_min: BlockPos, area_max: BlockPos },
    Craft { item_id: String, count: u32 },
    Smelt { input_item: String, count: u32, furnace: BlockPos },
    TradeLoop { station: BlockPos },

    // Wave 3: Combat & schematic building
    Guard { anchor: BlockPos, radius: u32 },
    GrindMobFarm { stand_pos: BlockPos, interval_ticks: u32 },
    BuildSchematic { path: String, origin: BlockPos, slice_y: Option<i32> },
}

impl BotTask {
    pub const fn wave(&self) -> TaskWave {
        match self {
            Self::Idle
            | Self::Goto(_)
            | Self::Follow { .. }
            | Self::AfkAction { .. }
            | Self::Mine { .. }
            | Self::Quarry { .. }
            | Self::Deposit { .. }
            | Self::Withdraw { .. }
            | Self::SortStorage { .. } => TaskWave::Wave1,
            Self::Farm { .. }
            | Self::ChopTrees { .. }
            | Self::Craft { .. }
            | Self::Smelt { .. }
            | Self::TradeLoop { .. } => TaskWave::Wave2,
            Self::Guard { .. }
            | Self::GrindMobFarm { .. }
            | Self::BuildSchematic { .. } => TaskWave::Wave3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reservation_prevents_double_claim_and_respects_expiry() {
        let mut board = ReservationBoard::new();
        let block = ClaimKey::Block(BlockPos::new(10, 64, 10));

        assert!(board.try_claim(block, "miner_01", 0, 20));
        assert!(!board.try_claim(block, "miner_02", 5, 20));
        // Same owner can renew lease
        assert!(board.try_claim(block, "miner_01", 10, 20));
        // After expiry (tick 30), another bot may claim
        assert!(board.try_claim(block, "miner_02", 30, 20));
    }

    #[test]
    fn chunk_budget_rewards_colocation_and_blocks_scatter() {
        let mut tracker = ChunkBudgetTracker::new(4, 120);
        // 20 bots standing in the same chunk load only (2*4+1)^2 = 81 chunks
        for i in 0..20 {
            tracker.update_bot(format!("bot_{i}"), ChunkPos { x: 0, z: 0 });
        }
        assert_eq!(tracker.unique_loaded_chunks(), 81);
        assert!(!tracker.over_budget());

        // Sending a bot far away adds another 81 disjoint chunks -> exceeds 120 cap
        assert!(!tracker.would_allow("bot_0", ChunkPos { x: 100, z: 100 }));
        // Moving one chunk over stays comfortably inside budget
        assert!(tracker.would_allow("bot_0", ChunkPos { x: 1, z: 0 }));
    }
}
