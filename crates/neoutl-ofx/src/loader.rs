use std::ffi::CStr;
use std::path::{Path, PathBuf};

use libloading::Library;
use neoutl_plugin::{
    FrameBuffer, ParamDescriptor, ParamValue, PluginError, PluginInfo, PluginInstance, PluginKind,
    PluginLoader, PluginSandbox, RenderContext,
};
use tracing::{debug, info, warn};

use crate::abi::*;
use crate::host::OfxHost;
use crate::suites::property::PropertyMap;

/// Loads OFX plugins (.ofx DLLs) and wraps them as PluginInstance.
pub struct OfxLoader {
    host: OfxHost,
    _sandbox: PluginSandbox,
}

impl OfxLoader {
    pub fn new() -> Self {
        Self {
            host: OfxHost::new(),
            _sandbox: PluginSandbox::default(),
        }
    }
}

impl Default for OfxLoader {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginLoader for OfxLoader {
    fn scan_directory(&self, path: &Path) -> Vec<PluginInfo> {
        let mut results = Vec::new();

        let entries = match std::fs::read_dir(path) {
            Ok(e) => e,
            Err(e) => {
                warn!(path = %path.display(), error = %e, "Failed to scan OFX directory");
                return results;
            }
        };

        for entry in entries.flatten() {
            let entry_path = entry.path();

            // OFX plugins can be .ofx files or inside .ofx.bundle directories
            if entry_path.extension().is_some_and(|e| e == "ofx") {
                match scan_ofx_file(&entry_path, &self.host) {
                    Ok(plugins) => results.extend(plugins),
                    Err(e) => {
                        warn!(
                            path = %entry_path.display(),
                            error = %e,
                            "Failed to scan OFX plugin"
                        );
                    }
                }
            } else if entry_path.is_dir()
                && entry_path
                    .to_string_lossy()
                    .ends_with(".ofx.bundle")
            {
                // Look for the actual .ofx inside the bundle
                let dll_path = entry_path
                    .join("Contents")
                    .join("Win64")
                    .join(
                        entry_path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .replace(".ofx", "")
                            + ".ofx",
                    );
                if dll_path.exists() {
                    match scan_ofx_file(&dll_path, &self.host) {
                        Ok(plugins) => results.extend(plugins),
                        Err(e) => {
                            warn!(
                                path = %dll_path.display(),
                                error = %e,
                                "Failed to scan OFX bundle"
                            );
                        }
                    }
                }
            }
        }

        results
    }

    fn load(&self, path: &Path) -> Result<Box<dyn PluginInstance>, PluginError> {
        info!(path = %path.display(), "Loading OFX plugin");

        unsafe {
            let lib = Library::new(path)
                .map_err(|e| PluginError::LoadFailed(format!("{path:?}: {e}")))?;

            let get_count: libloading::Symbol<OfxGetNumberOfPluginsFn> = lib
                .get(b"OfxGetNumberOfPlugins")
                .map_err(|e| PluginError::SymbolNotFound(e.to_string()))?;

            let get_plugin: libloading::Symbol<OfxGetPluginFn> = lib
                .get(b"OfxGetPlugin")
                .map_err(|e| PluginError::SymbolNotFound(e.to_string()))?;

            let count = get_count();
            if count <= 0 {
                return Err(PluginError::LoadFailed("No plugins found in DLL".into()));
            }

            // Load the first plugin
            let plugin_ptr = get_plugin(0);
            if plugin_ptr.is_null() {
                return Err(PluginError::LoadFailed("OfxGetPlugin returned null".into()));
            }

            let plugin = &mut *plugin_ptr;

            // Give the plugin our host
            if let Some(set_host) = plugin.set_host {
                set_host(plugin_ptr, self.host.as_raw());
            }

            // Run Load action
            if let Some(main_entry) = plugin.main_entry {
                let status = main_entry(
                    OFX_ACTION_LOAD.as_ptr() as *const i8,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                );
                if status != OFX_STATUS_OK && status != OFX_STATUS_REPLY_DEFAULT {
                    return Err(PluginError::PluginReturnCode(status));
                }
            }

            // Read plugin info
            let id = if plugin.plugin_identifier.is_null() {
                "unknown".to_string()
            } else {
                CStr::from_ptr(plugin.plugin_identifier)
                    .to_string_lossy()
                    .into_owned()
            };

            let info = PluginInfo {
                id: id.clone(),
                name: id.clone(),
                kind: PluginKind::Ofx,
                version: (
                    plugin.plugin_version_major as u32,
                    plugin.plugin_version_minor as u32,
                ),
                description: String::new(),
                category: "OFX".to_string(),
            };

            // Run Describe action
            let effect_props = Box::new(PropertyMap::new());
            let effect_handle = &*effect_props as *const PropertyMap as *const std::ffi::c_void;

            if let Some(main_entry) = plugin.main_entry {
                main_entry(
                    OFX_ACTION_DESCRIBE.as_ptr() as *const i8,
                    effect_handle,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                );
            }

            debug!(id = %info.id, "OFX plugin loaded and described");

            Ok(Box::new(OfxPluginInstance {
                _lib: lib,
                info,
                _path: path.to_owned(),
                main_entry: plugin.main_entry,
                _effect_props: effect_props,
            }))
        }
    }

