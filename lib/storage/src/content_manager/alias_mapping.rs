use std::collections::HashMap;
use std::path::{Path, PathBuf};

use collection::shards::CollectionId;
use common::fs::{atomic_save_json, read_json};
use fs_err as fs;
use serde::{Deserialize, Serialize};

use crate::content_manager::errors::StorageError;

pub const ALIAS_MAPPING_CONFIG_FILE: &str = "data.json";

pub type Alias = String;

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq, Default)]
pub struct AliasMapping(HashMap<Alias, CollectionId>);

impl AliasMapping {
    pub fn load(path: &Path) -> Result<Self, StorageError> {
        Ok(read_json(path)?)
    }

    pub fn save(&self, path: &Path) -> Result<(), StorageError> {
        Ok(atomic_save_json(path, self)?)
    }

    /// Aliases pointing at `collection_name`.
    pub fn collection_aliases(&self, collection_name: &str) -> Vec<Alias> {
        self.0
            .iter()
            .filter(|(_, target)| *target == collection_name)
            .map(|(alias, _)| alias.clone())
            .collect()
    }

    /// Returns collection `alias` points at, or `None` if it does not exist.
    pub fn get(&self, alias: &str) -> Option<&CollectionId> {
        self.0.get(alias)
    }

    /// Point `alias` at `collection_name`, replacing collection it pointed at before.
    pub fn insert(&mut self, alias: Alias, collection_name: CollectionId) {
        self.0.insert(alias, collection_name);
    }

    /// Drop `alias`. Returns collection it pointed at, or `None` if it did not exist.
    pub fn remove(&mut self, alias: &str) -> Option<CollectionId> {
        self.0.remove(alias)
    }

    /// Rename `old_alias` as `new_alias`, keep collection it points at.
    /// Returns `true` if `old_alias` was renamed, `false` if it does not exist.
    pub fn rename(&mut self, old_alias: &str, new_alias: Alias) -> bool {
        let Some(collection_name) = self.0.remove(old_alias) else {
            return false;
        };

        self.0.insert(new_alias, collection_name);
        true
    }

    /// Drop every alias pointing at `collection_name`. Returns how many aliases were dropped.
    pub fn remove_collection(&mut self, collection_name: &str) -> usize {
        let before = self.0.len();
        self.0.retain(|_, target| target != collection_name);
        before - self.0.len()
    }
}

/// Persists mapping between alias and collection name. The data is assumed to be relatively small.
/// - Reads are served from memory.
/// - Writes are durably saved.
#[derive(Debug)]
pub struct AliasPersistence {
    data_path: PathBuf,
    alias_mapping: AliasMapping,
}

impl AliasPersistence {
    pub fn get_config_path(path: &Path) -> PathBuf {
        path.join(ALIAS_MAPPING_CONFIG_FILE)
    }

    fn init_file(dir_path: &Path) -> Result<PathBuf, StorageError> {
        let data_path = Self::get_config_path(dir_path);
        if !data_path.exists() {
            atomic_save_json(&data_path, &AliasMapping::default())?;
        }
        Ok(data_path)
    }

    pub fn open(dir_path: &Path) -> Result<Self, StorageError> {
        if !dir_path.exists() {
            fs::create_dir_all(dir_path)?;
        }
        let data_path = Self::init_file(dir_path)?;
        let alias_mapping = AliasMapping::load(&data_path)?;
        Ok(AliasPersistence {
            data_path,
            alias_mapping,
        })
    }

    pub fn get(&self, alias: &str) -> Option<String> {
        self.alias_mapping.get(alias).cloned()
    }

    pub fn insert(&mut self, alias: String, collection_name: String) -> Result<(), StorageError> {
        self.alias_mapping.insert(alias, collection_name);
        self.alias_mapping.save(&self.data_path)?;
        Ok(())
    }

    pub fn remove(&mut self, alias: &str) -> Result<Option<String>, StorageError> {
        let output = self.alias_mapping.remove(alias);

        if output.is_some() {
            self.alias_mapping.save(&self.data_path)?;
        }

        Ok(output)
    }

    /// Removes all aliases for a given collection.
    pub fn remove_collection(&mut self, collection_name: &str) -> Result<(), StorageError> {
        let removed = self.alias_mapping.remove_collection(collection_name);

        if removed > 0 {
            self.alias_mapping.save(&self.data_path)?;
        }

        Ok(())
    }

    pub fn rename_alias(
        &mut self,
        old_alias_name: &str,
        new_alias_name: String,
    ) -> Result<(), StorageError> {
        // 'remove' & 'insert' saved atomically
        if !self.alias_mapping.rename(old_alias_name, new_alias_name) {
            return Err(StorageError::not_found(format!(
                "Alias {old_alias_name} does not exists!"
            )));
        }

        self.alias_mapping.save(&self.data_path)?;

        Ok(())
    }

    pub fn collection_aliases(&self, collection_name: &str) -> Vec<String> {
        self.alias_mapping.collection_aliases(collection_name)
    }

    pub fn state(&self) -> &AliasMapping {
        &self.alias_mapping
    }

    pub fn apply_state(&mut self, alias_mapping: AliasMapping) -> Result<(), StorageError> {
        self.alias_mapping = alias_mapping;
        self.alias_mapping.save(&self.data_path)?;
        Ok(())
    }

    pub fn check_alias_exists(&self, alias: &str) -> bool {
        self.alias_mapping.get(alias).is_some()
    }
}
