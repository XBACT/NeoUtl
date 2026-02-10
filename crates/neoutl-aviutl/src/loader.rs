use std::path::{Path, PathBuf};

use neoutl_plugin::{
    CpuFrame, FrameBuffer, ParamDescriptor, ParamType, ParamValue, PluginError, PluginInfo,
    PluginInstance, PluginKind, PluginLoader, RenderContext,
};
use parking_lot::Mutex;
use tracing::{info, warn};

use crate::bridge::AviUtlBridge;
use crate::protocol::BridgeResponse;

/// Loads AviUtl filter plugins (.auf) via the 32-bit bridge process.
pub struct AviUtlLoader {
    bridge_exe: PathBuf,
}

impl AviUtlLoader {
    pub fn new(bridge_exe: PathBuf) -> Self {
        Self { bridge_exe }
    }
}

impl PluginLoader for AviUtlLoader {
    fn scan_directory(&self, path: &Path) -> Vec<PluginInfo> {
        let mut results = Vec::new();

        let entries = match std::fs::read_dir(path) {
            Ok(e) => e,
            Err(e) => {
                warn!(path = %path.display(), error = %e, "Failed to scan AviUtl plugin directory");
                return results;
            }
        };

        for entry in entries.flatten() {
            let entry_path = entry.path();
            // AviUtl filter plugins use .auf extension
            if entry_path.extension().is_some_and(|e| e == "auf") {
                let name = entry_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Unknown AviUtl Plugin".to_string());

                results.push(PluginInfo {
                    id: format!("aviutl.{}", name.to_lowercase()),
                    name,
                    kind: PluginKind::AviUtl,
                    version: (1, 0),
                    description: String::new(),
                    category: "AviUtl".to_string(),
                });
            }
        }

        results
    }

    fn load(&self, path: &Path) -> Result<Box<dyn PluginInstance>, PluginError> {
        info!(path = %path.display(), "Loading AviUtl plugin via bridge");

        // Check that the bridge executable exists
        if !self.bridge_exe.exists() {
            return Err(PluginError::LoadFailed(format!(
                "Bridge executable not found: {}",
                self.bridge_exe.display()
            )));
        }

        // Spawn bridge and load the plugin
        let mut bridge = AviUtlBridge::new(&self.bridge_exe)
            .map_err(|e| PluginError::BridgeError(e.to_string()))?;

        let _load_resp = bridge
            .load_plugin(&path.to_string_lossy())
            .map_err(|e| PluginError::BridgeError(e.to_string()))?;

        // Get plugin info
        let (name, track_n, check_n) = match bridge
            .get_plugin_info()
            .map_err(|e| PluginError::BridgeError(e.to_string()))?
        {
            BridgeResponse::PluginInfo {
                name,
                track_n,
                check_n,
            } => (name, track_n, check_n),
            BridgeResponse::Error { code, message } => {
                return Err(PluginError::LoadFailed(format!(
                    "Plugin info error {code}: {message}"
                )));
            }
            _ => {
                return Err(PluginError::BridgeError(
                    "Unexpected response to GetPluginInfo".into(),
                ));
            }
        };

        let info = PluginInfo {
            id: format!("aviutl.{}", name.to_lowercase()),
            name,
            kind: PluginKind::AviUtl,
            version: (1, 0),
            description: String::new(),
            category: "AviUtl".to_string(),
        };

        Ok(Box::new(AviUtlPluginInstance {
            info,
            bridge: Mutex::new(bridge),
            track_n,
            check_n,
        }))
    }

    fn kind(&self) -> PluginKind {
        PluginKind::AviUtl
    }
}

struct AviUtlPluginInstance {
    info: PluginInfo,
    bridge: Mutex<AviUtlBridge>,
    track_n: i32,
    check_n: i32,
}

// SAFETY: All bridge communication is serialized through the Mutex.
unsafe impl Send for AviUtlPluginInstance {}

impl PluginInstance for AviUtlPluginInstance {
    fn plugin_info(&self) -> &PluginInfo {
        &self.info
    }

    fn get_parameters(&self) -> Vec<ParamDescriptor> {
        let mut params = Vec::new();

        // Track bars → sliders
        for i in 0..self.track_n {
            params.push(ParamDescriptor {
                name: format!("track_{i}"),
                label: format!("Track {i}"),
                param_type: ParamType::Int,
                default: ParamValue::Int(0),
                min: Some(ParamValue::Int(0)),
                max: Some(ParamValue::Int(1000)),
                hint: String::new(),
            });
        }

        // Check boxes → booleans
        for i in 0..self.check_n {
            params.push(ParamDescriptor {
                name: format!("check_{i}"),
                label: format!("Check {i}"),
                param_type: ParamType::Bool,
                default: ParamValue::Bool(false),
                min: None,
                max: None,
                hint: String::new(),
            });
        }

        params
    }

    fn set_parameter(&mut self, _index: usize, _value: &ParamValue) -> Result<(), PluginError> {
        // TODO: Send SetTrackValues / SetCheckValues to bridge
        Ok(())
    }

    fn render(
        &mut self,
        ctx: &mut RenderContext<'_>,
        time: f64,
        input: FrameBuffer,
    ) -> Result<FrameBuffer, PluginError> {
        let cpu_input = input.as_cpu_frame()?;
        let frame_no = (time * ctx.fps) as i32;

        let mut bridge = self.bridge.lock();
        let result_data = bridge
            .process_frame(
                frame_no,
                cpu_input.width as i32,
                cpu_input.height as i32,
                &cpu_input.data,
            )
            .map_err(|e| PluginError::BridgeError(e.to_string()))?;

        let mut result = CpuFrame::new_rgba8(cpu_input.width, cpu_input.height);
        let copy_len = result.data.len().min(result_data.len());
        result.data[..copy_len].copy_from_slice(&result_data[..copy_len]);

        Ok(FrameBuffer::Cpu(result))
    }

    fn destroy(&mut self) {
        self.bridge.lock().shutdown();
    }
}
