//! Runs Android in the background and opens its apps on the Windows desktop.

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod adb;
mod agent;
mod android;
mod app;
mod background;
mod battery;
mod client;
mod clipboard;
mod desktop;
mod disk;
mod download;
mod engine;
mod firewall;
mod format;
mod hardware;
mod home;
mod hypervisor;
mod installer;
mod journal;
mod keyboard;
mod library;
mod message;
mod microg;
mod network;
mod notifications;
mod output;
mod paths;
mod performance;
mod placement;
mod preferences;
mod registry;
mod relay;
mod resources;
mod screen;
mod session;
mod settings;
mod shell;
mod text;
mod translator;
mod waiting;

use std::os::windows::io::AsRawHandle;
use std::process::ExitCode;

use anyhow::Result;
use anyhow::bail;
use journal::Wanted;
use message::Request;
use settings::Place;
use text::Text;
use windows::Win32::System::Console::ATTACH_PARENT_PROCESS;
use windows::Win32::System::Console::AttachConsole;

const USAGE: &str = "usage: vertolis phone | launch <package> | install <file> | uninstall <package> | apps | journal [tag...] | status | stop | register | unregister | check | firewall check|open|close";

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    // Shortcuts must not open a console, and a program that has none can still use the one it was
    // started from. Output that goes to a file or to another program must stay as it is.
    let has_output = !std::io::stdout().as_raw_handle().is_null()
        // SAFETY: trivially safe, it fails when there is none.
        || unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // The programs that change the firewall read the exit code.
    let is_quiet = arguments.first().is_some_and(|command| command == "firewall");
    match run(&arguments).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if has_output {
                eprintln!("{e:#}");
            } else if !is_quiet {
                shell::show_error(&format!("{e:#}"));
            }
            ExitCode::FAILURE
        }
    }
}

async fn run(arguments: &[String]) -> Result<()> {
    let request = match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [client::BACKGROUND_COMMAND] => return background::run().await,
        ["launch", package] => Request::Launch {
            package: package.to_string(),
            place: Place::Window,
        },
        ["phone"] => Request::OpenPhone { at_home: false },
        ["install", file] => return client::install(&std::path::absolute(file)?).await,
        ["uninstall", package] => Request::Uninstall {
            package: package.to_string(),
        },
        ["register"] => return shell::register_file_types(),
        ["unregister"] => return unregister(),
        ["check"] if hypervisor::is_available() => return Ok(()),
        ["check"] => bail!(Text::NoVirtualization.localized()),
        ["firewall", command] => return change_firewall(command),
        ["apps"] => Request::Apps,
        ["journal", tags @ ..] => {
            let wanted = Wanted {
                tags: tags.iter().map(ToString::to_string).collect(),
                most: usize::MAX,
                ..Wanted::default()
            };
            let text = client::send(&Request::JournalText(wanted)).await?;
            print!("{}", text.as_str().unwrap_or_default());
            return Ok(());
        }
        ["status"] => Request::Status,
        ["stop"] => Request::Stop,
        _ => bail!(USAGE),
    };
    println!("{:#}", client::send(&request).await?);
    Ok(())
}

/// `open` and `close` need an administrator. `check` fails if the firewall keeps the devices out.
fn change_firewall(command: &str) -> Result<()> {
    shell::initialize()?;
    match command {
        "check" if firewall::is_open()? => Ok(()),
        "check" => bail!("the firewall keeps the devices of the network out"),
        "open" => firewall::open(),
        "close" => firewall::close(),
        _ => bail!(USAGE),
    }
}

/// Removes every trace of Vertolis and its apps outside its own files.
fn unregister() -> Result<()> {
    let user = paths::User::locate()?;
    library::Library::load(user.library, user.icons)?.clear()?;
    shell::unregister_file_types()
}
