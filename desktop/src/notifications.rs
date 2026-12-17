//! Shows the notifications of the apps as the ones of any Windows program.

use std::collections::HashMap;
use std::hash::DefaultHasher;
use std::hash::Hash;
use std::hash::Hasher;

use serde::Deserialize;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::mpsc::unbounded_channel;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::ToastDismissalReason;
use windows::UI::Notifications::ToastDismissedEventArgs;
use windows::UI::Notifications::ToastNotification;
use windows::UI::Notifications::ToastNotificationManager;
use windows::UI::Notifications::ToastNotifier;
use windows::core::HSTRING;
use windows::core::IInspectable;
use windows::core::Ref;
use windows::core::Result;

use crate::shell::app_id;

#[derive(Deserialize)]
pub struct Notification {
    /// The same one for each change of a notification.
    pub key: String,
    pub package: String,
    title: String,
    text: String,
    silent: bool,
}

/// What the user does with a notification, by its key.
pub enum Reaction {
    Open(String),
    Dismiss(String),
}

pub struct Notifications {
    shown: HashMap<String, (ToastNotifier, ToastNotification)>,
    reactions: UnboundedSender<Reaction>,
}

impl Notifications {
    pub fn new() -> (Self, UnboundedReceiver<Reaction>) {
        let (reactions, receiver) = unbounded_channel();
        let shown = HashMap::new();
        (Self { shown, reactions }, receiver)
    }

    pub fn show(&mut self, notification: &Notification) -> Result<()> {
        let content = XmlDocument::new()?;
        content.LoadXml(&HSTRING::from(describe(notification)))?;
        let toast = ToastNotification::CreateToastNotification(&content)?;
        // A change takes the place of what was shown.
        toast.SetTag(&HSTRING::from(tag(&notification.key)))?;
        let (reactions, key) = (self.reactions.clone(), notification.key.clone());
        toast.Activated(&TypedEventHandler::<_, IInspectable>::new(move |_, _| {
            let _ = reactions.send(Reaction::Open(key.clone()));
            Ok(())
        }))?;
        let (reactions, key) = (self.reactions.clone(), notification.key.clone());
        toast.Dismissed(&TypedEventHandler::new(
            move |_, reason: Ref<ToastDismissedEventArgs>| {
                // One that only leaves the screen stays in the list of Windows.
                if reason.ok()?.Reason()? == ToastDismissalReason::UserCanceled {
                    let _ = reactions.send(Reaction::Dismiss(key.clone()));
                }
                Ok(())
            },
        ))?;
        let id = HSTRING::from(app_id(&notification.package));
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&id)?;
        notifier.Show(&toast)?;
        self.shown.insert(notification.key.clone(), (notifier, toast));
        Ok(())
    }

    /// The app, or the user inside Android, took it away.
    pub fn hide(&mut self, key: &str) {
        if let Some((notifier, toast)) = self.shown.remove(key) {
            let _ = notifier.Hide(&toast);
        }
    }

    pub fn clear(&mut self) {
        for key in self.shown.keys().cloned().collect::<Vec<_>>() {
            self.hide(&key);
        }
    }
}

fn describe(notification: &Notification) -> String {
    let text = |content: &str| match content.trim() {
        "" => String::new(),
        content => format!("<text>{}</text>", escaped(content)),
    };
    format!(
        r#"<toast><visual><binding template="ToastGeneric">{}{}</binding></visual><audio silent="{}"/></toast>"#,
        text(&notification.title),
        text(&notification.text),
        notification.silent
    )
}

/// The texts come from apps, so they can hold anything.
fn escaped(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .fold(String::new(), |mut result, c| {
            match c {
                '<' => result.push_str("&lt;"),
                '>' => result.push_str("&gt;"),
                '&' => result.push_str("&amp;"),
                c => result.push(c),
            }
            result
        })
}

/// Windows accepts only short ones.
fn tag(key: &str) -> String {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_cannot_change_the_notification() {
        let notification = Notification {
            key: "0|org.example.notes|1|null|10066".into(),
            package: "org.example.notes".into(),
            title: "<actions>".into(),
            text: "you & me\u{7}".into(),
            silent: false,
        };
        let content = describe(&notification);
        assert!(content.contains("<text>&lt;actions&gt;</text><text>you &amp; me</text>"));
        assert!(content.ends_with(r#"<audio silent="false"/></toast>"#));
    }

    #[test]
    fn tags_are_short_and_stable() {
        assert_eq!(tag("one"), tag("one"));
        assert_ne!(tag("one"), tag("two"));
        assert_eq!(tag("one").len(), 16);
    }
}
