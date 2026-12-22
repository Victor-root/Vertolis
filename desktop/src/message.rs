//! JSON messages with a length prefix, shared by the agent and the command line connections.

use std::io;
use std::path::PathBuf;

use anyhow::Result;
use anyhow::bail;
use serde::Deserialize;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;

use crate::home::Home;
use crate::journal::Wanted;
use crate::library::AppChange;
use crate::settings::Place;

const MAX_MESSAGE: usize = 1 << 20;

/// What the other programs of Vertolis ask the background program to do.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    Launch {
        package: String,
        place: Place,
    },
    /// Opens the whole phone, in the main window when it has room for it.
    OpenPhone {
        #[serde(default)]
        at_home: bool,
    },
    /// Where the main window keeps room for the phone, or none while it does not show it.
    Home {
        place: Option<Home>,
    },
    ClosePhone,
    /// Answered by several replies, see `Reply`.
    Install {
        path: PathBuf,
    },
    Uninstall {
        package: String,
    },
    Apps,
    /// All that the main window shows, at once.
    Overview,
    /// Reads again what Android knows of an app.
    Refresh {
        package: String,
    },
    ChangeApp {
        package: String,
        change: AppChange,
    },
    Allow {
        package: String,
        permission: String,
        granted: bool,
    },
    UseHighResolution {
        package: String,
        wanted: bool,
    },
    ForceStop {
        package: String,
    },
    ClearCache {
        package: String,
    },
    ClearData {
        package: String,
    },
    Journal(Wanted),
    JournalText(Wanted),
    ForgetJournal,
    Settings,
    /// Whether it is on this computer.
    IsDownloaded {
        download: Download,
    },
    /// Answered by several replies.
    Download {
        download: Download,
    },
    /// Replaces some of the settings.
    ChangeSettings(serde_json::Map<String, serde_json::Value>),
    Status,
    /// What Android costs to this computer right now.
    Resources,
    Stop,
    /// Stops Android and starts it again, with the phone where it was.
    Restart,
    /// A button under the phone in the main window.
    Press {
        button: Button,
    },
    /// Answered by the path of the picture.
    Screenshot,
    StartRecording,
    /// Answered by the path of the video.
    StopRecording,
    /// Turns the phone sideways, or back. Answered by whether it is sideways.
    TurnPhone,
    /// Fades the phone out before the main window gives it another shape, which it takes behind the veil.
    /// Without a change, it fades back in.
    VeilPhone {
        on: bool,
    },
}

/// What Vertolis downloads when the user wants it, as it does not come with Vertolis.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Download {
    /// The translator of ARM apps.
    Translator,
    #[serde(rename = "microg")]
    MicroG,
}

/// The buttons of a phone, which the main window draws under it instead of Android.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    Back,
    Home,
    Recents,
    VolumeDown,
    VolumeUp,
    Power,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    /// The part of the file that has been transferred, from 0 to 1.
    Progress(f64),
    /// What the file contains. The client answers with a `Decision`.
    Package(serde_json::Value),
    /// The last reply to a request that succeeded.
    Result(serde_json::Value),
    Error(String),
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Install,
    Cancel,
}

pub async fn write<T: Serialize>(stream: &mut (impl AsyncWrite + Unpin), message: &T) -> Result<()> {
    let body = serde_json::to_vec(message)?;
    if body.len() > MAX_MESSAGE {
        bail!("message of {} bytes is too long", body.len());
    }
    let mut frame = (body.len() as u32).to_le_bytes().to_vec();
    frame.extend(body);
    stream.write_all(&frame).await?;
    stream.flush().await?;
    Ok(())
}

pub async fn read<T: DeserializeOwned>(stream: &mut (impl AsyncRead + Unpin)) -> Result<T> {
    let length = stream.read_u32_le().await? as usize;
    if length > MAX_MESSAGE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message is too long").into());
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await?;
    Ok(serde_json::from_slice(&body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn messages_survive_a_round_trip() {
        let (mut left, mut right) = tokio::io::duplex(64);
        let sent = Request::Launch {
            package: "org.example.notes".into(),
            place: Place::Window,
        };
        let (written, received) = tokio::join!(write(&mut left, &sent), read::<Request>(&mut right));
        written.unwrap();
        assert_eq!(received.unwrap(), sent);
    }

    #[tokio::test]
    async fn oversized_messages_are_refused_before_allocating() {
        let mut stream: &[u8] = &u32::MAX.to_le_bytes();
        assert!(read::<Request>(&mut stream).await.is_err());
    }
}
