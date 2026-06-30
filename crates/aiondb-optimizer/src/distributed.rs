//! Optimizer rules for distributed query execution.
//!
//! When the cluster has multiple nodes, these rules transform local
//! query plans into distributed variants:
//! - Table scans -> distributed scans (fan-out across nodes)
//! - Aggregates -> partial/final aggregates (map-reduce)
//! - Hash joins -> broadcast hash joins (small side broadcast)

use aiondb_core::Value;
use aiondb_plan::{
    AggregateExpr, PhysicalPlan, ProjectionExpr, ResultField, ScanAccessPath, TypedExpr,
    TypedExprKind,
};

use crate::{physical_builder::estimate_plan_rows, predicate_pushdown::map_ordinals};

const BROADCAST_ROW_THRESHOLD: usize = 10_000;

fn literal_limit_rows(expr: &TypedExpr) -> Option<usize> {
    match &expr.kind {
        TypedExprKind::Literal(Value::Int(value)) => usize::try_from((*value).max(0)).ok(),
        TypedExprKind::Literal(Value::BigInt(value)) => usize::try_from((*value).max(0)).ok(),
        _ => None,
    }
}

fn limit_is_broadcast_small(limit: &Option<TypedExpr>) -> bool {
    limit
        .as_ref()
        .and_then(literal_limit_rows)
        .is_some_and(|rows| rows <= BROADCAST_ROW_THRESHOLD)
}

fn estimated_rows_are_broadcast_small(plan: &PhysicalPlan) -> bool {
    estimate_plan_rows(plan) <= BROADCAST_ROW_THRESHOLD as f64
}

fn is_hybrid_rooted_plan(plan: &PhysicalPlan) -> bool {
    match plan {
        PhysicalPlan::HybridFunctionScan { .. } => true,
        PhysicalPlan::ProjectSource { source, .. }
        | PhysicalPlan::AggregateSource { source, .. }
        | PhysicalPlan::CreateTableAs { source, .. }
        | PhysicalPlan::InsertSelect { source, .. } => is_hybrid_rooted_plan(source),
        _ => false,
    }
}

fn access_path_can_produce_small_broadcast_side(access_path: &ScanAccessPath) -> bool {
    match access_path {
        ScanAccessPath::SeqScan => false,
        ScanAccessPath::IndexOnlyScan { inner, .. } => {
            access_path_can_produce_small_broadcast_side(inner)
        }
        _ => true,
    }
}

/// Return `true` when the plan is a simple small-side node that is
/// suitable for broadcasting (e.g. `ProjectOnce`, `ProjectValues`,
/// or a `ProjectSource` over a small plan / with a small constant LIMIT).
fn is_small_plan(plan: &PhysicalPlan) -> bool {
    match plan {
        PhysicalPlan::ProjectOnce { .. } => true,
        PhysicalPlan::ProjectValues { rows, limit, .. } => {
            rows.len() <= BROADCAST_ROW_THRESHOLD || limit_is_broadcast_small(limit)
        }
        PhysicalPlan::ProjectSource { source, limit, .. } => {
            // A ProjectSource over a small plan, or with a small LIMIT.
            is_small_plan(source)
                || limit_is_broadcast_small(limit)
                || (is_hybrid_rooted_plan(source) && estimated_rows_are_broadcast_small(plan))
        }
        PhysicalPlan::AggregateSource { source, limit, .. } => {
            (is_hybrid_rooted_plan(source) && estimated_rows_are_broadcast_small(plan))
                || limit_is_broadcast_small(limit)
        }
        PhysicalPlan::ProjectTable { access_path, .. }
        | PhysicalPlan::LockingProjectTable { access_path, .. }
        | PhysicalPlan::Aggregate { access_path, .. } => {
            access_path_can_produce_small_broadcast_side(access_path)
                && estimated_rows_are_broadcast_small(plan)
        }
        PhysicalPlan::HybridFunctionScan { .. } => estimated_rows_are_broadcast_small(plan),
        _ => false,
    }
}

fn typed_key_exprs(keys: &[usize], fields: &[ResultField]) -> Vec<TypedExpr> {
    keys.iter()
        .map(|&ordinal| {
            let (data_type, nullable) = fields
                .get(ordinal)
                .map_or((aiondb_core::DataType::Int, false), |field| {
                    (field.data_type.clone(), field.nullable)
                });
            TypedExpr::column_ref(format!("key_{ordinal}"), ordinal, data_type, nullable)
        })
        .collect()
}

