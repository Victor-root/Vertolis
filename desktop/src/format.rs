//! The sizes that windows can open at.

use serde::Deserialize;
use serde::Serialize;

/// The screen of a usual device.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    CompactPhone,
    LargePhone,
    Foldable,
    SmallTablet,
    Tablet,
    Tv,
}

impl Format {
    /// As apps see it: width and height in units of 1/160 inch, which Windows has too at a scale of
    /// 100 %.
    pub fn size(self) -> (i32, i32) {
        match self {
            Self::CompactPhone => (360, 808),
            Self::LargePhone => (411, 915),
            Self::Foldable => (707, 823),
            Self::SmallTablet => (1007, 601),
            Self::Tablet => (1280, 800),
            // Any lower, Android would take it for a phone held sideways.
            Self::Tv => (1067, 600),
        }
    }
}

/// A format, maybe turned sideways like a phone in the hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub format: Format,
    pub turned: bool,
}

impl From<Format> for Shape {
    fn from(format: Format) -> Self {
        Self {
            format,
            turned: false,
        }
    }
}

impl Shape {
    /// Like `Format::size`.
    pub fn size(self) -> (i32, i32) {
        let (width, height) = self.format.size();
        match self.turned {
            true => (height, width),
            false => (width, height),
        }
    }
}

/// What the user chose for the windows of the apps.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowSize {
    /// The one that the window had when it was closed.
    Last,
    LikePhone,
    #[serde(untagged)]
    Format(Format),
}

impl WindowSize {
    /// `None` is the last size.
    pub fn format(self, phone: Format) -> Option<Format> {
        match self {
            Self::Last => None,
            Self::LikePhone => Some(phone),
            Self::Format(format) => Some(format),
        }
    }
}

/// The largest size with the proportions of `shape` that fits in `room`.
pub fn fit(shape: (i32, i32), room: (i32, i32)) -> (i32, i32) {
    let scale = (f64::from(room.0) / f64::from(shape.0)).min(f64::from(room.1) / f64::from(shape.1));
    let side = |length: i32| (f64::from(length) * scale).round() as i32;
    (side(shape.0), side(shape.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_have_simple_names() {
        let read = |text: &str| serde_json::from_str::<WindowSize>(text).unwrap();
        assert_eq!(read(r#""last""#), WindowSize::Last);
        assert_eq!(read(r#""tablet""#), WindowSize::Format(Format::Tablet));
        assert_eq!(
            serde_json::to_string(&WindowSize::Format(Format::Tv)).unwrap(),
            r#""tv""#
        );
        assert!(serde_json::from_str::<WindowSize>(r#""huge""#).is_err());
    }

    #[test]
    fn shapes_fill_the_room_that_they_have() {
        assert_eq!(fit((360, 780), (1000, 780)), (360, 780));
        assert_eq!(fit((360, 780), (180, 780)), (180, 390));
        assert_eq!(fit((1280, 800), (640, 1000)), (640, 400));
    }
}
