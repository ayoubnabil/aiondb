use super::*;
use aiondb_core::{DataType, RelationId, Value};
use aiondb_plan::{JoinType, ProjectionExpr, ResultField};

fn make_result_field(name: &str, dt: DataType, nullable: bool) -> ResultField {
    ResultField {
        name: name.to_string(),
        data_type: dt,
        text_type_modifier: None,
        nullable,
    }
}

fn make_projection(name: &str, ordinal: usize, dt: DataType) -> ProjectionExpr {
    ProjectionExpr {
        field: make_result_field(name, dt.clone(), false),
        expr: TypedExpr::column_ref(name, ordinal, dt, false),
    }
}

fn make_seq_scan_plan(table_id: RelationId) -> PhysicalPlan {
    PhysicalPlan::ProjectTable {
        table_id,
        outputs: vec![
            make_projection("id", 0, DataType::Int),
            make_projection("name", 1, DataType::Text),
        ],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
        access_path: ScanAccessPath::SeqScan,
    }
}

fn make_aggregate_plan(table_id: RelationId) -> PhysicalPlan {
    PhysicalPlan::Aggregate {
        table_id,
        group_by: vec![TypedExpr::column_ref(
            "department",
            0,
            DataType::Text,
            false,
        )],
        grouping_sets: Vec::new(),
        aggregates: vec![make_projection("count", 0, DataType::BigInt)],
        having: None,
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
        access_path: ScanAccessPath::SeqScan,
    }
}

// -----------------------------------------------------------------
// Scan distribution
// -----------------------------------------------------------------

#[test]
fn scan_distributed_with_three_nodes() {
    let plan = make_seq_scan_plan(RelationId::new(1));
    let result = try_distribute_scan(&plan, 3);
    assert!(result.is_some(), "expected scan to be distributed");

    let distributed = result.unwrap();
    if let PhysicalPlan::DistributedScan {
        table_id,
        node_count,
        output_fields,
        ..
    } = &distributed
    {
        assert_eq!(*table_id, RelationId::new(1));
        assert_eq!(*node_count, 3);
        assert_eq!(output_fields.len(), 2);
        assert_eq!(output_fields[0].name, "id");
        assert_eq!(output_fields[1].name, "name");
    } else {
        panic!("expected DistributedScan variant");
    }
}

#[test]
fn scan_not_distributed_when_single_node() {
    let plan = make_seq_scan_plan(RelationId::new(1));
    let result = try_distribute_scan(&plan, 1);
    assert!(
        result.is_none(),
        "expected scan not to be distributed for node_count=1"
    );
}

#[test]
fn scan_not_distributed_when_zero_nodes() {
    let plan = make_seq_scan_plan(RelationId::new(1));
    let result = try_distribute_scan(&plan, 0);
    assert!(result.is_none());
}

#[test]
fn scan_not_distributed_for_index_scan() {
    let plan = PhysicalPlan::ProjectTable {
        table_id: RelationId::new(1),
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
        access_path: ScanAccessPath::IndexEq {
            index_id: aiondb_core::IndexId::new(1),
            value: Value::Int(42),
        },
    };
    let result = try_distribute_scan(&plan, 3);
    assert!(
        result.is_none(),
        "expected index scan not to be distributed"
    );
}

// -----------------------------------------------------------------
// Aggregate distribution
// -----------------------------------------------------------------

#[test]
fn aggregate_distributed_with_multiple_nodes() {
    let plan = make_aggregate_plan(RelationId::new(2));
    let result = try_distribute_aggregate(&plan, 4);
    assert!(result.is_some(), "expected aggregate to be distributed");

    let distributed = result.unwrap();
    if let PhysicalPlan::FinalAggregate {
        partials,
        group_by,
        aggregates,
        output_fields,
        ..
    } = &distributed
    {
        assert_eq!(partials.len(), 4);
        assert_eq!(group_by.len(), 1);
        assert_eq!(aggregates.len(), 1);
        assert_eq!(aggregates[0].name, "count");
        assert_eq!(output_fields.len(), 1);
        assert_eq!(output_fields[0].name, "count");

        // Verify each partial is a PartialAggregate wrapping a ProjectTable
        for partial in partials {
            if let PhysicalPlan::PartialAggregate { source, .. } = partial {
                assert!(
                    matches!(**source, PhysicalPlan::ProjectTable { .. }),
                    "expected ProjectTable source in partial"
                );
            } else {
                panic!("expected PartialAggregate variant in partials");
            }
        }
    } else {
        panic!("expected FinalAggregate variant");
    }
}

