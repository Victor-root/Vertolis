use std::path::Path;
use std::process::Command;

const ICON: &str = "../setup/Assets/Vertolis.ico";

fn main() -> std::io::Result<()> {
    let version = version();
    println!("cargo::rustc-env=VERTOLIS_VERSION={version}");
    println!("cargo::rerun-if-changed={ICON}");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set("ProductName", "Vertolis")
            .set("FileDescription", "Vertolis")
            .set("ProductVersion", &version)
            .compile()?;
    }
    Ok(())
}

/// The number of the version, then the commit that it was made from.
fn version() -> String {
    let number = env!("CARGO_PKG_VERSION");
    // Both change with each commit.
    for file in ["HEAD", "logs/HEAD"] {
        if let Some(path) = git(&["rev-parse", "--git-path", file]).filter(|path| Path::new(path).exists()) {
            println!("cargo::rerun-if-changed={path}");
        }
    }
    match git(&["rev-parse", "--short=7", "HEAD"]) {
        Some(commit) => format!("{number}-{commit}"),
        None => number.into(),
    }
}

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim().to_string())
}