    fn kind(&self) -> PluginKind {
        PluginKind::Ofx
    }
}

/// Scan a single .ofx file and return info for all plugins it contains.
fn scan_ofx_file(path: &Path, _host: &OfxHost) -> Result<Vec<PluginInfo>, PluginError> {
    unsafe {
        let lib = Library::new(path)
            .map_err(|e| PluginError::LoadFailed(format!("{path:?}: {e}")))?;

        let get_count: libloading::Symbol<OfxGetNumberOfPluginsFn> = lib
            .get(b"OfxGetNumberOfPlugins")
            .map_err(|e| PluginError::SymbolNotFound(e.to_string()))?;

        let get_plugin: libloading::Symbol<OfxGetPluginFn> = lib
            .get(b"OfxGetPlugin")
            .map_err(|e| PluginError::SymbolNotFound(e.to_string()))?;

        let count = get_count();
        let mut results = Vec::new();

        for i in 0..count {
            let plugin_ptr = get_plugin(i);
            if plugin_ptr.is_null() {
                continue;
            }
            let plugin = &*plugin_ptr;

            let id = if plugin.plugin_identifier.is_null() {
                format!("unknown-{i}")
            } else {
                CStr::from_ptr(plugin.plugin_identifier)
                    .to_string_lossy()
                    .into_owned()
            };

            results.push(PluginInfo {
                id,
                name: path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                kind: PluginKind::Ofx,
                version: (
                    plugin.plugin_version_major as u32,
                    plugin.plugin_version_minor as u32,
                ),
                description: String::new(),
                category: "OFX".to_string(),
            });
        }

        Ok(results)
    }
}

/// A loaded OFX plugin instance.
struct OfxPluginInstance {
    _lib: Library,
    info: PluginInfo,
    _path: PathBuf,
    main_entry: Option<
        unsafe extern "C" fn(
            *const std::ffi::c_char,
            *const std::ffi::c_void,
            *const std::ffi::c_void,
            *mut std::ffi::c_void,
        ) -> std::ffi::c_int,
    >,
    _effect_props: Box<PropertyMap>,
}

// SAFETY: The Library and function pointers are used only through
// the sandbox which runs on a dedicated thread.
unsafe impl Send for OfxPluginInstance {}

impl PluginInstance for OfxPluginInstance {
    fn plugin_info(&self) -> &PluginInfo {
        &self.info
    }

    fn get_parameters(&self) -> Vec<ParamDescriptor> {
        // TODO: Query parameters via OfxParameterSuite after DescribeInContext
        Vec::new()
    }

    fn set_parameter(&mut self, _index: usize, _value: &ParamValue) -> Result<(), PluginError> {
        // TODO: Set parameter via OfxParameterSuite
        Ok(())
    }

    fn render(
        &mut self,
        ctx: &mut RenderContext<'_>,
        time: f64,
        input: FrameBuffer,
    ) -> Result<FrameBuffer, PluginError> {
        // TODO: Implement full OFX render action
        // 1. Create input/output OfxImage structs
        // 2. Set up render properties (time, render window, etc.)
        // 3. Call main_entry with kOfxImageEffectActionRender
        // 4. Read back the output image
        //
        // For now, pass through input unchanged.
        let _ = (ctx, time);
        Ok(input)
    }

    fn destroy(&mut self) {
        unsafe {
            if let Some(main_entry) = self.main_entry {
                let _ = main_entry(
                    OFX_ACTION_UNLOAD.as_ptr() as *const i8,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                );
            }
        }
    }
}

impl Drop for OfxPluginInstance {
    fn drop(&mut self) {
        self.destroy();
    }
}
