//! Measures what the engine costs to this computer.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Foundation::HLOCAL;
use windows::Win32::Foundation::LocalFree;
use windows::Win32::System::Diagnostics::ToolHelp::CreateToolhelp32Snapshot;
use windows::Win32::System::Diagnostics::ToolHelp::PROCESSENTRY32W;
use windows::Win32::System::Diagnostics::ToolHelp::Process32FirstW;
use windows::Win32::System::Diagnostics::ToolHelp::Process32NextW;
use windows::Win32::System::Diagnostics::ToolHelp::TH32CS_SNAPPROCESS;
use windows::Win32::System::Diagnostics::ToolHelp::TH32CS_SNAPTHREAD;
use windows::Win32::System::Diagnostics::ToolHelp::THREADENTRY32;
use windows::Win32::System::Diagnostics::ToolHelp::Thread32First;
use windows::Win32::System::Diagnostics::ToolHelp::Thread32Next;
use windows::Win32::System::Performance::PDH_FMT_COUNTERVALUE_ITEM_W;
use windows::Win32::System::Performance::PDH_FMT_DOUBLE;
use windows::Win32::System::Performance::PDH_HCOUNTER;
use windows::Win32::System::Performance::PDH_HQUERY;
use windows::Win32::System::Performance::PdhAddEnglishCounterW;
use windows::Win32::System::Performance::PdhCloseQuery;
use windows::Win32::System::Performance::PdhCollectQueryData;
use windows::Win32::System::Performance::PdhGetFormattedCounterArrayW;
use windows::Win32::System::Performance::PdhOpenQueryW;
use windows::Win32::System::ProcessStatus::K32GetProcessMemoryInfo;
use windows::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS_EX2;
use windows::Win32::System::Threading::GetProcessTimes;
use windows::Win32::System::Threading::GetThreadDescription;
use windows::Win32::System::Threading::GetThreadTimes;
use windows::Win32::System::Threading::OpenProcess;
use windows::Win32::System::Threading::OpenThread;
use windows::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;
use windows::Win32::System::Threading::THREAD_QUERY_LIMITED_INFORMATION;
use windows::core::PCWSTR;
use windows::core::w;

use crate::journal;

const PAUSE: Duration = Duration::from_secs(2);
/// Threads below this share of a core are only counted in the total.
const WORTH_NAMING: f64 = 0.01;
const PERCENT_PER_CORE: f64 = 100.0;

/// Measures while it exists.
pub struct Measures(Arc<AtomicBool>);

impl Measures {
    /// The engine has several processes, all started by the one that is given.
    pub fn start(engine: u32) -> Self {
        let is_wanted = Arc::new(AtomicBool::new(true));
        let wanted = is_wanted.clone();
        thread::spawn(move || {
            let mut sampler = Sampler::new(engine);
            while wanted.load(Ordering::Relaxed) {
                if journal::is_detailed() {
                    log::debug!("{}", sampler.measure());
                }
                thread::sleep(PAUSE);
            }
        });
        Self(is_wanted)
    }
}

impl Drop for Measures {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

struct Sampler {
    engine: u32,
    last: Instant,
    /// The time that each thread has spent working, in seconds.
    spent: HashMap<u32, f64>,
    graphics: Option<Graphics>,
}

impl Sampler {
    fn new(engine: u32) -> Self {
        Self {
            engine,
            last: Instant::now(),
            spent: HashMap::new(),
            graphics: Graphics::new(),
        }
    }

    fn measure(&mut self) -> String {
        let processes = family(self.engine);
        let elapsed = self.last.elapsed().as_secs_f64();
        self.last = Instant::now();
        let mut spent = HashMap::new();
        let mut shares: BTreeMap<String, f64> = BTreeMap::new();
        let mut total = 0.0;
        for thread in threads(&processes) {
            let Some((name, time)) = work(thread) else {
                continue;
            };
            if let Some(before) = self.spent.get(&thread) {
                let share = (time - before) / elapsed;
                total += share;
                *shares.entry(name).or_default() += share;
            }
            spent.insert(thread, time);
        }
        self.spent = spent;
        let mut shares: Vec<_> = shares
            .into_iter()
            .filter(|(_, share)| *share >= WORTH_NAMING)
            .collect();
        shares.sort_by(|a, b| b.1.total_cmp(&a.1));
        let shares: Vec<_> = shares
            .iter()
            .map(|(name, share)| format!("{name} {share:.2}"))
            .collect();
        let memory = total_memory(&processes);
        let graphics = self
            .graphics
            .as_ref()
            .map_or_else(String::new, |graphics| graphics.measure(&processes));
        format!(
            "processor={:.0}% of one core ({}) memory={}MB {graphics}",
            total * PERCENT_PER_CORE,
            shares.join(", "),
            memory >> 20
        )
    }
}

/// A handle that Windows closes with this value.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is open and closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The engine and every process that it started.
pub fn family(engine: u32) -> Vec<u32> {
    let mut members = vec![engine];
    // SAFETY: the structure has the size that it declares and outlives the calls.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map(Handle) else {
            return members;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot.0, &mut entry);
        while next.is_ok() {
            if members.contains(&entry.th32ParentProcessID) {
                members.push(entry.th32ProcessID);
            }
            next = Process32NextW(snapshot.0, &mut entry);
        }
    }
    members
}

fn threads(processes: &[u32]) -> Vec<u32> {
    let mut threads = Vec::new();
    // SAFETY: the structure has the size that it declares and outlives the calls.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).map(Handle) else {
            return threads;
        };
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut next = Thread32First(snapshot.0, &mut entry);
        while next.is_ok() {
            if processes.contains(&entry.th32OwnerProcessID) {
                threads.push(entry.th32ThreadID);
            }
            next = Thread32Next(snapshot.0, &mut entry);
        }
    }
    threads
}

