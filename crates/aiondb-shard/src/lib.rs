//! Sharding subsystem for `AionDB`.
//!
//! Provides consistent-hash-based automatic sharding and user-defined custom
//! shard keys, inspired by Qdrant's sharding model.
//!
//! # Architecture
//!
//! - [`HashRing`] implements a consistent hash ring with configurable virtual
//!   nodes for balanced key distribution.
//! - [`ShardRouter`] resolves a [`ShardKey`] to the owning [`ShardId`] via the
//!   hash ring or a custom shard map.
//! - [`ShardManager`] handles shard lifecycle: creation, deletion, transfer,
//!   and rebalancing across cluster nodes.
//! - [`ShardingStrategy`] selects between automatic (consistent hash) and
//!   custom (user-defined key) placement.
//! - [`ShardedStorage`] wraps a concrete storage engine and transparently
//!   routes DML operations to the correct internal shard table.

#![allow(
    clippy::cast_possible_truncation,
    clippy::missing_errors_doc,
    clippy::must_use_candidate,
    clippy::needless_pass_by_value
)]

pub mod config;
pub mod fabric;
pub mod hash_partition;
pub mod hash_ring;
pub mod lease;
pub mod manager;
mod placement;
pub mod range_descriptor;
pub mod router;
pub mod shard;
pub mod storage;
pub mod stream;
pub mod zone_routing;

pub use aiondb_storage_api::{
    MAX_STORAGE_HASH_RING_VIRTUAL_NODES, MAX_STORAGE_SHARD_COUNT,
    MAX_STORAGE_VIRTUAL_NODES_PER_SHARD,
};
pub use config::{PlacementAttributeConstraint, ShardingConfig};
pub use fabric::{GraphEdgeEndpoints, GraphShardRoute, GraphShardSpec};
pub use hash_partition::HashPartitioner;
pub use hash_ring::HashRing;
pub use lease::{Lease, LeaseEpoch, LeaseHolderId, LeaseOutcome, LeaseRegistry};
pub use manager::{ShardManager, ShardTransferRequest};
pub use placement::{shard_index_for_row_values, shard_index_for_values};
pub use range_descriptor::{
    RangeDescriptor, RangeDescriptorRegistry, RangeId, ReplicaDescriptor, ReplicaId, KEY_MAX,
};
pub use router::ShardRouter;
pub use shard::{NodeAddress, ShardId, ShardKey, ShardMetadata, ShardState, ShardingStrategy};
pub use storage::ShardedStorage;
pub use stream::MergedTupleStream;
