use aiondb_core::{RelationId, Row, TxnId, Value};
use aiondb_storage_api::StorageDML;

use super::*;

#[test]
fn large_text_round_trips_through_overflow_pages() {
    let storage = InMemoryStorage::new_without_wal();
    let table_id = RelationId::new(4000);
    create_table(&storage, table_id);

    let large_text = "payload-".repeat(200);
    let tuple_id = storage
        .insert(
            TxnId::default(),
            table_id,
            Row::new(vec![Value::Int(1), Value::Text(large_text.clone())]),
        )
        .expect("insert large text");

    let state = storage.read_state().expect("read state");
    assert!(state.overflow.page_count() >= 2);
    drop(state);

    let row = storage
        .fetch(TxnId::default(), &snapshot(), table_id, tuple_id, None)
        .expect("fetch")
        .expect("row exists");
    assert_eq!(row.values[1], Value::Text(large_text.clone()));

    let records = collect_stream(
        storage
            .scan_table(TxnId::default(), &snapshot(), table_id, None)
            .expect("scan table"),
    );
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].row.values[1], Value::Text(large_text));
}
