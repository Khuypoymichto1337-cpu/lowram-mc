//! Shared-process 20+ bot Swarm Coordinator (Tier 0 Carpet + Tier 1 Azalea).
//!
//! Coordinates bot squads, spatial reservations, chunk-budget guarding, and
//! global per-tick A* pathfinding throttling so older Windows PCs never stall.

#[cfg(feature = "azalea-live")]
pub mod azalea_live;

use lowram_bot_ipc::{
    BotTarget, SwarmCommand, format_carpet_spawn, format_carpet_stop, format_carpet_task,
};
use lowram_bot_tasks::{BlockPos, BotTask, ChunkBudgetTracker, ChunkPos, ReservationBoard};
use lowram_core::BotTier;
use std::collections::BTreeMap;

/// Global per-tick pathfinding budget preventing 20+ bots from replanning simultaneously.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathBudget {
    pub max_plans_per_tick: u8,
    pub used_this_tick: u8,
}

impl PathBudget {
    pub fn new(max_plans_per_tick: u8) -> Self {
        Self {
            max_plans_per_tick: max_plans_per_tick.max(1),
            used_this_tick: 0,
        }
    }

    pub fn try_acquire(&mut self) -> bool {
        if self.used_this_tick < self.max_plans_per_tick {
            self.used_this_tick += 1;
            true
        } else {
            false
        }
    }

    pub fn reset_tick(&mut self) {
        self.used_this_tick = 0;
    }
}

/// Live state tracked for each bot in the swarm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotRecord {
    pub name: String,
    pub tier: BotTier,
    pub group: String,
    pub pos: BlockPos,
    pub task: BotTask,
}

impl BotRecord {
    pub fn estimated_ram_mb(&self) -> u32 {
        match self.tier {
            BotTier::Carpet => 10,
            BotTier::Azalea => 18,
        }
    }
}

/// Outcome returned after applying a [`SwarmCommand`] to the coordinator.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DispatchReport {
    pub affected_bots: Vec<String>,
    /// `/player ...` commands to forward to a Carpet-enabled server.
    pub carpet_commands: Vec<String>,
    pub warnings: Vec<String>,
}

/// Central coordinator driving Tier 0 Carpet anchors and Tier 1 Azalea workers.
#[derive(Debug)]
pub struct SwarmCoordinator {
    pub tick: u64,
    pub bots: BTreeMap<String, BotRecord>,
    pub reservations: ReservationBoard,
    pub chunk_budget: ChunkBudgetTracker,
    pub path_budget: PathBudget,
}

impl SwarmCoordinator {
    pub fn new(view_distance: i32, max_unique_chunks: usize, max_paths_per_tick: u8) -> Self {
        Self {
            tick: 0,
            bots: BTreeMap::new(),
            reservations: ReservationBoard::new(),
            chunk_budget: ChunkBudgetTracker::new(view_distance, max_unique_chunks),
            path_budget: PathBudget::new(max_paths_per_tick),
        }
    }

    /// Advance the coordinator tick and recycle expired leases + pathfinding budget.
    pub fn next_tick(&mut self) {
        self.tick = self.tick.saturating_add(1);
        self.reservations.gc_expired(self.tick);
        self.path_budget.reset_tick();
    }

    /// Total estimated RAM used by all active Azalea bots (Carpet lives inside server JVM).
    pub fn estimated_daemon_ram_mb(&self) -> u32 {
        self.bots
            .values()
            .filter(|b| b.tier == BotTier::Azalea)
            .map(BotRecord::estimated_ram_mb)
            .sum()
    }

