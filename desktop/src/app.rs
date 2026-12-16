//! An Android app as the desktop presents it.

use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::Deserialize;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const ICON_HEADER: usize = 6;
const ICON_ENTRY: usize = 16;

#[derive(Debug, Deserialize)]
pub struct App {
    pub package: String,
    pub label: String,
    pub portrait: bool,
    /// Square PNG pictures in base64, one for each size.
    icons: Vec<String>,
}

impl App {
    /// Writes the Windows icon of the app in `directory` and returns its path.
    pub fn save_icon(&self, directory: &Path) -> Result<PathBuf> {
        if !is_package_name(&self.package) {
            bail!("invalid package name {:?}", self.package);
        }
        let pictures = self
            .icons
            .iter()
            .map(|icon| BASE64_STANDARD.decode(icon).context("invalid icon"))
            .collect::<Result<Vec<_>>>()?;
        let icon = encode_icon(&pictures)?;
        let path = directory.join(format!("{}.ico", self.package));
        if !std::fs::read(&path).is_ok_and(|saved| saved == icon) {
            std::fs::create_dir_all(directory)?;
            std::fs::write(&path, icon).with_context(|| format!("cannot write {}", path.display()))?;
        }
        Ok(path)
    }
}

/// The name comes from Android and becomes a file name, so nothing else is accepted.
pub fn is_package_name(name: &str) -> bool {
    name.contains('.')
        && name.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphabetic())
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

fn encode_icon(pictures: &[Vec<u8>]) -> Result<Vec<u8>> {
    let mut offset = ICON_HEADER + ICON_ENTRY * pictures.len();
    let mut icon = vec![0, 0, 1, 0];
    icon.extend(u16::try_from(pictures.len())?.to_le_bytes());
    for picture in pictures {
        let size = picture_size(picture)?;
        // A size of 256 is stored as 0.
        icon.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        icon.extend(u32::try_from(picture.len())?.to_le_bytes());
        icon.extend(u32::try_from(offset)?.to_le_bytes());
        offset += picture.len();
    }
    icon.extend(pictures.iter().flatten());
    Ok(icon)
}

fn picture_size(picture: &[u8]) -> Result<u32> {
    let dimensions = picture
        .strip_prefix(PNG_SIGNATURE)
        .and_then(|chunks| chunks.get(8..16))
        .context("an icon is not a PNG picture")?;
    let width = u32::from_be_bytes(dimensions[..4].try_into()?);
    let height = u32::from_be_bytes(dimensions[4..].try_into()?);
    if width != height || !(1..=256).contains(&width) {
        bail!("an icon measures {width}x{height}");
    }
    Ok(width)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut picture = PNG_SIGNATURE.to_vec();
        picture.extend(13u32.to_be_bytes());
        picture.extend(b"IHDR");
        picture.extend(width.to_be_bytes());
        picture.extend(height.to_be_bytes());
        picture
    }

    #[test]
    fn package_names_cannot_leave_the_icon_directory() {
        assert!(is_package_name("org.example.notes_2"));
        for name in [
            "",
            "notes",
            "..",
            r"..\..\evil",
            "org/example",
            "org.example:x",
            "org..example",
            "con.",
        ] {
            assert!(!is_package_name(name), "{name}");
        }
    }

    #[test]
    fn icons_point_to_each_picture() {
        let icon = encode_icon(&[png(16, 16), png(256, 256)]).unwrap();
        assert_eq!(icon[..6], [0, 0, 1, 0, 2, 0]);
        assert_eq!((icon[6], icon[22]), (16, 0));
        let offset = u32::from_le_bytes(icon[34..38].try_into().unwrap()) as usize;
        assert_eq!(icon[offset..], png(256, 256));
    }

    #[test]
    fn other_pictures_are_refused() {
        assert!(encode_icon(&[b"GIF89a".to_vec()]).is_err());
        assert!(encode_icon(&[png(16, 32)]).is_err());
        assert!(encode_icon(&[png(512, 512)]).is_err());
    }
}
