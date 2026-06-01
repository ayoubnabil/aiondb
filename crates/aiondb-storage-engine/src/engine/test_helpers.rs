use aiondb_core::{ColumnId, DataType, IndexId, RelationId, TxnId};
use aiondb_storage_api::{
    IndexKeyColumn, IndexStorageDescriptor, StorageColumn, StorageDDL, TableStorageDescriptor,
    TupleRecord, TupleStream,
};
use aiondb_tx::Snapshot;

use super::InMemoryStorage;

pub(super) fn test_table_descriptor(table_id: RelationId) -> TableStorageDescriptor {
    TableStorageDescriptor {
        table_id,
        columns: vec![
            StorageColumn {
                column_id: ColumnId::new(1),
                data_type: DataType::Int,
                nullable: false,
            },
            StorageColumn {
                column_id: ColumnId::new(2),
                data_type: DataType::Text,
                nullable: true,
            },
        ],
        primary_key: None,
        shard_config: None,
    }
}

pub(super) fn test_index_descriptor(
    index_id: IndexId,
    table_id: RelationId,
) -> IndexStorageDescriptor {
    IndexStorageDescriptor {
        index_id,
        table_id,
        unique: false,
        nulls_not_distinct: false,
        gin: false,
        key_columns: vec![IndexKeyColumn {
            column_id: ColumnId::new(1),
            descending: false,
            nulls_first: false,
        }],
        include_columns: Vec::new(),
        hnsw_options: None,
        ivf_flat_options: None,
    }
}

pub(super) fn snapshot() -> Snapshot {
    Snapshot::new(TxnId::default(), TxnId::default(), Vec::new())
}

pub(super) fn collect_stream(mut stream: Box<dyn TupleStream>) -> Vec<TupleRecord> {
    let mut records = Vec::new();
    while let Some(record) = stream.next().expect("next") {
        records.push(record);
    }
    records
}

pub(super) fn create_table(storage: &InMemoryStorage, table_id: RelationId) {
    storage
        .create_table_storage(TxnId::default(), &test_table_descriptor(table_id))
        .expect("create table storage");
}

pub(super) fn create_index(storage: &InMemoryStorage, table_id: RelationId, index_id: IndexId) {
    storage
        .create_index_storage(TxnId::default(), &test_index_descriptor(index_id, table_id))
        .expect("create index storage");
}

pub(super) fn create_unique_index(
    storage: &InMemoryStorage,
    table_id: RelationId,
    index_id: IndexId,
) {
    let mut descriptor = test_index_descriptor(index_id, table_id);
    descriptor.unique = true;
    storage
        .create_index_storage(TxnId::default(), &descriptor)
        .expect("create unique index storage");
}

pub(super) fn create_text_index(storage: &InMemoryStorage, table_id: RelationId, index_id: IndexId) {
    let mut descriptor = test_index_descriptor(index_id, table_id);
    descriptor.key_columns = vec![IndexKeyColumn {
        column_id: ColumnId::new(2),
        descending: false,
        nulls_first: false,
    }];
    storage
        .create_index_storage(TxnId::default(), &descriptor)
        .expect("create text index storage");
}

pub(super) fn create_unique_text_index(
    storage: &InMemoryStorage,
    table_id: RelationId,
    index_id: IndexId,
) {
    let mut descriptor = test_index_descriptor(index_id, table_id);
    descriptor.unique = true;
    descriptor.key_columns = vec![IndexKeyColumn {
        column_id: ColumnId::new(2),
        descending: false,
        nulls_first: false,
    }];
    storage
        .create_index_storage(TxnId::default(), &descriptor)
        .expect("create unique text index storage");
}

pub(super) fn create_composite_index(
    storage: &InMemoryStorage,
    table_id: RelationId,
    index_id: IndexId,
) {
    let mut descriptor = test_index_descriptor(index_id, table_id);
    descriptor.key_columns = vec![
        IndexKeyColumn {
            column_id: ColumnId::new(1),
            descending: false,
            nulls_first: false,
        },
        IndexKeyColumn {
            column_id: ColumnId::new(2),
            descending: false,
            nulls_first: false,
        },
    ];
    storage
        .create_index_storage(TxnId::default(), &descriptor)
        .expect("create composite index storage");
}

pub(super) fn create_unique_composite_index(
    storage: &InMemoryStorage,
    table_id: RelationId,
    index_id: IndexId,
) {
    let mut descriptor = test_index_descriptor(index_id, table_id);
    descriptor.unique = true;
    descriptor.key_columns = vec![
        IndexKeyColumn {
            column_id: ColumnId::new(1),
            descending: false,
            nulls_first: false,
        },
        IndexKeyColumn {
            column_id: ColumnId::new(2),
            descending: false,
            nulls_first: false,
        },
    ];
    storage
        .create_index_storage(TxnId::default(), &descriptor)
        .expect("create unique composite index storage");
}
