use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tracing::error;

use crate::PluginError;

/// Sandbox for executing plugin FFI calls with crash protection.
///
/// Runs plugin code on a dedicated thread with a generous stack size,
/// catches panics, and enforces a timeout.
pub struct PluginSandbox {
    timeout: Duration,
    stack_size: usize,
}

impl PluginSandbox {
    pub fn new(timeout: Duration) -> Self {
        Self {
            timeout,
            stack_size: 8 * 1024 * 1024, // 8 MB stack for C++ plugins
        }
    }

    pub fn with_stack_size(mut self, size: usize) -> Self {
        self.stack_size = size;
        self
    }

    /// Execute a closure in the sandbox.
    ///
    /// The closure runs on a separate thread with panic catching.
    /// Returns an error if the closure panics or exceeds the timeout.
    pub fn execute<F, R>(&self, f: F) -> Result<R, PluginError>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let timeout = self.timeout;

        let handle = thread::Builder::new()
            .name("plugin-sandbox".into())
            .stack_size(self.stack_size)
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(f));
                let _ = tx.send(result);
            })
            .map_err(|e| PluginError::Crashed(format!("Failed to spawn sandbox thread: {e}")))?;

        match rx.recv_timeout(timeout) {
            Ok(Ok(result)) => {
                let _ = handle.join();
                Ok(result)
            }
            Ok(Err(panic_info)) => {
                let _ = handle.join();
                let msg = if let Some(s) = panic_info.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = panic_info.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "Unknown panic".to_string()
                };
                error!(msg = %msg, "Plugin panicked in sandbox");
                Err(PluginError::Crashed(msg))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                error!(timeout = ?timeout, "Plugin execution timed out");
                // The thread is still running — we cannot forcefully kill it,
                // but we can report the error. The thread will eventually
                // finish or be cleaned up when the process exits.
                Err(PluginError::Timeout(timeout))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(PluginError::Crashed(
                "Sandbox thread disconnected unexpectedly".into(),
            )),
        }
    }
}

impl Default for PluginSandbox {
    fn default() -> Self {
        Self::new(Duration::from_secs(30))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sandbox_success() {
        let sandbox = PluginSandbox::new(Duration::from_secs(5));
        let result = sandbox.execute(|| 42);
        assert_eq!(result.unwrap(), 42);
    }

    #[test]
    fn test_sandbox_catches_panic() {
        let sandbox = PluginSandbox::new(Duration::from_secs(5));
        let result: Result<i32, _> = sandbox.execute(|| {
            panic!("test panic");
        });
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), PluginError::Crashed(_)));
    }

    #[test]
    fn test_sandbox_timeout() {
        let sandbox = PluginSandbox::new(Duration::from_millis(100));
        let result: Result<i32, _> = sandbox.execute(|| {
            std::thread::sleep(Duration::from_secs(10));
            42
        });
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), PluginError::Timeout(_)));
    }
}