#[test]
fn aggregate_distribution_preserves_chosen_access_path() {
    let plan = PhysicalPlan::Aggregate {
        table_id: RelationId::new(2),
        group_by: vec![TypedExpr::column_ref(
            "department",
            0,
            DataType::Text,
            false,
        )],
        grouping_sets: Vec::new(),
        aggregates: vec![make_projection("count", 0, DataType::BigInt)],
        having: None,
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
        access_path: ScanAccessPath::IndexEq {
            index_id: aiondb_core::IndexId::new(77),
            value: Value::Text("engineering".to_owned()),
        },
    };

    let result = try_distribute_aggregate(&plan, 3).expect("expected aggregate distribution");
    let PhysicalPlan::FinalAggregate { partials, .. } = result else {
        panic!("expected FinalAggregate");
    };

    for partial in partials {
        let PhysicalPlan::PartialAggregate { source, .. } = partial else {
            panic!("expected PartialAggregate");
        };
        assert!(matches!(
            *source,
            PhysicalPlan::ProjectTable {
                access_path: ScanAccessPath::IndexEq { .. },
                ..
            }
        ));
    }
}

#[test]
fn aggregate_not_distributed_when_single_node() {
    let plan = make_aggregate_plan(RelationId::new(2));
    let result = try_distribute_aggregate(&plan, 1);
    assert!(result.is_none());
}

#[test]
fn distribute_plan_can_disable_partial_aggregate_rewrite() {
    let plan = make_aggregate_plan(RelationId::new(2));
    let result = distribute_plan_with_partial_aggregates(&plan, 4, false);

    assert_eq!(result, plan);
}

// -----------------------------------------------------------------
// Hash join distribution
// -----------------------------------------------------------------

