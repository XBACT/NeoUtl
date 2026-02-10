use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::info;

use crate::timeline::Scene;

/// A NeoUtl project file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub path: Option<PathBuf>,
    /// All scenes in the project. Scene 0 is the root (main composition).
    pub scenes: Vec<Scene>,
    pub media_paths: Vec<PathBuf>,
    pub plugin_paths: Vec<PathBuf>,
}

impl Project {
    /// Create a new empty project with default settings.
    pub fn new(name: String) -> Self {
        Self {
            name,
            path: None,
            scenes: vec![Scene::new("Root".to_string(), 1920, 1080, 30.0)],
            media_paths: Vec::new(),
            plugin_paths: Vec::new(),
        }
    }

    /// Load a project from a JSON file.
    pub fn load(path: &Path) -> Result<Self, ProjectError> {
        let data = std::fs::read_to_string(path).map_err(ProjectError::Io)?;
        let mut project: Self = serde_json::from_str(&data).map_err(ProjectError::Parse)?;
        project.path = Some(path.to_owned());
        // Ensure at least one scene exists
        if project.scenes.is_empty() {
            project.scenes.push(Scene::new("Root".to_string(), 1920, 1080, 30.0));
        }
        info!(path = %path.display(), name = %project.name, "Loaded project");
        Ok(project)
    }

    /// Save the project to its current path, or the given path.
    pub fn save(&mut self, path: Option<&Path>) -> Result<(), ProjectError> {
        let save_path = path
            .map(Path::to_owned)
            .or_else(|| self.path.clone())
            .ok_or(ProjectError::NoPath)?;

        let data = serde_json::to_string_pretty(self).map_err(ProjectError::Serialize)?;
        std::fs::write(&save_path, data).map_err(ProjectError::Io)?;
        self.path = Some(save_path.clone());
        info!(path = %save_path.display(), "Saved project");
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("IO error: {0}")]
    Io(std::io::Error),

    #[error("Failed to parse project file: {0}")]
    Parse(serde_json::Error),

    #[error("Failed to serialize project: {0}")]
    Serialize(serde_json::Error),

    #[error("No save path specified")]
    NoPath,
}
