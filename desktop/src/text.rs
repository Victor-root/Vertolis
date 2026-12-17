//! What the user reads, in the language of Windows.

use windows::Win32::Globalization::GetUserDefaultUILanguage;

const PRIMARY_LANGUAGE: u16 = 0x3ff;
const FRENCH: u16 = 0x0c;

pub enum Text {
    AndroidApp,
    CannotOpen,
    ClosingAndroid,
    InDownloads,
    NoVirtualization,
    NotDownloaded,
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
            Self::InDownloads => ("Copied to the downloads", "Copié dans les téléchargements"),
            Self::NoVirtualization => (
                "Virtualization is not available. The Windows Hypervisor Platform feature must be turned on \
                 in Windows, and virtualization (SVM or VT-x) in the BIOS of the computer.",
                "La virtualisation n'est pas disponible. La fonctionnalité Windows « Plateforme de \
                 l'hyperviseur Windows » doit être activée, ainsi que la virtualisation (SVM ou VT-x) dans \
                 le BIOS de l'ordinateur.",
            ),
            Self::NotDownloaded => (
                "The download could not be completed. The Internet connection must work, and nothing is \
                 kept of an incomplete download.",
                "Le téléchargement n'a pas pu aboutir. La connexion à Internet doit fonctionner, et rien \
                 n'est conservé d'un téléchargement incomplet.",
            ),
        };
        if language == FRENCH { french } else { english }
    }
}
