//! Common helpers and proptest generators for cluster state and consensus operations
//!
//! Generated collection config is fixed, except for the parts covered operations read:
//! named vectors and payload index schema. Extend it when new operations read more.

use std::collections::HashMap;
use std::num::NonZeroU32;

use collection::collection_state;
use collection::config::{CollectionConfigInternal, CollectionParams, WalConfig};
use collection::operations::types::VectorsConfig;
use collection::optimizers_builder::OptimizersConfig;
use collection::shards::CollectionId;
use proptest::prelude::*;
use segment::data_types::modifier::Modifier;
use segment::data_types::vector_name_config::*;
use segment::json_path::JsonPath;
use segment::types::*;

use crate::content_manager::collection_meta_ops::*;
use crate::content_manager::consensus_ops::ConsensusOperations;
use crate::content_manager::consensus_state_machine::*;

pub const PEER_ID: u64 = 42;

const COLLECTION_NAMES: &[&str] = &["alpha", "beta", "gamma"];

/// Name no generated state ever holds, so operations naming it are rejected
const MISSING_COLLECTION_NAME: &str = "outis";

const VECTOR_NAMES: &[&str] = &["", "text", "image"];
const FIELD_NAMES: &[&str] = &["city", "count", "nested.key"];

pub fn state_machine(state: ClusterState) -> ConsensusStateMachine {
    ConsensusStateMachine::new(
        state,
        NodeContext {
            peer_id: PEER_ID,
            is_distributed: true,
            collection_defaults: None,
            default_shard_transfer_method: None,
        },
    )
}

pub fn cluster_state(name: &str, state: collection_state::State) -> ClusterState {
    ClusterState {
        collections: HashMap::from([(name.into(), state)]),
        ..Default::default()
    }
}

pub fn collection_state(
    vectors: Vec<(VectorNameBuf, VectorNameConfig)>,
) -> collection_state::State {
    let mut params = collection_params(VectorsConfig::Multi(Default::default()));

    for (name, config) in vectors {
        collection::collection::vector_name_schema::add_vector_to_config(
            &mut params,
            &name,
            &config,
        )
        .expect("fixture vectors do not conflict");
    }

    collection_state::State {
        config: collection_config(params),
        shards: Default::default(),
        resharding: None,
        transfers: Default::default(),
        shards_key_mapping: Default::default(),
        payload_index_schema: Default::default(),
    }
}

pub fn arb_state_and_operation() -> impl Strategy<Value = (ClusterState, ConsensusOperations)> {
    arb_cluster_state().prop_flat_map(|state| {
        let names = state.collections.keys().cloned().collect();
        (Just(state), arb_consensus_operation(names))
    })
}

pub fn arb_cluster_state() -> impl Strategy<Value = ClusterState> {
    let collections = prop::collection::hash_map(
        prop::sample::select(COLLECTION_NAMES).prop_map(CollectionId::from),
        arb_collection_state(),
        0..3,
    );

    collections.prop_map(|collections| ClusterState {
        collections,
        ..Default::default()
    })
}

/// Arbitrary collection state that might contain some vectors and payload indexes
fn arb_collection_state() -> impl Strategy<Value = collection_state::State> {
    let vectors = prop::collection::btree_map(arb_vector_name(), arb_dense_config(), 0..3);
    let sparse = prop::collection::btree_map(arb_vector_name(), arb_sparse_config(), 0..2);
    let indexes = prop::collection::hash_map(arb_field_name(), arb_field_schema(), 0..3);

    (vectors, sparse, indexes).prop_map(|(vectors, sparse, indexes)| {
        let mut params = collection_params(VectorsConfig::Multi(Default::default()));

        for (name, config) in vectors {
            let config = VectorNameConfig::dense(config);

            // First write of each vector name, so it cannot conflict
            collection::collection::vector_name_schema::add_vector_to_config(
                &mut params,
                &name,
                &config,
            )
            .expect("vector names do not conflict");
        }

        for (name, config) in sparse {
            let config = VectorNameConfig::sparse(config);

            // Ignore vector names that are already taken (by dense vectors above)
            let _ = collection::collection::vector_name_schema::add_vector_to_config(
                &mut params,
                &name,
                &config,
            );
        }

        let mut state = collection_state::State {
            config: collection_config(params),
            shards: Default::default(),
            resharding: None,
            transfers: Default::default(),
            shards_key_mapping: Default::default(),
            payload_index_schema: Default::default(),
        };

        state.payload_index_schema.schema = indexes;

        state
    })
}

/// Arbitrary consensus operation
pub fn arb_consensus_operation(
    mut collection_names: Vec<String>,
) -> impl Strategy<Value = ConsensusOperations> {
    collection_names.push(MISSING_COLLECTION_NAME.into());

    prop_oneof![
        Just(CollectionMetaOperations::Nop { token: 0 }),
        arb_create_named_vector(collection_names.clone()),
        arb_delete_named_vector(collection_names.clone()),
        arb_create_payload_index(collection_names.clone()),
        arb_drop_payload_index(collection_names.clone()),
    ]
    .prop_map(|operation| ConsensusOperations::CollectionMeta(Box::new(operation)))
}

