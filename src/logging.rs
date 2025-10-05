use tracing_subscriber::{fmt, EnvFilter};

/// Configures structured logging output with JSON formatting.
pub fn init_logging() {
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    fmt().with_env_filter(env_filter).json().init();
}