    /// Execute a control-plane [`SwarmCommand`].
    pub fn apply(&mut self, cmd: SwarmCommand) -> DispatchReport {
        let mut report = DispatchReport::default();

        match cmd {
            SwarmCommand::Spawn {
                tier,
                group,
                count,
                prefix,
            } => {
                for i in 1..=count {
                    let name = format!("{prefix}_{i:02}");
                    if self.bots.contains_key(&name) {
                        continue;
                    }
                    let origin = BlockPos::new(0, 64, 0);
                    self.chunk_budget.update_bot(&name, origin.chunk());
                    if tier == BotTier::Carpet {
                        report.carpet_commands.push(format_carpet_spawn(&name));
                    }
                    self.bots.insert(
                        name.clone(),
                        BotRecord {
                            name: name.clone(),
                            tier,
                            group: group.clone(),
                            pos: origin,
                            task: BotTask::Idle,
                        },
                    );
                    report.affected_bots.push(name);
                }
            }
            SwarmCommand::Stop { target } => {
                let names = self.resolve_target(&target);
                for name in names {
                    if let Some(bot) = self.bots.remove(&name) {
                        self.reservations.release_bot(&name);
                        self.chunk_budget.remove_bot(&name);
                        if bot.tier == BotTier::Carpet {
                            report.carpet_commands.push(format_carpet_stop(&name));
                        }
                        report.affected_bots.push(name);
                    }
                }
            }
            SwarmCommand::AssignTask { target, task } => {
                let names = self.resolve_target(&target);
                for name in names {
                    if let Some(target_chunk) = task_target_chunk(&task)
                        && !self.chunk_budget.would_allow(&name, target_chunk)
                    {
                        report.warnings.push(format!(
                            "chunk-budget guard blocked '{name}' from moving to chunk ({}, {})",
                            target_chunk.x, target_chunk.z
                        ));
                        continue;
                    }
                    if let Some(bot) = self.bots.get_mut(&name) {
                        if let Some(c) = task_target_chunk(&task) {
                            self.chunk_budget.update_bot(&name, c);
                        }
                        if bot.tier == BotTier::Carpet
                            && let Some(cc) = format_carpet_task(&name, &task)
                        {
                            report.carpet_commands.push(cc);
                        }
                        bot.task = task.clone();
                        report.affected_bots.push(name);
                    }
                }
            }
            SwarmCommand::Status => {
                report.affected_bots = self.bots.keys().cloned().collect();
            }
        }

        report
    }

    fn resolve_target(&self, target: &BotTarget) -> Vec<String> {
        match target {
            BotTarget::Single(name) => {
                if self.bots.contains_key(name) {
                    vec![name.clone()]
                } else {
                    Vec::new()
                }
            }
            BotTarget::Group(group) => self
                .bots
                .values()
                .filter(|b| b.group.eq_ignore_ascii_case(group))
                .map(|b| b.name.clone())
                .collect(),
            BotTarget::All => self.bots.keys().cloned().collect(),
        }
    }
}

fn task_target_chunk(task: &BotTask) -> Option<ChunkPos> {
    match task {
        BotTask::Goto(p)
        | BotTask::Deposit { chest: p }
        | BotTask::Withdraw { chest: p, .. }
        | BotTask::Smelt { furnace: p, .. }
        | BotTask::TradeLoop { station: p }
        | BotTask::Guard { anchor: p, .. }
        | BotTask::GrindMobFarm { stand_pos: p, .. }
        | BotTask::BuildSchematic { origin: p, .. } => Some(p.chunk()),
        BotTask::Quarry { from, .. }
        | BotTask::Farm { area_min: from, .. }
        | BotTask::ChopTrees { area_min: from, .. }
        | BotTask::SortStorage { zone_min: from, .. } => Some(from.chunk()),
        BotTask::Idle | BotTask::Follow { .. } | BotTask::AfkAction { .. } | BotTask::Mine { .. } | BotTask::Craft { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawns_hybrid_20_bot_swarm_and_enforces_chunk_guard() {
        let mut coord = SwarmCoordinator::new(4, 120, 2);

        // 5 Tier 0 Carpet loaders + 15 Tier 1 Azalea workers = 20 bots
        let r1 = coord.apply(SwarmCommand::Spawn {
            tier: BotTier::Carpet,
            group: "loaders".into(),
            count: 5,
            prefix: "afk".into(),
        });
        assert_eq!(r1.affected_bots.len(), 5);
        assert_eq!(r1.carpet_commands.len(), 5);

        let r2 = coord.apply(SwarmCommand::Spawn {
            tier: BotTier::Azalea,
            group: "miners".into(),
            count: 15,
            prefix: "miner".into(),
        });
        assert_eq!(r2.affected_bots.len(), 15);
        assert_eq!(coord.bots.len(), 20);
        // Only Azalea bots count toward daemon RAM (15 * 18 MB = 270 MB)
        assert_eq!(coord.estimated_daemon_ram_mb(), 270);
        // All 20 co-located = 81 chunks
        assert_eq!(coord.chunk_budget.unique_loaded_chunks(), 81);

        // Trying to send a bot 1,600 blocks away trips chunk-budget guard
        let blocked = coord.apply(SwarmCommand::AssignTask {
            target: BotTarget::Single("miner_01".into()),
            task: BotTask::Goto(BlockPos::new(1600, 64, 1600)),
        });
        assert!(blocked.affected_bots.is_empty());
        assert_eq!(blocked.warnings.len(), 1);
    }

    #[test]
    fn path_budget_caps_concurrent_plans_per_tick() {
        let mut pb = PathBudget::new(2);
        assert!(pb.try_acquire());
        assert!(pb.try_acquire());
        assert!(!pb.try_acquire());
        pb.reset_tick();
        assert!(pb.try_acquire());
    }
}