#[test]
fn hash_join_distributed_with_small_left() {
    let small_left = PhysicalPlan::ProjectOnce {
        outputs: vec![make_projection("val", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };
    let big_right = make_seq_scan_plan(RelationId::new(5));

    let plan = PhysicalPlan::HashJoin {
        left: Box::new(small_left),
        right: Box::new(big_right),
        join_type: JoinType::Inner,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: None,
        outputs: vec![
            make_projection("val", 0, DataType::Int),
            make_projection("id", 1, DataType::Int),
        ],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    let result = try_distribute_hash_join(&plan, 3);
    assert!(result.is_some(), "expected hash join to be distributed");

    let distributed = result.unwrap();
    if let PhysicalPlan::BroadcastHashJoin {
        broadcast,
        local,
        join_type,
        output_fields,
        ..
    } = &distributed
    {
        assert_eq!(*join_type, JoinType::Inner);
        assert_eq!(output_fields.len(), 2);
        // The broadcast side should be the small ProjectOnce
        assert!(
            matches!(**broadcast, PhysicalPlan::ProjectOnce { .. }),
            "expected broadcast to be the small plan"
        );
        // The local side should be the larger ProjectTable
        assert!(
            matches!(**local, PhysicalPlan::ProjectTable { .. }),
            "expected local to be the large plan"
        );
    } else {
        panic!("expected BroadcastHashJoin variant");
    }
}

#[test]
fn hash_join_distributed_with_small_right_remaps_keys_and_outputs() {
    let big_left = PhysicalPlan::ProjectTable {
        table_id: RelationId::new(10),
        outputs: vec![
            make_projection("left_id", 0, DataType::Int),
            make_projection("left_name", 1, DataType::Text),
        ],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
        access_path: ScanAccessPath::SeqScan,
    };
    let small_right = PhysicalPlan::ProjectOnce {
        outputs: vec![make_projection("right_id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };
    let condition = TypedExpr::binary_eq(
        TypedExpr::column_ref("left_id", 0, DataType::Int, false),
        TypedExpr::column_ref("right_id", 2, DataType::Int, false),
    );

    let plan = PhysicalPlan::HashJoin {
        left: Box::new(big_left),
        right: Box::new(small_right),
        join_type: JoinType::Inner,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: Some(condition),
        outputs: vec![
            make_projection("left_id", 0, DataType::Int),
            make_projection("right_id", 2, DataType::Int),
        ],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    let result = try_distribute_hash_join(&plan, 3).expect("expected broadcast hash join");

    let PhysicalPlan::BroadcastHashJoin {
        broadcast,
        local,
        left_keys,
        right_keys,
        condition,
        outputs,
        ..
    } = result
    else {
        panic!("expected BroadcastHashJoin");
    };
    assert!(matches!(*broadcast, PhysicalPlan::ProjectOnce { .. }));
    assert!(matches!(*local, PhysicalPlan::ProjectTable { .. }));
    assert_eq!(left_keys.len(), 1);
    assert_eq!(right_keys.len(), 1);
    assert!(matches!(
        left_keys[0].kind,
        TypedExprKind::ColumnRef { ordinal: 0, .. }
    ));
    assert!(matches!(
        right_keys[0].kind,
        TypedExprKind::ColumnRef { ordinal: 0, .. }
    ));

    let condition = condition.expect("expected remapped join condition");
    match condition.kind {
        TypedExprKind::BinaryEq { left, right } => {
            assert!(matches!(
                left.kind,
                TypedExprKind::ColumnRef { ordinal: 1, .. }
            ));
            assert!(matches!(
                right.kind,
                TypedExprKind::ColumnRef { ordinal: 0, .. }
            ));
        }
        other => panic!("expected BinaryEq condition, got {other:?}"),
    }
    assert!(matches!(
        outputs[0].expr.kind,
        TypedExprKind::ColumnRef { ordinal: 1, .. }
    ));
    assert!(matches!(
        outputs[1].expr.kind,
        TypedExprKind::ColumnRef { ordinal: 0, .. }
    ));
}

#[test]
fn hash_join_broadcasts_smaller_side_when_both_sides_are_small() {
    let left_values = PhysicalPlan::ProjectValues {
        output_fields: vec![make_result_field("left_id", DataType::Int, false)],
        rows: vec![vec![TypedExpr::literal(Value::Int(1), DataType::Int, false)]; 100],
        order_by: Vec::new(),
        limit: None,
        offset: None,
    };
    let right_once = PhysicalPlan::ProjectOnce {
        outputs: vec![make_projection("right_id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };
    let plan = PhysicalPlan::HashJoin {
        left: Box::new(left_values),
        right: Box::new(right_once),
        join_type: JoinType::Inner,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: None,
        outputs: vec![make_projection("left_id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    let result = try_distribute_hash_join(&plan, 3).expect("expected broadcast hash join");
    let PhysicalPlan::BroadcastHashJoin {
        broadcast, local, ..
    } = result
    else {
        panic!("expected BroadcastHashJoin");
    };
    assert!(
        matches!(*broadcast, PhysicalPlan::ProjectOnce { .. }),
        "expected smaller right side to be broadcast, got {broadcast:?}"
    );
    assert!(
        matches!(*local, PhysicalPlan::ProjectValues { .. }),
        "expected larger left side to stay local, got {local:?}"
    );
}

#[test]
fn hash_join_distribution_skips_non_inner_joins() {
    let small_left = PhysicalPlan::ProjectOnce {
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };
    let right = make_seq_scan_plan(RelationId::new(2));
    let plan = PhysicalPlan::HashJoin {
        left: Box::new(small_left),
        right: Box::new(right),
        join_type: JoinType::Left,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: None,
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    assert!(try_distribute_hash_join(&plan, 3).is_none());
}

#[test]
fn hash_join_broadcasts_index_lookup_project_table_side() {
    let left = make_seq_scan_plan(RelationId::new(1));
    let indexed_right = PhysicalPlan::ProjectTable {
        table_id: RelationId::new(2),
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
        access_path: ScanAccessPath::IndexEq {
            index_id: aiondb_core::IndexId::new(99),
            value: Value::Int(42),
        },
    };
    let plan = PhysicalPlan::HashJoin {
        left: Box::new(left),
        right: Box::new(indexed_right),
        join_type: JoinType::Inner,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: None,
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    let result = try_distribute_hash_join(&plan, 4).expect("expected indexed side broadcast");
    let PhysicalPlan::BroadcastHashJoin {
        broadcast, local, ..
    } = result
    else {
        panic!("expected BroadcastHashJoin");
    };
    assert!(matches!(
        *broadcast,
        PhysicalPlan::ProjectTable {
            access_path: ScanAccessPath::IndexEq { .. },
            ..
        }
    ));
    assert!(matches!(*local, PhysicalPlan::ProjectTable { .. }));
}

#[test]
fn hash_join_does_not_broadcast_default_seq_scan_estimate() {
    let left = make_seq_scan_plan(RelationId::new(1));
    let right = make_seq_scan_plan(RelationId::new(2));
    let plan = PhysicalPlan::HashJoin {
        left: Box::new(left),
        right: Box::new(right),
        join_type: JoinType::Inner,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: None,
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    assert!(try_distribute_hash_join(&plan, 4).is_none());
}

#[test]
fn hash_join_not_distributed_when_neither_side_small() {
    let left = make_seq_scan_plan(RelationId::new(1));
    let right = make_seq_scan_plan(RelationId::new(2));

    let plan = PhysicalPlan::HashJoin {
        left: Box::new(left),
        right: Box::new(right),
        join_type: JoinType::Inner,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: None,
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    let result = try_distribute_hash_join(&plan, 3);
    assert!(
        result.is_none(),
        "expected no distribution when neither side is small"
    );
}

#[test]
fn hash_join_distributes_small_limited_project_source() {
    let small_left = PhysicalPlan::ProjectSource {
        source: Box::new(make_seq_scan_plan(RelationId::new(1))),
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: Some(TypedExpr::literal(Value::Int(100), DataType::Int, false)),
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };
    let right = make_seq_scan_plan(RelationId::new(2));
    let plan = PhysicalPlan::HashJoin {
        left: Box::new(small_left),
        right: Box::new(right),
        join_type: JoinType::Inner,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: None,
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    let result = try_distribute_hash_join(&plan, 3);

    assert!(
        matches!(result, Some(PhysicalPlan::BroadcastHashJoin { .. })),
        "expected small limited ProjectSource to be broadcast"
    );
}

#[test]
fn hash_join_does_not_broadcast_large_limited_project_source() {
    let large_left = PhysicalPlan::ProjectSource {
        source: Box::new(make_seq_scan_plan(RelationId::new(1))),
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: Some(TypedExpr::literal(
            Value::Int(1_000_000),
            DataType::Int,
            false,
        )),
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };
    let right = make_seq_scan_plan(RelationId::new(2));
    let plan = PhysicalPlan::HashJoin {
        left: Box::new(large_left),
        right: Box::new(right),
        join_type: JoinType::Inner,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: None,
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    let result = try_distribute_hash_join(&plan, 3);

    assert!(
        result.is_none(),
        "large limited ProjectSource should not be broadcast"
    );
}

#[test]
fn hash_join_does_not_broadcast_large_project_values() {
    let large_left = PhysicalPlan::ProjectValues {
        output_fields: vec![make_result_field("id", DataType::Int, false)],
        rows: vec![Vec::new(); BROADCAST_ROW_THRESHOLD + 1],
        order_by: Vec::new(),
        limit: None,
        offset: None,
    };
    let right = make_seq_scan_plan(RelationId::new(2));
    let plan = PhysicalPlan::HashJoin {
        left: Box::new(large_left),
        right: Box::new(right),
        join_type: JoinType::Inner,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: None,
        outputs: vec![make_projection("id", 0, DataType::Int)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    let result = try_distribute_hash_join(&plan, 3);

    assert!(
        result.is_none(),
        "large ProjectValues should not be broadcast without a small output limit"
    );
}

// -----------------------------------------------------------------
// distribute_plan top-level
// -----------------------------------------------------------------

#[test]
fn distribute_plan_returns_clone_for_single_node() {
    let plan = make_seq_scan_plan(RelationId::new(1));
    let result = distribute_plan(&plan, 1);
    assert_eq!(result, plan);
}

#[test]
fn distribute_plan_applies_scan_rule() {
    let plan = make_seq_scan_plan(RelationId::new(1));
    let result = distribute_plan(&plan, 2);
    assert!(
        matches!(result, PhysicalPlan::DistributedScan { .. }),
        "expected DistributedScan from distribute_plan"
    );
}

#[test]
fn distribute_plan_falls_through_for_non_matching_plan() {
    let plan = PhysicalPlan::ProjectOnce {
        outputs: Vec::new(),
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };
    let result = distribute_plan(&plan, 3);
    assert_eq!(
        result, plan,
        "expected unchanged plan for non-matching type"
    );
}

// -----------------------------------------------------------------
// Recursive distribution
// -----------------------------------------------------------------

#[test]
fn distribute_plan_recurses_into_project_source() {
    let inner_scan = make_seq_scan_plan(RelationId::new(10));
    let wrapper = PhysicalPlan::ProjectSource {
        source: Box::new(inner_scan),
        outputs: vec![
            make_projection("id", 0, DataType::Int),
            make_projection("name", 1, DataType::Text),
        ],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    let result = distribute_plan(&wrapper, 3);

    // The outer node should still be a ProjectSource, but its source
    // should now be a DistributedScan instead of a ProjectTable.
    if let PhysicalPlan::ProjectSource {
        source, outputs, ..
    } = &result
    {
        assert!(
            matches!(
                **source,
                PhysicalPlan::DistributedScan { node_count: 3, .. }
            ),
            "expected inner source to be DistributedScan, got {source:?}"
        );
        assert_eq!(outputs.len(), 2);
    } else {
        panic!("expected ProjectSource wrapper, got {result:?}");
    }
}

// -----------------------------------------------------------------
// Join key type inference
// -----------------------------------------------------------------

#[test]
fn hash_join_key_types_inferred_from_plan() {
    // Left side has a Text column at ordinal 0.
    let small_left = PhysicalPlan::ProjectOnce {
        outputs: vec![make_projection("code", 0, DataType::Text)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };
    // Right side has a Text column at ordinal 0.
    let big_right = PhysicalPlan::ProjectValues {
        output_fields: vec![make_result_field("code", DataType::Text, false)],
        rows: Vec::new(),
        order_by: Vec::new(),
        limit: None,
        offset: None,
    };

    let plan = PhysicalPlan::HashJoin {
        left: Box::new(small_left),
        right: Box::new(big_right),
        join_type: JoinType::Inner,
        left_keys: vec![0],
        right_keys: vec![0],
        condition: None,
        outputs: vec![make_projection("code", 0, DataType::Text)],
        filter: None,
        order_by: Vec::new(),
        limit: None,
        offset: None,
        distinct: false,
        distinct_on: Vec::new(),
    };

    let result = try_distribute_hash_join(&plan, 2);
    assert!(result.is_some(), "expected hash join to be distributed");

    if let PhysicalPlan::BroadcastHashJoin {
        left_keys,
        right_keys,
        ..
    } = result.unwrap()
    {
        assert_eq!(left_keys.len(), 1);
        assert_eq!(
            left_keys[0].data_type,
            DataType::Text,
            "left key should have Text type, not hardcoded Int"
        );
        assert_eq!(right_keys.len(), 1);
        assert_eq!(
            right_keys[0].data_type,
            DataType::Text,
            "right key should have Text type, not hardcoded Int"
        );
    } else {
        panic!("expected BroadcastHashJoin");
    }
}
