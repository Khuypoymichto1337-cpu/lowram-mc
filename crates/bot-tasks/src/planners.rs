//! Pure Wave 2 & Wave 3 task planners (zero I/O, deterministic, unit-tested).

use crate::{BlockPos, ChunkPos};
use std::collections::{BTreeMap, HashSet};

/// A single crafting recipe for the recursive [`CraftPlanner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    pub output_item: String,
    pub output_count: u32,
    pub requires_table: bool,
    pub ingredients: Vec<(String, u32)>,
}

/// Resolved crafting plan produced by [`CraftPlanner::plan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CraftPlan {
    /// Ordered steps from leaf ingredients up to the requested item.
    pub steps: Vec<CraftStep>,
    /// Raw items that have no recipe and must be gathered/withdrawn from storage.
    pub raw_materials: BTreeMap<String, u32>,
    pub needs_crafting_table: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CraftStep {
    pub item_id: String,
    pub crafts: u32,
    pub produced: u32,
    pub requires_table: bool,
}

/// Recursive recipe dependency resolver with cycle protection.
#[derive(Debug, Default)]
pub struct CraftPlanner {
    recipes: BTreeMap<String, Recipe>,
}

impl CraftPlanner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_recipe(&mut self, recipe: Recipe) {
        self.recipes.insert(recipe.output_item.clone(), recipe);
    }

    /// Resolve how many crafts and raw materials are needed for `count` of `item_id`.
    pub fn plan(&self, item_id: &str, count: u32) -> CraftPlan {
        let mut raw_materials = BTreeMap::new();
        let mut craft_totals: BTreeMap<String, u32> = BTreeMap::new();
        let mut step_order = Vec::new();
        let mut visiting = HashSet::new();
        let mut needs_crafting_table = false;

        self.resolve_rec(
            item_id,
            count,
            &mut visiting,
            &mut raw_materials,
            &mut craft_totals,
            &mut step_order,
            &mut needs_crafting_table,
        );

        let steps = step_order
            .into_iter()
            .filter_map(|id| {
                let recipe = self.recipes.get(&id)?;
                let crafts = *craft_totals.get(&id)?;
                Some(CraftStep {
                    item_id: id,
                    crafts,
                    produced: crafts * recipe.output_count,
                    requires_table: recipe.requires_table,
                })
            })
            .collect();

        CraftPlan {
            steps,
            raw_materials,
            needs_crafting_table,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_rec(
        &self,
        item_id: &str,
        needed: u32,
        visiting: &mut HashSet<String>,
        raw_materials: &mut BTreeMap<String, u32>,
        craft_totals: &mut BTreeMap<String, u32>,
        step_order: &mut Vec<String>,
        needs_crafting_table: &mut bool,
    ) {
        if needed == 0 {
            return;
        }
        let Some(recipe) = self.recipes.get(item_id) else {
            *raw_materials.entry(item_id.to_owned()).or_insert(0) += needed;
            return;
        };
        if !visiting.insert(item_id.to_owned()) {
            // Cycle guard: fall back to treating as raw input.
            *raw_materials.entry(item_id.to_owned()).or_insert(0) += needed;
            return;
        }

        let crafts = needed.div_ceil(recipe.output_count.max(1));
        if recipe.requires_table {
            *needs_crafting_table = true;
        }
        for (ing, qty) in &recipe.ingredients {
            self.resolve_rec(
                ing,
                qty * crafts,
                visiting,
                raw_materials,
                craft_totals,
                step_order,
                needs_crafting_table,
            );
        }

        visiting.remove(item_id);
        let entry = craft_totals.entry(item_id.to_owned()).or_insert(0);
        if *entry == 0 {
            step_order.push(item_id.to_owned());
        }
        *entry += crafts;
    }
}

/// Fuel calculator for furnace smelting tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuelType {
    Coal,
    Charcoal,
    BlazeRod,
    Planks,
}

impl FuelType {
    /// Items smelted per single fuel unit (vanilla ratios).
    pub const fn items_per_unit(self) -> u32 {
        match self {
            Self::Coal | Self::Charcoal => 8,
            Self::BlazeRod => 12,
            Self::Planks => 1,
        }
    }

    pub fn units_needed(self, items_to_smelt: u32) -> u32 {
        items_to_smelt.div_ceil(self.items_per_unit())
    }
}

/// A horizontal rectangular work zone assigned to one bot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkZone {
    pub worker_index: usize,
    pub min: BlockPos,
    pub max: BlockPos,
}

impl WorkZone {
    pub fn primary_chunk(&self) -> ChunkPos {
        self.min.chunk()
    }
}

