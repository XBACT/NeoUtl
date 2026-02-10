use std::collections::HashMap;
use std::path::{Path, PathBuf};

use parking_lot::RwLock;
use tracing::{info, warn};

use crate::traits::{PluginInfo, PluginInstance, PluginKind, PluginLoader};
use crate::PluginError;

/// Central registry that manages all plugin loaders and discovered plugins.
pub struct PluginRegistry {
    loaders: Vec<Box<dyn PluginLoader>>,
    discovered: RwLock<HashMap<String, DiscoveredPlugin>>,
}

struct DiscoveredPlugin {
    info: PluginInfo,
    path: PathBuf,
    loader_index: usize,
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self {
            loaders: Vec::new(),
            discovered: RwLock::new(HashMap::new()),
        }
    }

    /// Register a plugin loader for a specific format.
    pub fn register_loader(&mut self, loader: Box<dyn PluginLoader>) {
        info!(kind = ?loader.kind(), "Registered plugin loader");
        self.loaders.push(loader);
    }

    /// Scan a directory with all registered loaders.
    pub fn scan_directory(&self, path: &Path) {
        for (idx, loader) in self.loaders.iter().enumerate() {
            let plugins = loader.scan_directory(path);
            let mut discovered = self.discovered.write();
            for info in plugins {
                info!(id = %info.id, name = %info.name, kind = ?info.kind, "Discovered plugin");
                discovered.insert(
                    info.id.clone(),
                    DiscoveredPlugin {
                        info,
                        path: path.to_owned(),
                        loader_index: idx,
                    },
                );
            }
        }
    }

    /// Scan multiple directories.
    pub fn scan_directories(&self, paths: &[PathBuf]) {
        for path in paths {
            if path.exists() {
                self.scan_directory(path);
            } else {
                warn!(path = %path.display(), "Plugin directory does not exist, skipping");
            }
        }
    }

    /// Get a list of all discovered plugins.
    pub fn list_plugins(&self) -> Vec<PluginInfo> {
        self.discovered
            .read()
            .values()
            .map(|d| d.info.clone())
            .collect()
    }

    /// List plugins filtered by kind.
    pub fn list_plugins_by_kind(&self, kind: PluginKind) -> Vec<PluginInfo> {
        self.discovered
            .read()
            .values()
            .filter(|d| d.info.kind == kind)
            .map(|d| d.info.clone())
            .collect()
    }

    /// Load and instantiate a plugin by its ID.
    pub fn load_plugin(&self, plugin_id: &str) -> Result<Box<dyn PluginInstance>, PluginError> {
        let discovered = self.discovered.read();
        let entry = discovered
            .get(plugin_id)
            .ok_or_else(|| PluginError::LoadFailed(format!("Plugin not found: {plugin_id}")))?;

        let loader = &self.loaders[entry.loader_index];
        loader.load(&entry.path)
    }
}

impl Default for PluginRegistry {
    fn default() -> Self {
        Self::new()
    }
}
