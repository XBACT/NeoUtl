//! IPC protocol between the 64-bit host and 32-bit AviUtl bridge process.
//!
//! Communication uses Named Pipes for commands/responses and
//! Memory-Mapped Files for large data (pixel buffers).

use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};

/// Maximum plugin name length in bytes.
pub const MAX_PLUGIN_NAME: usize = 256;

/// Shared memory region sizes.
pub const SHARED_MEM_SIZE: usize = 64 * 1024 * 1024; // 64 MB

/// Magic bytes for protocol validation.
pub const PROTOCOL_MAGIC: u32 = 0x4155_4632; // "AUF2"

/// Protocol version.
pub const PROTOCOL_VERSION: u32 = 1;

/// Command sent from host (64-bit) to bridge (32-bit).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BridgeCommand {
    /// Initialize the bridge with protocol version check.
    Handshake { version: u32 },

    /// Load an AviUtl plugin DLL.
    LoadPlugin { path: String },

    /// Unload the currently loaded plugin.
    UnloadPlugin,

    /// Get information about the loaded plugin.
    GetPluginInfo,

    /// Get the number and names of track bars (sliders).
    GetTrackInfo,

    /// Get the number and names of check boxes.
    GetCheckInfo,

    /// Set track bar values.
    SetTrackValues { values: Vec<i32> },

    /// Set check box values.
    SetCheckValues { values: Vec<i32> },

    /// Process a frame.
    /// Pixel data is in shared memory at the given offset.
    ProcessFrame {
        frame_no: i32,
        width: i32,
        height: i32,
        /// Offset into shared memory where input RGBA data starts.
        pixel_data_offset: u32,
        /// Byte size of the pixel data.
        pixel_data_size: u32,
    },

    /// Gracefully shut down the bridge process.
    Shutdown,
}

/// Response from bridge (32-bit) to host (64-bit).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BridgeResponse {
    /// Handshake acknowledged.
    HandshakeOk,

    /// Generic success.
    Ok,

    /// Plugin info.
    PluginInfo {
        name: String,
        /// Number of track bars.
        track_n: i32,
        /// Number of check boxes.
        check_n: i32,
    },

    /// Track bar info.
    TrackInfo {
        names: Vec<String>,
        defaults: Vec<i32>,
        mins: Vec<i32>,
        maxs: Vec<i32>,
    },

    /// Check box info.
    CheckInfo {
        names: Vec<String>,
        defaults: Vec<i32>,
    },

    /// Frame processing complete.
    /// Result pixel data is in shared memory at the given offset.
    FrameReady {
        pixel_data_offset: u32,
        pixel_data_size: u32,
    },

    /// An error occurred.
    Error { code: i32, message: String },
}

/// Header for each message on the Named Pipe.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct MessageHeader {
    /// Protocol magic for validation.
    pub magic: u32,
    /// Total message size (header + payload).
    pub total_size: u32,
    /// Payload size.
    pub payload_size: u32,
    /// Reserved for future use.
    pub reserved: u32,
}

impl MessageHeader {
    pub fn new(payload_size: u32) -> Self {
        Self {
            magic: PROTOCOL_MAGIC,
            total_size: std::mem::size_of::<Self>() as u32 + payload_size,
            payload_size,
            reserved: 0,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.magic == PROTOCOL_MAGIC
    }
}

/// Encode a command/response to bytes for pipe transmission.
pub fn encode_message<T: Serialize>(msg: &T) -> Vec<u8> {
    let payload = serde_json::to_vec(msg).expect("Failed to serialize message");
    let header = MessageHeader::new(payload.len() as u32);
    let header_bytes = bytemuck::bytes_of(&header);

    let mut buf = Vec::with_capacity(header_bytes.len() + payload.len());
    buf.extend_from_slice(header_bytes);
    buf.extend_from_slice(&payload);
    buf
}

/// Decode a message from bytes (header already stripped).
pub fn decode_message<T: for<'de> Deserialize<'de>>(payload: &[u8]) -> Result<T, String> {
    serde_json::from_slice(payload).map_err(|e| format!("Decode error: {e}"))
}