/// The name of a thread and the time that it has spent working, in seconds.
fn work(thread: u32) -> Option<(String, f64)> {
    // SAFETY: every structure outlives the call that fills it, and the name is freed as documented.
    unsafe {
        let thread = Handle(OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, thread).ok()?);
        let [mut created, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
        GetThreadTimes(thread.0, &mut created, &mut ended, &mut kernel, &mut user).ok()?;
        let name = GetThreadDescription(thread.0)
            .map(|name| {
                let text = name.to_string().unwrap_or_default();
                LocalFree(Some(HLOCAL(name.0.cast())));
                text
            })
            .unwrap_or_default();
        // Some names end with an address, which says nothing.
        let name = match name.split('<').next() {
            None | Some("") => "unnamed".into(),
            Some(name) => name.into(),
        };
        Some((name, seconds(kernel) + seconds(user)))
    }
}

/// The time that a process has spent working, in seconds.
pub fn work_of(process: u32) -> Option<f64> {
    // SAFETY: every structure outlives the call that fills it.
    unsafe {
        let process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        let [mut created, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
        GetProcessTimes(process.0, &mut created, &mut ended, &mut kernel, &mut user).ok()?;
        Some(seconds(kernel) + seconds(user))
    }
}

/// Windows counts by tenths of a microsecond.
fn seconds(time: FILETIME) -> f64 {
    let ticks = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    ticks as f64 / 1e7
}

/// The memory of Android belongs to several processes at once, and is counted only where most of it is.
pub fn total_memory(processes: &[u32]) -> u64 {
    let used: Vec<_> = processes.iter().filter_map(|process| memory(*process)).collect();
    let own: u64 = used.iter().map(|(own, _)| own).sum();
    let shared = used.iter().map(|(_, shared)| *shared).max().unwrap_or_default();
    own + shared
}

/// What only this process uses, and what others may use as well, in bytes.
fn memory(process: u32) -> Option<(u64, u64)> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2::default();
    let size = size_of_val(&counters) as u32;
    // SAFETY: the structure has the size that is passed and outlives the call.
    unsafe {
        let process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        K32GetProcessMemoryInfo(process.0, (&raw mut counters).cast(), size)
            .ok()
            .ok()?;
    }
    let own = counters.PrivateWorkingSetSize;
    Some((own as u64, counters.WorkingSetSize.saturating_sub(own) as u64))
}

/// The counters that the task manager also shows.
struct Graphics {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    /// On the card itself, then in the memory of the computer, which is all that an integrated chip has.
    memory: [PDH_HCOUNTER; 2],
}

impl Graphics {
    fn new() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: every value outlives the call that fills it.
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut counters = [PDH_HCOUNTER::default(); 3];
            let names = [
                w!(r"\GPU Engine(*)\Utilization Percentage"),
                w!(r"\GPU Process Memory(*)\Dedicated Usage"),
                w!(r"\GPU Process Memory(*)\Shared Usage"),
            ];
            let mut is_missing = false;
            for (name, counter) in names.into_iter().zip(&mut counters) {
                is_missing |= PdhAddEnglishCounterW(query, name, 0, counter) != 0;
            }
            let [engines, dedicated, shared] = counters;
            let graphics = Self {
                query,
                engines,
                memory: [dedicated, shared],
            };
            // The first values only serve as a start for the next ones.
            (!is_missing && PdhCollectQueryData(query) == 0).then_some(graphics)
        }
    }

    fn measure(&self, processes: &[u32]) -> String {
        // SAFETY: the query is open.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return "graphics=unknown".into();
        }
        let of_engine = |(name, value): (String, f64)| {
            let process = name.strip_prefix("pid_")?.split('_').next()?.parse().ok()?;
            processes.contains(&process).then_some((name, value))
        };
        let mut uses: BTreeMap<String, f64> = BTreeMap::new();
        for (name, value) in values(self.engines).into_iter().filter_map(of_engine) {
            let kind = name.rsplit_once("engtype_").map_or("other", |(_, kind)| kind);
            *uses.entry(kind.to_string()).or_default() += value;
        }
        let uses: Vec<_> = uses
            .iter()
            .filter(|(_, value)| **value >= 0.5)
            .map(|(kind, value)| format!("{kind} {value:.0}%"))
            .collect();
        let [dedicated, shared] = self.memory.map(|counter| {
            let total = values(counter)
                .into_iter()
                .filter_map(of_engine)
                .fold(0.0, |total, (_, value)| total + value);
            total / f64::from(1 << 20)
        });
        format!(
            "graphics=({}) graphics_memory={dedicated:.0}MB, {shared:.0}MB shared with the processor",
            if uses.is_empty() {
                "idle".into()
            } else {
                uses.join(", ")
            }
        )
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        // SAFETY: the query is open and closed only here.
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// The value of each instance of a counter.
fn values(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let (mut size, mut count) = (0, 0);
    // SAFETY: the first call only asks for the size. The buffer of the second one has that size, is
    // aligned for its items, and the names that they point to are inside it.
    unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
        let items = (size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
        let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); items];
        if items == 0
            || PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(buffer.as_mut_ptr()),
            ) != 0
        {
            return Vec::new();
        }
        buffer[..count as usize]
            .iter()
            .filter_map(|item| Some((item.szName.to_string().ok()?, item.FmtValue.Anonymous.doubleValue)))
            .collect()
    }
}
