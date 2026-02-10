use std::ffi::c_void;
use std::path::Path;

use libloading::Library;
use neoutl_plugin::{
    CpuFrame, FrameBuffer, ParamDescriptor, ParamValue, PluginError, PluginInfo, PluginInstance,
    PluginKind, PluginLoader, RenderContext,
};
use tracing::{debug, info, warn};

use crate::abi::*;
use crate::host::AeHost;
use crate::suites::WorldSuite;

/// Loads After Effects-compatible effect plugins (.aex on Windows).
pub struct AeLoader;

impl AeLoader {
    pub fn new() -> Self {
        Self
    }
}

impl Default for AeLoader {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginLoader for AeLoader {
    fn scan_directory(&self, path: &Path) -> Vec<PluginInfo> {
        let mut results = Vec::new();

        let entries = match std::fs::read_dir(path) {
            Ok(e) => e,
            Err(e) => {
                warn!(path = %path.display(), error = %e, "Failed to scan AE plugin directory");
                return results;
            }
        };

        for entry in entries.flatten() {
            let entry_path = entry.path();
            // AE plugins on Windows use .aex extension
            if entry_path.extension().is_some_and(|e| e == "aex") {
                let name = entry_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Unknown AE Plugin".to_string());

                results.push(PluginInfo {
                    id: format!("ae.{}", name.to_lowercase()),
                    name,
                    kind: PluginKind::AfterEffects,
                    version: (1, 0),
                    description: String::new(),
                    category: "After Effects".to_string(),
                });
            }
        }

        results
    }

    fn load(&self, path: &Path) -> Result<Box<dyn PluginInstance>, PluginError> {
        info!(path = %path.display(), "Loading After Effects plugin");

        unsafe {
            let lib = Library::new(path)
                .map_err(|e| PluginError::LoadFailed(format!("{path:?}: {e}")))?;

            // AE plugins export either "EffectMain" or "EntryPointFunc"
            let entry: libloading::Symbol<AeEntryFn> = lib
                .get(b"EffectMain")
                .or_else(|_| lib.get(b"EntryPointFunc"))
                .or_else(|_| lib.get(b"_EffectMain"))
                .map_err(|e| {
                    PluginError::SymbolNotFound(format!(
                        "No AE entry point found (tried EffectMain, EntryPointFunc): {e}"
                    ))
                })?;

            let entry_fn = *entry;

            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Unknown".to_string());

            let info = PluginInfo {
                id: format!("ae.{}", name.to_lowercase()),
                name: name.clone(),
                kind: PluginKind::AfterEffects,
                version: (1, 0),
                description: String::new(),
                category: "After Effects".to_string(),
            };

            // Run GlobalSetup
            let host = AeHost::new(1920, 1080, 30.0);
            let mut in_data = host.create_in_data(0);
            let mut out_data = host.create_out_data();

            let status = entry_fn(
                PF_CMD_GLOBAL_SETUP,
                &mut in_data,
                &mut out_data,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );

            if status != PF_ERR_NONE {
                warn!(status, name = %name, "AE GlobalSetup returned error");
            }

            debug!(name = %name, "AE plugin loaded");

            Ok(Box::new(AePluginInstance {
                _lib: lib,
                info,
                entry_fn,
                global_data: out_data.global_data,
            }))
        }
    }

    fn kind(&self) -> PluginKind {
        PluginKind::AfterEffects
    }
}

struct AePluginInstance {
    _lib: Library,
    info: PluginInfo,
    entry_fn: AeEntryFn,
    global_data: *mut c_void,
}

// SAFETY: Plugin calls are serialized through the sandbox.
unsafe impl Send for AePluginInstance {}

impl PluginInstance for AePluginInstance {
    fn plugin_info(&self) -> &PluginInfo {
        &self.info
    }

    fn get_parameters(&self) -> Vec<ParamDescriptor> {
        // TODO: Call PF_CMD_PARAMS_SETUP and parse PF_ParamDef list
        Vec::new()
    }

    fn set_parameter(&mut self, _index: usize, _value: &ParamValue) -> Result<(), PluginError> {
        Ok(())
    }

    fn render(
        &mut self,
        ctx: &mut RenderContext<'_>,
        time: f64,
        input: FrameBuffer,
    ) -> Result<FrameBuffer, PluginError> {
        let cpu_input = input.as_cpu_frame()?;
        let w = cpu_input.width as i32;
        let h = cpu_input.height as i32;

        let host = AeHost::new(w, h, ctx.fps);

        let frame_number = (time * ctx.fps) as i32;
        let mut in_data = host.create_in_data(frame_number);
        let mut out_data = host.create_out_data();

        // Set up source world
        let mut src_world = host.create_source_world(&cpu_input.data);
        in_data.src = &mut src_world;
        in_data.global_data = self.global_data;

        // Set up output world
        let mut output_world = host.create_output_world();

        unsafe {
            let status = (self.entry_fn)(
                PF_CMD_RENDER,
                &mut in_data,
                &mut out_data,
                std::ptr::null_mut(), // TODO: param array
                &mut output_world,
                std::ptr::null_mut(),
            );

            if status != PF_ERR_NONE {
                WorldSuite::dispose_world(&mut src_world);
                WorldSuite::dispose_world(&mut output_world);
                return Err(PluginError::PluginReturnCode(status));
            }

            // Convert output world back to RGBA
            let mut result = CpuFrame::new_rgba8(w as u32, h as u32);
            WorldSuite::copy_world_to_rgba(&output_world, &mut result.data);

            // Clean up
            WorldSuite::dispose_world(&mut src_world);
            WorldSuite::dispose_world(&mut output_world);

            Ok(FrameBuffer::Cpu(result))
        }
    }

    fn destroy(&mut self) {
        unsafe {
            let host = AeHost::new(1, 1, 30.0);
            let mut in_data = host.create_in_data(0);
            let mut out_data = host.create_out_data();
            in_data.global_data = self.global_data;

            let _ = (self.entry_fn)(
                PF_CMD_GLOBAL_SETDOWN,
                &mut in_data,
                &mut out_data,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
        }
    }
}

impl Drop for AePluginInstance {
    fn drop(&mut self) {
        self.destroy();
    }
}
