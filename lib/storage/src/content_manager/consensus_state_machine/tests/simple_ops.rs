//! Explicit tests asserting behavior of individual consensus operations
//! and tests for cases that `proptest` is unlikely to generate or reach

use segment::data_types::vector_name_config::*;
use segment::types::*;

use super::fixture;
use crate::content_manager::collection_meta_ops::*;
use crate::content_manager::consensus_ops::ConsensusOperations;
use crate::content_manager::consensus_state_machine::*;
use crate::content_manager::errors::StorageError;

const COLLECTION: &str = "alpha";

#[test]
fn nop() {
    let state = cluster_state(Vec::new());

    let mut machine = fixture::state_machine(state.clone());
    let outcome = machine.apply(&collection_meta_op(CollectionMetaOperations::Nop {
        token: 42,
    }));

    let ApplyOutcome::Accepted(actions) = outcome else {
        panic!("a nop should be accepted, got {outcome:?}");
    };

    assert!(actions.is_empty());
    assert_eq!(machine.state(), &state);
}

#[test]
fn create_named_vector() {
    let state = cluster_state(Vec::new());

    let mut machine = fixture::state_machine(state);
    let outcome = machine.apply(&create_named_vector_op("text", dense(4, Distance::Cosine)));

    let ApplyOutcome::Accepted(actions) = outcome else {
        panic!("creating a new named vector should be accepted, got {outcome:?}");
    };

    assert!(matches!(
        actions.as_slice(),
        [Action::AddNamedVector { .. }],
    ));

    let params = &machine
        .state()
        .collection(COLLECTION)
        .expect("collection exists")
        .config
        .params;

    assert!(params.vectors.get_params("text").is_some());
}

#[test]
fn create_named_vector_replay() {
    let config = dense(4, Distance::Cosine);
    let state = cluster_state(vec![("text", config.clone())]);

    let mut machine = fixture::state_machine(state.clone());
    let outcome = machine.apply(&create_named_vector_op("text", config));

    let ApplyOutcome::Accepted(actions) = outcome else {
        panic!("replay of an applied named vector should be accepted, got {outcome:?}");
    };

    assert!(matches!(
        actions.as_slice(),
        [Action::AddNamedVector { .. }],
    ));

    assert_eq!(machine.state(), &state, "replay should not change anything");
}

#[test]
fn create_named_vector_reject_existing_diff_dim() {
    create_named_vector_reject_existing(dense(8, Distance::Cosine));
}

#[test]
fn create_named_vector_reject_existing_diff_type() {
    create_named_vector_reject_existing(sparse());
}

fn create_named_vector_reject_existing(config: VectorNameConfig) {
    let state = cluster_state(vec![("text", dense(4, Distance::Cosine))]);

    let mut machine = fixture::state_machine(state.clone());
    let outcome = machine.apply(&create_named_vector_op("text", config));

    assert!(matches!(
        outcome,
        ApplyOutcome::Rejected(StorageError::BadInput { .. })
    ));

    assert_eq!(machine.state(), &state);
}

#[test]
fn create_payload_index() {
    let state = cluster_state(Vec::new());

    let mut machine = fixture::state_machine(state);
    let outcome = machine.apply(&create_payload_index_op("city", PayloadSchemaType::Keyword));

    let ApplyOutcome::Accepted(actions) = outcome else {
        panic!("creating payload index should be accepted, got {outcome:?}");
    };

    assert!(matches!(
        actions.as_slice(),
        [Action::SetPayloadIndex { .. }],
    ));

    let schema = &machine
        .state()
        .collection(COLLECTION)
        .expect("collection exists")
        .payload_index_schema
        .schema;

    assert!(schema.contains_key(&"city".parse().expect("valid field name")));
}

#[test]
fn reject_missing_collection() {
    let mut machine = fixture::state_machine(ClusterState::default());
    let outcome = machine.apply(&create_named_vector_op("text", dense(4, Distance::Cosine)));

    assert!(matches!(
        outcome,
        ApplyOutcome::Rejected(StorageError::NotFound { .. })
    ));
}

#[test]
fn resolve_collection_alias() {
    let mut state = cluster_state(Vec::new());
    state.aliases.insert("alias".into(), COLLECTION.into());

    let mut machine = fixture::state_machine(state);
    let outcome = machine.apply(&collection_meta_op(
        CollectionMetaOperations::CreateNamedVector(CreateNamedVector {
            collection_name: "alias".into(),
            vector_name: "text".into(),
            config: dense(4, Distance::Cosine),
        }),
    ));

    let ApplyOutcome::Accepted(actions) = outcome else {
        panic!("an alias should resolve to its collection, got {outcome:?}");
    };

    assert_eq!(
        actions
            .first()
            .and_then(Action::collection)
            .expect("action modifies collection"),
        &COLLECTION,
    );

    let vectors = &machine
        .state()
        .collection(COLLECTION)
        .expect("collection exists")
        .config
        .params
        .vectors;

    assert!(vectors.get_params("text").is_some());
}

fn cluster_state(vectors: Vec<(&str, VectorNameConfig)>) -> ClusterState {
    let vectors = vectors
        .into_iter()
        .map(|(name, config)| (name.into(), config))
        .collect();

    fixture::cluster_state(COLLECTION, fixture::collection_state(vectors))
}

fn collection_meta_op(op: CollectionMetaOperations) -> ConsensusOperations {
    ConsensusOperations::CollectionMeta(Box::new(op))
}

fn create_named_vector_op(vector_name: &str, config: VectorNameConfig) -> ConsensusOperations {
    collection_meta_op(CollectionMetaOperations::CreateNamedVector(
        CreateNamedVector {
            collection_name: COLLECTION.into(),
            vector_name: VectorNameBuf::from(vector_name),
            config,
        },
    ))
}

fn dense(size: usize, distance: Distance) -> VectorNameConfig {
    VectorNameConfig::dense(DenseVectorConfig {
        size,
        distance,
        multivector_config: None,
        datatype: None,
    })
}

fn sparse() -> VectorNameConfig {
    VectorNameConfig::sparse(SparseVectorConfig {
        modifier: None,
        datatype: None,
    })
}

fn create_payload_index_op(field: &str, field_type: PayloadSchemaType) -> ConsensusOperations {
    collection_meta_op(CollectionMetaOperations::CreatePayloadIndex(
        CreatePayloadIndex {
            collection_name: COLLECTION.to_string(),
            field_name: field.parse().expect("valid field name"),
            field_schema: PayloadFieldSchema::FieldType(field_type),
        },
    ))
}