/// Partition an X/Z rectangular farm or tree plot across `worker_count` bots without overlap.
pub fn partition_farm_area(min: BlockPos, max: BlockPos, worker_count: usize) -> Vec<WorkZone> {
    let min_x = min.x.min(max.x);
    let max_x = min.x.max(max.x);
    let min_y = min.y.min(max.y);
    let max_y = min.y.max(max.y);
    let min_z = min.z.min(max.z);
    let max_z = min.z.max(max.z);

    let width = (max_x - min_x + 1) as usize;
    let workers = worker_count.max(1).min(width);
    let base = width / workers;
    let rem = width % workers;

    let mut zones = Vec::with_capacity(workers);
    let mut cursor_x = min_x;
    for i in 0..workers {
        let span = base + usize::from(i < rem);
        let end_x = cursor_x + span as i32 - 1;
        zones.push(WorkZone {
            worker_index: i,
            min: BlockPos::new(cursor_x, min_y, min_z),
            max: BlockPos::new(end_x, max_y, max_z),
        });
        cursor_x = end_x + 1;
    }
    zones
}

/// Bottom-to-top horizontal slice assigned to a builder squad member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchematicSlice {
    pub y: i32,
    pub zones: Vec<WorkZone>,
}

/// Build bottom-to-top horizontal slices from `origin` with `(width, height, depth)`,
/// dividing each Y-layer across `builder_count` bots so they never overwrite each other.
pub fn plan_schematic_slices(
    origin: BlockPos,
    width: i32,
    height: i32,
    depth: i32,
    builder_count: usize,
) -> Vec<SchematicSlice> {
    if width <= 0 || height <= 0 || depth <= 0 {
        return Vec::new();
    }
    let max_x = origin.x + width - 1;
    let max_z = origin.z + depth - 1;
    (0..height)
        .map(|dy| {
            let y = origin.y + dy;
            let zones = partition_farm_area(
                BlockPos::new(origin.x, y, origin.z),
                BlockPos::new(max_x, y, max_z),
                builder_count,
            );
            SchematicSlice { y, zones }
        })
        .collect()
}

/// Guard patrol helper checking whether an entity position lies within defense radius.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuardZone {
    pub anchor: BlockPos,
    pub radius: i32,
}

impl GuardZone {
    pub fn contains(&self, pos: BlockPos) -> bool {
        let dx = i64::from(pos.x - self.anchor.x);
        let dy = i64::from(pos.y - self.anchor.y);
        let dz = i64::from(pos.z - self.anchor.z);
        let r = i64::from(self.radius.max(0));
        dx * dx + dy * dy + dz * dz <= r * r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recursive_craft_planner_computes_raw_materials_and_table() {
        let mut planner = CraftPlanner::new();
        planner.add_recipe(Recipe {
            output_item: "minecraft:oak_planks".into(),
            output_count: 4,
            requires_table: false,
            ingredients: vec![("minecraft:oak_log".into(), 1)],
        });
        planner.add_recipe(Recipe {
            output_item: "minecraft:stick".into(),
            output_count: 4,
            requires_table: false,
            ingredients: vec![("minecraft:oak_planks".into(), 2)],
        });
        planner.add_recipe(Recipe {
            output_item: "minecraft:iron_pickaxe".into(),
            output_count: 1,
            requires_table: true,
            ingredients: vec![
                ("minecraft:iron_ingot".into(), 3),
                ("minecraft:stick".into(), 2),
            ],
        });

        let plan = planner.plan("minecraft:iron_pickaxe", 2);
        assert!(plan.needs_crafting_table);
        assert_eq!(plan.raw_materials.get("minecraft:iron_ingot"), Some(&6));
        assert_eq!(plan.raw_materials.get("minecraft:oak_log"), Some(&1));
        assert_eq!(plan.steps.last().unwrap().item_id, "minecraft:iron_pickaxe");
    }

    #[test]
    fn fuel_calculator_matches_vanilla_ratios() {
        assert_eq!(FuelType::Coal.units_needed(17), 3);
        assert_eq!(FuelType::BlazeRod.units_needed(24), 2);
    }

    #[test]
    fn partitions_farm_and_schematic_without_overlap() {
        let zones = partition_farm_area(BlockPos::new(0, 64, 0), BlockPos::new(9, 64, 5), 3);
        assert_eq!(zones.len(), 3);
        assert_eq!(zones[0].min.x, 0);
        assert_eq!(zones[0].max.x, 3);
        assert_eq!(zones[1].min.x, 4);
        assert_eq!(zones[1].max.x, 6);
        assert_eq!(zones[2].min.x, 7);
        assert_eq!(zones[2].max.x, 9);

        let slices = plan_schematic_slices(BlockPos::new(0, 64, 0), 8, 3, 8, 2);
        assert_eq!(slices.len(), 3);
        assert_eq!(slices[0].y, 64);
        assert_eq!(slices[2].y, 66);
        assert_eq!(slices[0].zones.len(), 2);
    }

    #[test]
    fn guard_zone_checks_sphere_distance() {
        let gz = GuardZone {
            anchor: BlockPos::new(0, 64, 0),
            radius: 10,
        };
        assert!(gz.contains(BlockPos::new(6, 64, 8)));
        assert!(!gz.contains(BlockPos::new(10, 64, 5)));
    }
}
