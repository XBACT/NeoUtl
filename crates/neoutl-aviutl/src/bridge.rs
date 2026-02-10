use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use tracing::{error, info, warn};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::*;
use windows::core::PCWSTR;

use crate::protocol::*;

/// Bridge to a 32-bit AviUtl plugin via a child process.
///
/// Communication:
/// - Named pipe for commands/responses (JSON messages)
/// - Memory-mapped file for large pixel data
pub struct AviUtlBridge {
    child: Option<Child>,
    shared_mem: SharedMemory,
    _pipe_name: String,
    _shmem_name: String,
}

/// Memory-mapped file wrapper for sharing pixel data.
struct SharedMemory {
    handle: HANDLE,
    ptr: *mut u8,
    size: usize,
}

// SAFETY: SharedMemory is only accessed through the Mutex<AviUtlBridge>
unsafe impl Send for SharedMemory {}
unsafe impl Sync for SharedMemory {}

impl SharedMemory {
    fn create(name: &str, size: usize) -> Result<Self, BridgeError> {
        unsafe {
            let wide_name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();

            let handle = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                (size >> 32) as u32,
                size as u32,
                PCWSTR(wide_name.as_ptr()),
            )
            .map_err(|e| BridgeError::SharedMemory(format!("CreateFileMapping failed: {e}")))?;

            let ptr = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, size);
            if ptr.Value.is_null() {
                let _ = CloseHandle(handle);
                return Err(BridgeError::SharedMemory("MapViewOfFile returned null".into()));
            }

            Ok(Self {
                handle,
                ptr: ptr.Value as *mut u8,
                size,
            })
        }
    }

    fn write_at(&self, offset: usize, data: &[u8]) {
        assert!(offset + data.len() <= self.size);
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), self.ptr.add(offset), data.len());
        }
    }

    fn read_at(&self, offset: usize, len: usize) -> Vec<u8> {
        assert!(offset + len <= self.size);
        let mut buf = vec![0u8; len];
        unsafe {
            std::ptr::copy_nonoverlapping(self.ptr.add(offset), buf.as_mut_ptr(), len);
        }
        buf
    }
}

impl Drop for SharedMemory {
    fn drop(&mut self) {
        unsafe {
            if !self.ptr.is_null() {
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.ptr as _ });
            }
            if !self.handle.is_invalid() {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("Failed to create shared memory: {0}")]
    SharedMemory(String),

    #[error("Failed to spawn bridge process: {0}")]
    SpawnFailed(String),

    #[error("Bridge communication error: {0}")]
    Communication(String),

    #[error("Bridge process exited unexpectedly")]
    ProcessExited,

    #[error("Protocol error: {0}")]
    Protocol(String),
}

impl AviUtlBridge {
    /// Create a new bridge instance. Spawns the 32-bit bridge process.
    pub fn new(bridge_exe: &Path) -> Result<Self, BridgeError> {
        let id = std::process::id();
        let pipe_name = format!("NeoUtl_AviUtl_Pipe_{id}");
        let shmem_name = format!("NeoUtl_AviUtl_SharedMem_{id}");

        let shared_mem = SharedMemory::create(&shmem_name, SHARED_MEM_SIZE)?;

        info!(
            exe = %bridge_exe.display(),
            pipe = %pipe_name,
            shmem = %shmem_name,
            "Spawning AviUtl bridge process"
        );

        let child = Command::new(bridge_exe)
            .arg(format!("--pipe={pipe_name}"))
            .arg(format!("--shmem={shmem_name}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| BridgeError::SpawnFailed(e.to_string()))?;

        let mut bridge = Self {
            child: Some(child),
            shared_mem,
            _pipe_name: pipe_name,
            _shmem_name: shmem_name,
        };

        // Perform handshake
        bridge.send_command(&BridgeCommand::Handshake {
            version: PROTOCOL_VERSION,
        })?;

        Ok(bridge)
    }

    /// Send a command to the bridge process and receive the response.
    fn send_command(&mut self, cmd: &BridgeCommand) -> Result<BridgeResponse, BridgeError> {
        let child = self
            .child
            .as_mut()
            .ok_or(BridgeError::ProcessExited)?;

        let stdin = child
            .stdin
            .as_mut()
            .ok_or(BridgeError::Communication("No stdin".into()))?;
        let stdout = child
            .stdout
            .as_mut()
            .ok_or(BridgeError::Communication("No stdout".into()))?;

        // Send command
        let msg = encode_message(cmd);
        stdin
            .write_all(&msg)
            .map_err(|e| BridgeError::Communication(e.to_string()))?;
        stdin
            .flush()
            .map_err(|e| BridgeError::Communication(e.to_string()))?;

        // Read response header
        let mut header_bytes = [0u8; std::mem::size_of::<MessageHeader>()];
        stdout
            .read_exact(&mut header_bytes)
            .map_err(|e| BridgeError::Communication(e.to_string()))?;

        let header: &MessageHeader = bytemuck::from_bytes(&header_bytes);
        if !header.is_valid() {
            return Err(BridgeError::Protocol("Invalid magic in response".into()));
        }

        // Read payload
        let mut payload = vec![0u8; header.payload_size as usize];
        stdout
            .read_exact(&mut payload)
            .map_err(|e| BridgeError::Communication(e.to_string()))?;

        decode_message(&payload).map_err(BridgeError::Protocol)
    }

    /// Load a plugin in the bridge process.
    pub fn load_plugin(&mut self, path: &str) -> Result<BridgeResponse, BridgeError> {
        self.send_command(&BridgeCommand::LoadPlugin {
            path: path.to_string(),
        })
    }

    /// Get info about the loaded plugin.
    pub fn get_plugin_info(&mut self) -> Result<BridgeResponse, BridgeError> {
        self.send_command(&BridgeCommand::GetPluginInfo)
    }

    /// Process a frame through the AviUtl plugin.
    ///
    /// Writes the RGBA pixel data to shared memory, sends the command,
    /// and reads the result back.
    pub fn process_frame(
        &mut self,
        frame_no: i32,
        width: i32,
        height: i32,
        rgba_data: &[u8],
    ) -> Result<Vec<u8>, BridgeError> {
        let pixel_size = rgba_data.len() as u32;

        // Write input pixels to shared memory
        self.shared_mem.write_at(0, rgba_data);

        // Send process command
        let response = self.send_command(&BridgeCommand::ProcessFrame {
            frame_no,
            width,
            height,
            pixel_data_offset: 0,
            pixel_data_size: pixel_size,
        })?;

        match response {
            BridgeResponse::FrameReady {
                pixel_data_offset,
                pixel_data_size,
            } => {
                let result =
                    self.shared_mem
                        .read_at(pixel_data_offset as usize, pixel_data_size as usize);
                Ok(result)
            }
            BridgeResponse::Error { code, message } => Err(BridgeError::Communication(format!(
                "Plugin error {code}: {message}"
            ))),
            other => Err(BridgeError::Protocol(format!(
                "Unexpected response: {other:?}"
            ))),
        }
    }

    /// Shut down the bridge process gracefully.
    pub fn shutdown(&mut self) {
        if let Err(e) = self.send_command(&BridgeCommand::Shutdown) {
            warn!(error = %e, "Failed to send shutdown to bridge");
        }

        if let Some(mut child) = self.child.take() {
            match child.wait() {
                Ok(status) => info!(status = ?status, "Bridge process exited"),
                Err(e) => error!(error = %e, "Failed to wait for bridge process"),
            }
        }
    }
}

impl Drop for AviUtlBridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}
