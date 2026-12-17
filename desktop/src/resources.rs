//! What Android costs to this computer right now, for the main window.

use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use windows::Win32::Storage::FileSystem::GetCompressedFileSizeW;
use windows::Win32::System::SystemInformation::GlobalMemoryStatusEx;
use windows::Win32::System::SystemInformation::MEMORYSTATUSEX;
use windows::core::HSTRING;

use crate::agent::Agent;
use crate::performance;

const PERCENT: f64 = 100.0;

/// What Android has read and written since it started, in bytes, as it counts it.
#[derive(Clone, Copy, Default, Deserialize)]
pub struct Counters {
    disk_read: u64,
    disk_written: u64,
    network_received: u64,
    network_sent: u64,
}

struct Sample {
    at: Instant,
    /// The time that the processes of the engine have worked, in seconds.
    work: f64,
    counters: Counters,
}

/// Rates are counted from one measure to the next.
#[derive(Default)]
pub struct Resources {
    last: Option<Sample>,
}

impl Resources {
    pub async fn measure(&mut self, engine: u32, agent: &Agent, data_disk: &Path) -> Result<Value> {
        let processes = performance::family(engine);
        let work: f64 = processes
            .iter()
            .filter_map(|process| performance::work_of(*process))
            .sum();
        let counters = agent.counters().await?;
        let sample = Sample {
            at: Instant::now(),
            work,
            counters,
        };
        let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
        let rates = self.last.as_ref().map(|last| {
            let seconds = sample.at.duration_since(last.at).as_secs_f64().max(f64::EPSILON);
            let rate = |now: u64, before: u64| (now.saturating_sub(before) as f64 / seconds).round();
            json!({
                // A process that ended takes its time away, which is no negative work.
                "processor": ((sample.work - last.work) / seconds / cores as f64 * PERCENT).clamp(0.0, PERCENT),
                "disk_read": rate(counters.disk_read, last.counters.disk_read),
                "disk_written": rate(counters.disk_written, last.counters.disk_written),
                "network_received": rate(counters.network_received, last.counters.network_received),
                "network_sent": rate(counters.network_sent, last.counters.network_sent),
            })
        });
        self.last = Some(sample);
        Ok(json!({
            "cores": cores,
            "memory": performance::total_memory(&processes),
            "computer_memory": computer_memory(),
            "storage": space_taken(data_disk),
            "rates": rates,
        }))
    }
}

fn computer_memory() -> u64 {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure has the size that it declares and outlives the call.
    unsafe { GlobalMemoryStatusEx(&mut status) }.map_or(0, |()| status.ullTotalPhys)
}

/// The disk of the apps is sparse: its size says nothing of the room that it takes.
fn space_taken(disk: &Path) -> u64 {
    let mut high = 0;
    // SAFETY: the path is a valid string, and `high` outlives the call.
    let low = unsafe { GetCompressedFileSizeW(&HSTRING::from(disk.as_os_str()), Some(&mut high)) };
    u64::from(high) << 32 | u64::from(low)
}