fn arb_create_named_vector(
    collections: Vec<String>,
) -> impl Strategy<Value = CollectionMetaOperations> {
    let collection_name = arb_collection_name(collections);
    let vector_name = arb_vector_name();
    let config = arb_vector_name_config();

    (collection_name, vector_name, config).prop_map(|(collection_name, vector_name, config)| {
        CollectionMetaOperations::CreateNamedVector(CreateNamedVector {
            collection_name,
            vector_name,
            config,
        })
    })
}

fn arb_delete_named_vector(
    collections: Vec<String>,
) -> impl Strategy<Value = CollectionMetaOperations> {
    let collection_name = arb_collection_name(collections);
    let vector_name = arb_vector_name();

    (collection_name, vector_name).prop_map(|(collection_name, vector_name)| {
        CollectionMetaOperations::DeleteNamedVector(DeleteNamedVector {
            collection_name,
            vector_name,
        })
    })
}

fn arb_create_payload_index(
    collections: Vec<String>,
) -> impl Strategy<Value = CollectionMetaOperations> {
    let collection_name = arb_collection_name(collections);
    let field_name = arb_field_name();
    let field_schema = arb_field_schema();

    (collection_name, field_name, field_schema).prop_map(
        |(collection_name, field_name, field_schema)| {
            CollectionMetaOperations::CreatePayloadIndex(CreatePayloadIndex {
                collection_name,
                field_name,
                field_schema,
            })
        },
    )
}

fn arb_drop_payload_index(
    collections: Vec<String>,
) -> impl Strategy<Value = CollectionMetaOperations> {
    let collection_name = arb_collection_name(collections);
    let field_name = arb_field_name();

    (collection_name, field_name).prop_map(|(collection_name, field_name)| {
        CollectionMetaOperations::DropPayloadIndex(DropPayloadIndex {
            collection_name,
            field_name,
        })
    })
}

pub fn arb_dense_config() -> impl Strategy<Value = DenseVectorConfig> {
    let size = prop::sample::select(vec![4_usize, 8]);
    let distance = prop::sample::select(vec![Distance::Cosine, Distance::Dot]);

    (size, distance).prop_map(|(size, distance)| DenseVectorConfig {
        size,
        distance,
        multivector_config: None,
        datatype: None,
    })
}

pub fn arb_sparse_config() -> impl Strategy<Value = SparseVectorConfig> {
    let modifier = prop::option::of(Just(Modifier::Idf));

    modifier.prop_map(|modifier| SparseVectorConfig {
        modifier,
        datatype: None,
    })
}

pub fn arb_vector_name_config() -> impl Strategy<Value = VectorNameConfig> {
    prop_oneof![
        arb_dense_config().prop_map(VectorNameConfig::dense),
        arb_sparse_config().prop_map(VectorNameConfig::sparse),
    ]
}

fn arb_collection_name(names: Vec<String>) -> impl Strategy<Value = String> {
    prop::sample::select(names)
}

fn arb_vector_name() -> impl Strategy<Value = VectorNameBuf> {
    prop::sample::select(VECTOR_NAMES).prop_map(VectorNameBuf::from)
}

fn arb_field_name() -> impl Strategy<Value = JsonPath> {
    prop::sample::select(FIELD_NAMES).prop_map(|name| name.parse().expect("valid field name"))
}

fn arb_field_schema() -> impl Strategy<Value = PayloadFieldSchema> {
    const SCHEMA_TYPES: &[PayloadSchemaType] = &[
        PayloadSchemaType::Keyword,
        PayloadSchemaType::Integer,
        PayloadSchemaType::Float,
    ];

    prop::sample::select(SCHEMA_TYPES).prop_map(PayloadFieldSchema::FieldType)
}

fn collection_config(params: CollectionParams) -> CollectionConfigInternal {
    CollectionConfigInternal {
        params,
        hnsw_config: Default::default(),
        optimizer_config: OptimizersConfig {
            deleted_threshold: 0.1,
            vacuum_min_vector_number: 1000,
            default_segment_number: 0,
            max_segment_size: None,
            #[expect(deprecated)]
            memmap_threshold: None,
            indexing_threshold: Some(100_000),
            flush_interval_sec: 60,
            max_optimization_threads: Some(0),
            prevent_unoptimized: None,
        },
        wal_config: WalConfig::default(),
        quantization_config: None,
        strict_mode_config: None,
        uuid: None,
        metadata: None,
    }
}

fn collection_params(vectors: VectorsConfig) -> CollectionParams {
    CollectionParams {
        vectors,
        sparse_vectors: None,
        shard_number: NonZeroU32::new(1).unwrap(),
        replication_factor: NonZeroU32::new(1).unwrap(),
        write_consistency_factor: NonZeroU32::new(1).unwrap(),
        sharding_method: None,
        read_fan_out_factor: None,
        read_fan_out_delay_ms: None,
        #[expect(deprecated)]
        on_disk_payload: Some(false),
        payload: None,
    }
}