fn swap_join_ordinal(ordinal: usize, left_width: usize, right_width: usize) -> usize {
    if ordinal < left_width {
        ordinal.saturating_add(right_width)
    } else {
        ordinal.saturating_sub(left_width)
    }
}

fn remap_expr_for_swapped_join(
    expr: TypedExpr,
    left_width: usize,
    right_width: usize,
) -> TypedExpr {
    map_ordinals(expr, |ordinal| {
        swap_join_ordinal(ordinal, left_width, right_width)
    })
}

fn remap_projection_for_swapped_join(
    projection: ProjectionExpr,
    left_width: usize,
    right_width: usize,
) -> ProjectionExpr {
    ProjectionExpr {
        field: projection.field,
        expr: remap_expr_for_swapped_join(projection.expr, left_width, right_width),
    }
}

/// Extract output fields from a plan node's own outputs.
fn plan_output_fields(plan: &PhysicalPlan) -> Vec<ResultField> {
    plan.output_fields()
}

/// Rewrite a `ProjectTable` plan as a `DistributedScan` when multiple nodes
/// are available and the scan uses a sequential access path.
pub fn try_distribute_scan(plan: &PhysicalPlan, node_count: usize) -> Option<PhysicalPlan> {
    if node_count <= 1 {
        return None;
    }

    if let PhysicalPlan::ProjectTable {
        table_id,
        outputs,
        filter,
        order_by,
        limit,
        offset,
        distinct,
        distinct_on,
        access_path: ScanAccessPath::SeqScan,
        ..
    } = plan
    {
        if !order_by.is_empty()
            || limit.is_some()
            || offset.is_some()
            || *distinct
            || !distinct_on.is_empty()
        {
            return None;
        }
        // Identity scans (no explicit output projections) emit full storage
        // rows whose column count is only known at execution time. The
        // `DistributedScan` form materialises `output_fields` eagerly, so
        // distributing an identity scan would erase that width information
        // and break downstream operators that read it (e.g. equi-join key
        // validation and aggregate result metadata). Leave the original
        // `ProjectTable` in place for those cases.
        if outputs.is_empty() {
            return None;
        }

        let output_fields: Vec<ResultField> =
            outputs.iter().map(|output| output.field.clone()).collect();
        return Some(PhysicalPlan::DistributedScan {
            table_id: *table_id,
            outputs: outputs.clone(),
            filter: filter.clone(),
            output_fields,
            node_count,
        });
    }

    None
}

/// Rewrite an `Aggregate` plan as `FinalAggregate` over `PartialAggregate`
/// fragments when multiple nodes are available.
pub fn try_distribute_aggregate(plan: &PhysicalPlan, node_count: usize) -> Option<PhysicalPlan> {
    if node_count <= 1 {
        return None;
    }

    if let PhysicalPlan::Aggregate {
        table_id,
        group_by,
        aggregates,
        having,
        filter,
        order_by,
        limit,
        offset,
        access_path,
        ..
    } = plan
    {
        let aggregate_exprs: Vec<AggregateExpr> = aggregates
            .iter()
            .map(|agg| AggregateExpr {
                name: agg.field.name.clone(),
            })
            .collect();

        let output_fields: Vec<ResultField> =
            aggregates.iter().map(|agg| agg.field.clone()).collect();

        let partials: Vec<PhysicalPlan> = (0..node_count)
            .map(|_| PhysicalPlan::PartialAggregate {
                source: Box::new(PhysicalPlan::ProjectTable {
                    table_id: *table_id,
                    outputs: aggregates.clone(),
                    filter: filter.clone(),
                    order_by: Vec::new(),
                    limit: None,
                    offset: None,
                    distinct: false,
                    distinct_on: Vec::new(),
                    access_path: access_path.clone(),
                }),
                group_by: group_by.clone(),
                aggregates: aggregate_exprs.clone(),
                output_fields: output_fields.clone(),
            })
            .collect();

        return Some(PhysicalPlan::FinalAggregate {
            partials,
            group_by: group_by.clone(),
            aggregates: aggregate_exprs,
            having: having.clone(),
            output_fields,
            order_by: order_by.clone(),
            limit: limit.clone(),
            offset: offset.clone(),
        });
    }

    None
}

