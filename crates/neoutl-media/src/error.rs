use thiserror::Error;

#[derive(Debug, Error)]
pub enum MediaError {
    #[error("Failed to open media file: {0}")]
    OpenFailed(String),

    #[error("Unsupported codec: {0}")]
    UnsupportedCodec(String),

    #[error("Decode error at frame {frame}: {message}")]
    DecodeFailed { frame: i64, message: String },

    #[error("Encode error: {0}")]
    EncodeFailed(String),

    #[error("Seek failed to timestamp {0}")]
    SeekFailed(i64),

    #[error("No video stream found")]
    NoVideoStream,

    #[error("No audio stream found")]
    NoAudioStream,

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}
