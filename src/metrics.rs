use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeMetrics {
    pub cpu_time_ns: u64,
    pub cpu_throttled_ns: u64,
    pub memory_current_bytes: u64,
    pub memory_peak_bytes: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
}

impl Default for RuntimeMetrics {
    fn default() -> Self {
        RuntimeMetrics {
            cpu_time_ns: 0,
            cpu_throttled_ns: 0,
            memory_current_bytes: 0,
            memory_peak_bytes: 0,
            io_read_bytes: 0,
            io_write_bytes: 0,
        }
    }
}