/// Rewrite a `HashJoin` as a `BroadcastHashJoin` when one side is
/// significantly smaller. The smaller side is broadcast to all nodes.
///
/// Heuristic: if the left side is a simple `ProjectOnce`/`ProjectValues`
/// (likely small), broadcast it; otherwise if right is simple, broadcast right.
pub fn try_distribute_hash_join(plan: &PhysicalPlan, node_count: usize) -> Option<PhysicalPlan> {
    if node_count <= 1 {
        return None;
    }

    if let PhysicalPlan::HashJoin {
        left,
        right,
        join_type,
        left_keys,
        right_keys,
        condition,
        outputs,
        ..
    } = plan
    {
        if *join_type != aiondb_plan::JoinType::Inner {
            return None;
        }

        let left_small = is_small_plan(left);
        let right_small = is_small_plan(right);
        let left_rows = left_small.then(|| estimate_plan_rows(left));
        let right_rows = right_small.then(|| estimate_plan_rows(right));

        let broadcast_right = match (left_rows, right_rows) {
            (Some(left_rows), Some(right_rows)) => right_rows < left_rows,
            (None, Some(_)) => true,
            _ => false,
        };
        let (broadcast, local) = if left_small {
            if broadcast_right {
                (right, left)
            } else {
                (left, right)
            }
        } else if right_small {
            (right, left)
        } else {
            return None;
        };

        let output_fields: Vec<ResultField> =
            outputs.iter().map(|output| output.field.clone()).collect();

        let left_fields = plan_output_fields(left);
        let right_fields = plan_output_fields(right);

        let (typed_left_keys, typed_right_keys, condition, outputs) = if broadcast_right {
            let remap_left_width = left_fields.len();
            let remap_right_width = right_fields.len();
            (
                typed_key_exprs(right_keys, &right_fields),
                typed_key_exprs(left_keys, &left_fields),
                condition.clone().map(|expr| {
                    remap_expr_for_swapped_join(expr, remap_left_width, remap_right_width)
                }),
                outputs
                    .iter()
                    .cloned()
                    .map(|projection| {
                        remap_projection_for_swapped_join(
                            projection,
                            remap_left_width,
                            remap_right_width,
                        )
                    })
                    .collect(),
            )
        } else {
            (
                typed_key_exprs(left_keys, &left_fields),
                typed_key_exprs(right_keys, &right_fields),
                condition.clone(),
                outputs.clone(),
            )
        };

        return Some(PhysicalPlan::BroadcastHashJoin {
            broadcast: broadcast.clone(),
            local: local.clone(),
            join_type: *join_type,
            left_keys: typed_left_keys,
            right_keys: typed_right_keys,
            condition,
            outputs,
            output_fields,
        });
    }

    None
}

/// Apply all distribution rules to a plan tree recursively.
/// Returns the original plan unchanged if no rule applies.
pub fn distribute_plan(plan: &PhysicalPlan, node_count: usize) -> PhysicalPlan {
    distribute_plan_with_partial_aggregates(plan, node_count, true)
}

