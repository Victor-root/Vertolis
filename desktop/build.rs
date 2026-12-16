fn main() -> std::io::Result<()> {
    let icon = "../setup/Assets/Vertolis.ico";
    println!("cargo::rerun-if-changed={icon}");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new().set_icon(icon).compile()?;
    }
    Ok(())
}
