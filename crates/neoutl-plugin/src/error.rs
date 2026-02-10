use thiserror::Error;

#[derive(Debug, Error)]
pub enum PluginError {
    #[error("Failed to load plugin library: {0}")]
    LoadFailed(String),

    #[error("Symbol not found: {0}")]
    SymbolNotFound(String),

    #[error("Plugin crashed: {0}")]
    Crashed(String),

    #[error("Plugin timed out after {0:?}")]
    Timeout(std::time::Duration),

    #[error("Render failed: {0}")]
    RenderFailed(String),

    #[error("Invalid parameter: {0}")]
    InvalidParam(String),

    #[error("Unsupported pixel format: {0:?}")]
    UnsupportedFormat(super::PixelFormat),

    #[error("Bridge communication error: {0}")]
    BridgeError(String),

    #[error("Plugin returned error code: {0}")]
    PluginReturnCode(i32),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}
