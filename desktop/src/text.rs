//! What the user reads, in the language of Windows.

use windows::Win32::Globalization::GetUserDefaultUILanguage;

const PRIMARY_LANGUAGE: u16 = 0x3ff;
const FRENCH: u16 = 0x0c;

pub enum Text {
    AndroidApp,
    CannotOpen,
    ClosingAndroid,
}

impl Text {
    pub fn localized(self) -> &'static str {
        // SAFETY: trivially safe
        let language = unsafe { GetUserDefaultUILanguage() } & PRIMARY_LANGUAGE;
        let (english, french) = match self {
            Self::AndroidApp => ("Android app", "Application Android"),
            Self::CannotOpen => (
                "The app cannot be opened.",
                "L'application ne peut pas être ouverte.",
            ),
            Self::ClosingAndroid => (
                "Android is shutting down safely.",
                "Android est en cours d'arrêt.",
            ),
        };
        if language == FRENCH { french } else { english }
    }
}