/// Apply distribution rules while allowing the execution layer to disable
/// partial/final aggregate rewrites for topologies where the current aggregate
/// merge protocol is not yet safe.
pub fn distribute_plan_with_partial_aggregates(
    plan: &PhysicalPlan,
    node_count: usize,
    allow_partial_aggregates: bool,
) -> PhysicalPlan {
    if node_count <= 1 {
        return plan.clone();
    }

    if let Some(distributed) = try_distribute_scan(plan, node_count) {
        return distributed;
    }
    if allow_partial_aggregates {
        if let Some(distributed) = try_distribute_aggregate(plan, node_count) {
            return distributed;
        }
    }
    if let Some(distributed) = try_distribute_hash_join(plan, node_count) {
        return distributed;
    }

    // Recurse into wrapper plan nodes.
    match plan {
        PhysicalPlan::ProjectSource {
            source,
            outputs,
            filter,
            order_by,
            limit,
            offset,
            distinct,
            distinct_on,
        } => {
            let distributed_source = distribute_plan_with_partial_aggregates(
                source,
                node_count,
                allow_partial_aggregates,
            );
            if distributed_source != **source {
                return PhysicalPlan::ProjectSource {
                    source: Box::new(distributed_source),
                    outputs: outputs.clone(),
                    filter: filter.clone(),
                    order_by: order_by.clone(),
                    limit: limit.clone(),
                    offset: offset.clone(),
                    distinct: *distinct,
                    distinct_on: distinct_on.clone(),
                };
            }
        }
        PhysicalPlan::AggregateSource {
            source,
            group_by,
            grouping_sets,
            aggregates,
            having,
            filter,
            order_by,
            limit,
            offset,
            distinct,
            distinct_on,
        } => {
            let distributed_source = distribute_plan_with_partial_aggregates(
                source,
                node_count,
                allow_partial_aggregates,
            );
            if distributed_source != **source {
                return PhysicalPlan::AggregateSource {
                    source: Box::new(distributed_source),
                    group_by: group_by.clone(),
                    grouping_sets: grouping_sets.clone(),
                    aggregates: aggregates.clone(),
                    having: having.clone(),
                    filter: filter.clone(),
                    order_by: order_by.clone(),
                    limit: limit.clone(),
                    offset: offset.clone(),
                    distinct: *distinct,
                    distinct_on: distinct_on.clone(),
                };
            }
        }
        PhysicalPlan::HashJoin {
            left,
            right,
            join_type,
            left_keys,
            right_keys,
            condition,
            outputs,
            filter,
            order_by,
            limit,
            offset,
            distinct,
            distinct_on,
        } => {
            let dist_left =
                distribute_plan_with_partial_aggregates(left, node_count, allow_partial_aggregates);
            let dist_right = distribute_plan_with_partial_aggregates(
                right,
                node_count,
                allow_partial_aggregates,
            );
            if dist_left != **left || dist_right != **right {
                return PhysicalPlan::HashJoin {
                    left: Box::new(dist_left),
                    right: Box::new(dist_right),
                    join_type: *join_type,
                    left_keys: left_keys.clone(),
                    right_keys: right_keys.clone(),
                    condition: condition.clone(),
                    outputs: outputs.clone(),
                    filter: filter.clone(),
                    order_by: order_by.clone(),
                    limit: limit.clone(),
                    offset: offset.clone(),
                    distinct: *distinct,
                    distinct_on: distinct_on.clone(),
                };
            }
        }
        PhysicalPlan::NestedLoopJoin {
            left,
            right,
            join_type,
            condition,
            outputs,
            filter,
            order_by,
            limit,
            offset,
            distinct,
            distinct_on,
        } => {
            let dist_left =
                distribute_plan_with_partial_aggregates(left, node_count, allow_partial_aggregates);
            let dist_right = distribute_plan_with_partial_aggregates(
                right,
                node_count,
                allow_partial_aggregates,
            );
            if dist_left != **left || dist_right != **right {
                return PhysicalPlan::NestedLoopJoin {
                    left: Box::new(dist_left),
                    right: Box::new(dist_right),
                    join_type: *join_type,
                    condition: condition.clone(),
                    outputs: outputs.clone(),
                    filter: filter.clone(),
                    order_by: order_by.clone(),
                    limit: limit.clone(),
                    offset: offset.clone(),
                    distinct: *distinct,
                    distinct_on: distinct_on.clone(),
                };
            }
        }
        PhysicalPlan::MergeJoin {
            left,
            right,
            join_type,
            left_keys,
            right_keys,
            residual,
            outputs,
            filter,
            order_by,
            limit,
            offset,
            distinct,
            distinct_on,
        } => {
            let dist_left =
                distribute_plan_with_partial_aggregates(left, node_count, allow_partial_aggregates);
            let dist_right = distribute_plan_with_partial_aggregates(
                right,
                node_count,
                allow_partial_aggregates,
            );
            if dist_left != **left || dist_right != **right {
                return PhysicalPlan::MergeJoin {
                    left: Box::new(dist_left),
                    right: Box::new(dist_right),
                    join_type: *join_type,
                    left_keys: left_keys.clone(),
                    right_keys: right_keys.clone(),
                    residual: residual.clone(),
                    outputs: outputs.clone(),
                    filter: filter.clone(),
                    order_by: order_by.clone(),
                    limit: limit.clone(),
                    offset: offset.clone(),
                    distinct: *distinct,
                    distinct_on: distinct_on.clone(),
                };
            }
        }
        _ => {}
    }

    plan.clone()
}

#[cfg(test)]
#[path = "distributed_tests.rs"]
mod tests;
