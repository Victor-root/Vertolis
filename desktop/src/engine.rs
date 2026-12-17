use std::path::Path;
use std::process::ExitStatus;
use std::process::Stdio;

use anyhow::Context;
use anyhow::Result;
use tokio::process::Child;
use tokio::process::Command;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::AssignProcessToJobObject;
use windows::Win32::System::JobObjects::CreateJobObjectW;
use windows::Win32::System::JobObjects::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
use windows::Win32::System::JobObjects::JOBOBJECT_EXTENDED_LIMIT_INFORMATION;
use windows::Win32::System::JobObjects::JobObjectExtendedLimitInformation;
use windows::Win32::System::JobObjects::SetInformationJobObject;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::core::PCWSTR;

use crate::output;
use crate::paths::Installed;
use crate::paths::User;
use crate::performance::Measures;
use crate::screen::Screen;
use crate::settings::Settings;

const MAX_CPUS: usize = 4;
const GUEST_CID: &str = "3";
/// Android's services open these serial ports and wait for them to exist.
const SERIAL_PORTS: std::ops::RangeInclusive<u32> = 1..=20;
/// Android writes its log to this one.
const LOG_PORT: u32 = 3;
const LOG_LEVEL: &str = "warn";
const KERNEL_PARAMETERS: &str = "audit=1 panic=-1 8250.nr_uarts=1 binder.impl=rust cma=0 \
    firmware_class.path=/first_stage_ramdisk/system/etc/firmware/ loop.max_part=7 init=/init";
/// The tables of disks that the image has. The second one adds the ARM translator.
const DISKS: &str = "cf.f2fs.hctr2";
const ARM_DISKS: &str = "vertolis_arm";
const GPU: &str = "backend=gfxstream,context-types=gfxstream-vulkan:gfxstream-composer,egl=false,gles=false,\
    glx=false,surfaceless=false,vulkan=true,wsi=vk,audio-device-mode=one-global";
/// Read by the window manager added to the engine.
const WINDOW_OWNER: &str = "VERTOLIS_WINDOW_OWNER";
/// Makes the network card of the engine pass on what devices and apps say to find each other.
const SHARED_NETWORK: &str = "VERTOLIS_SHARED_NETWORK";
/// Software drivers return memory that the virtual machine cannot map unless gfxstream allocates it.
const SOFTWARE_VULKAN: &str = "renderer-features=VulkanAllocateHostMemory:enabled,";

fn read_only(disk: &Path) -> String {
    format!("path={},ro=true,sparse=false", disk.display())
}

/// The virtual machine. Windows ends it with this program, even if this program crashes.
pub struct Engine {
    process: Child,
    _job: Job,
    _measures: Option<Measures>,
}

impl Engine {
    pub fn start(
        installed: &Installed,
        user: &User,
        settings: &Settings,
        translator: Option<&Path>,
        host_id: &str,
        window_owner: isize,
    ) -> Result<Self> {
        let Screen {
            width,
            height,
            refresh_rate,
        } = Screen::current();
        let gpu = format!(
            "{GPU},displays=[[mode=windowed[{width},{height}],dpi=[160,160],refresh-rate={refresh_rate}]]"
        );
        let cpus = std::thread::available_parallelism().map_or(1, |n| n.get().min(MAX_CPUS));
        let (output, engine_output) = std::io::pipe()?;
        let android_log = format!(r"\\.\pipe\vertolis-log-{host_id}");

        let mut command = Command::new(&installed.engine);
        command
            .args(["--log-level", LOG_LEVEL, "run-mp"])
            .args([
                "--cpus",
                &cpus.to_string(),
                "--mem",
                &settings.memory_mib.to_string(),
            ])
            .args(["--host-guid", host_id, "--cid", GUEST_CID])
            .args(["--block", &read_only(&installed.system_disk)])
            .args(["--block", &format!("path={}", user.data_disk.display())])
            .args(
                translator
                    .iter()
                    .flat_map(|disk| ["--block".into(), read_only(disk)]),
            )
            .args([
                "--input",
                &format!("multi-touch[path=nil,width={width},height={height}]"),
            ])
            .arg("--initrd")
            .arg(if settings.root {
                &installed.root_ramdisk
            } else {
                &installed.ramdisk
            })
            .arg("-p")
            .arg(format!(
                "{KERNEL_PARAMETERS} androidboot.fstab_suffix={} bootconfig",
                if translator.is_some() { ARM_DISKS } else { DISKS }
            ));
        for port in SERIAL_PORTS {
            let output = match port {
                LOG_PORT => format!("type=namedpipe,path={android_log}"),
                _ => "type=sink".into(),
            };
            command.args([
                "--serial",
                &format!("hardware=virtio-console,num={port},{output}"),
            ]);
        }
        match &settings.software_vulkan {
            Some(driver) => command
                .env("VK_DRIVER_FILES", driver)
                .env("VK_ICD_FILENAMES", driver)
                .args(["--gpu", &format!("{SOFTWARE_VULKAN}{gpu}")]),
            None => command.args(["--gpu", &gpu]),
        };
        command
            .arg(&installed.kernel)
            .env(WINDOW_OWNER, window_owner.to_string())
            .env(SHARED_NETWORK, if settings.shared_network { "1" } else { "0" })
            .stdin(Stdio::null())
            .stdout(engine_output.try_clone()?)
            .stderr(engine_output)
            .creation_flags(CREATE_NO_WINDOW.0)
            .kill_on_drop(true);

        let job = Job::new()?;
        let process = command
            .spawn()
            .with_context(|| format!("cannot start {}", installed.engine.display()))?;
        job.assign(&process)?;
        output::follow_engine(output);
        output::follow_android(android_log);
        let measures = process.id().map(Measures::start);
        Ok(Self {
            process,
            _job: job,
            _measures: measures,
        })
    }

    /// Completes when Android powers off or the engine fails.
    pub async fn wait(&mut self) -> Result<ExitStatus> {
        Ok(self.process.wait().await?)
    }

    pub fn id(&self) -> Option<u32> {
        self.process.id()
    }

    pub fn has_stopped(&mut self) -> bool {
        !matches!(self.process.try_wait(), Ok(None))
    }
}

struct Job(HANDLE);

impl Job {
    fn new() -> Result<Self> {
        // SAFETY: a job needs neither attributes nor a name.
        let job = Self(unsafe { CreateJobObjectW(None, PCWSTR::null()) }.context("cannot create a job")?);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `limits` is the structure that this information class expects, with its real size.
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        }
        .context("cannot configure the job")?;
        Ok(job)
    }

    fn assign(&self, process: &Child) -> Result<()> {
        let process = process.raw_handle().context("the engine stopped at once")?;
        // SAFETY: both handles are open, `process` belongs to a child that was not waited for.
        unsafe { AssignProcessToJobObject(self.0, HANDLE(process)) }
            .context("cannot tie the engine to this program")
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle was created by `new` and is closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
