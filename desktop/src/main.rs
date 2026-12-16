//! Runs Android in the background and opens its apps on the Windows desktop.

mod agent;
mod android;
mod app;
mod background;
mod client;
mod desktop;
mod disk;
mod engine;
mod keyboard;
mod message;
mod paths;
mod placement;
mod preferences;
mod screen;
mod session;
mod settings;
mod text;

use anyhow::Result;
use anyhow::bail;
use message::Request;

const USAGE: &str = "usage: vertolis launch <package> | apps | status | stop";

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let request = match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [client::BACKGROUND_COMMAND] => return background::run().await,
        ["launch", package] => Request::Launch {
            package: package.to_string(),
        },
        ["apps"] => Request::Apps,
        ["status"] => Request::Status,
        ["stop"] => Request::Stop,
        _ => bail!(USAGE),
    };
    println!("{:#}", client::send(&request).await?);
    Ok(())
}
