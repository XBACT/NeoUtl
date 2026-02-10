use std::path::Path;

use crate::error::PluginError;
use crate::frame::FrameBuffer;
use crate::params::{ParamDescriptor, ParamValue};

/// Identifies the origin plugin format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginKind {
    Ofx,
    AfterEffects,
    AviUtl,
    Native,
}

/// Static metadata about a plugin.
#[derive(Debug, Clone)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub kind: PluginKind,
    pub version: (u32, u32),
    pub description: String,
    pub category: String,
}

/// Render context passed to plugin during frame processing.
pub struct RenderContext<'a> {
    pub fps: f64,
    pub project_width: u32,
    pub project_height: u32,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
}

/// Unified trait that all plugin instances must implement.
///
/// Each loaded plugin (OFX, AE, AviUtl, or native Rust) is wrapped
/// in an adapter that implements this trait.
pub trait PluginInstance: Send {
    /// Return static info about this plugin.
    fn plugin_info(&self) -> &PluginInfo;

    /// Get the list of user-adjustable parameters.
    fn get_parameters(&self) -> Vec<ParamDescriptor>;

    /// Set a parameter value by index.
    fn set_parameter(&mut self, index: usize, value: &ParamValue) -> Result<(), PluginError>;

    /// Process a single frame.
    fn render(
        &mut self,
        ctx: &mut RenderContext<'_>,
        time: f64,
        input: FrameBuffer,
    ) -> Result<FrameBuffer, PluginError>;

    /// Called when the plugin is being unloaded.
    fn destroy(&mut self) {}
}

/// Trait for scanning and loading plugins of a specific format.
pub trait PluginLoader: Send + Sync {
    /// Scan a directory for compatible plugins and return their info.
    fn scan_directory(&self, path: &Path) -> Vec<PluginInfo>;

    /// Load a plugin by path and return an instance.
    fn load(&self, path: &Path) -> Result<Box<dyn PluginInstance>, PluginError>;

    /// The plugin kind this loader handles.
    fn kind(&self) -> PluginKind;
}
