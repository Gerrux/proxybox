//! Уведомления о туннеле используют системный шаблон Windows и имя ProxyBox
//! из ярлыка установщика. Состояния и переходы определяет трей.

use crate::{tray::Event, widgets::translate};
use core_ipc::Lang;
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{
        NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
    },
    core::{HSTRING, Result},
};

const APP_ID: &str = env!("PROXYBOX_APP_ID");
const TAG: &str = "tunnel";
pub(super) const GROUP: &str = "proxybox";

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Disconnected,
    Restored,
}

pub(super) struct Notice {
    pub title: String,
    pub body: String,
    profile: Option<String>,
    open: String,
}

impl Notice {
    pub(super) fn new(kind: Kind, lang: Lang, profile: Option<&str>) -> Self {
        let (title, body) = match kind {
            Kind::Disconnected => ("noticeDownTitle", "noticeDownBody"),
            Kind::Restored => ("noticeUpTitle", "noticeUpBody"),
        };
        let profile = profile
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| {
                let mut label: String = name.chars().take(64).collect();
                if label.len() < name.len() {
                    label.push('…');
                }
                translate(lang, "noticeRoute", &[&label])
            });
        Self {
            title: translate(lang, title, &[]),
            body: translate(lang, body, &[]),
            profile,
            open: translate(lang, "noticeOpen", &[]),
        }
    }

    fn xml(&self, logo: Option<&str>) -> String {
        let mut output = String::from(r#"<toast><visual><binding template="ToastGeneric">"#);
        if let Some(logo) = logo {
            output.push_str(r#"<image placement="appLogoOverride" src=""#);
            output.push_str(&escape_xml(logo));
            output.push_str(r#""/>"#);
        }
        for line in [
            Some(self.title.as_str()),
            Some(self.body.as_str()),
            self.profile.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            output.push_str("<text>");
            output.push_str(&escape_xml(line));
            output.push_str("</text>");
        }
        output.push_str(r#"</binding></visual><actions><action content=""#);
        output.push_str(&escape_xml(&self.open));
        output.push_str(r#"" arguments="open" activationType="foreground"/></actions></toast>"#);
        output
    }
}

fn escape_xml(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            ch if ch.is_control() || matches!(ch, '\u{fffe}' | '\u{ffff}') => {}
            ch => escaped.push(ch),
        }
    }
    escaped
}

fn bundled_logo() -> Option<String> {
    let path = std::env::current_exe().ok()?;
    let path = path
        .parent()?
        .join("binaries")
        .join("notification-logo.png");
    path.is_file().then_some(())?;
    url::Url::from_file_path(path)
        .ok()
        .map(|url| url.to_string())
}

/// Хранит обработчик клика, пока уведомление принадлежит работающему окну.
pub(super) struct Presented {
    toast: ToastNotification,
    notifier: ToastNotifier,
    activation: i64,
    group: HSTRING,
}

impl Presented {
    pub(super) fn show(
        notice: &Notice,
        group: &str,
        events: &async_channel::Sender<Event>,
    ) -> Result<Option<Self>> {
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?;
        if notifier.Setting()? != NotificationSetting::Enabled {
            return Ok(None);
        }
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(notice.xml(bundled_logo().as_deref())))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        let group = HSTRING::from(group);
        toast.SetTag(&HSTRING::from(TAG))?;
        toast.SetGroup(&group)?;
        let events = events.clone();
        let activation = toast.Activated(&TypedEventHandler::new(move |_, _| {
            let _ = events.try_send(Event::Open(false));
            Ok(())
        }))?;
        let presented = Self {
            toast,
            notifier,
            activation,
            group,
        };
        presented.notifier.Show(&presented.toast)?;
        Ok(Some(presented))
    }
}

impl Drop for Presented {
    fn drop(&mut self) {
        let _ = self.toast.RemoveActivated(self.activation);
        let _ = self.notifier.Hide(&self.toast);
        if let Ok(history) = ToastNotificationManager::History() {
            let _ = history.RemoveGroupedTagWithId(
                &HSTRING::from(TAG),
                &self.group,
                &HSTRING::from(APP_ID),
            );
        }
    }
}

#[cfg(debug_assertions)]
pub(super) fn preview_kind() -> Option<Kind> {
    std::env::args().find_map(|arg| match arg.as_str() {
        "--notify-disconnected" => Some(Kind::Disconnected),
        "--notify-restored" => Some(Kind::Restored),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_id_matches_the_start_menu_shortcut() {
        let installer = include_str!("../../installer/proxybox.nsi");
        assert!(installer.contains(&format!(r#"!define BUNDLEID "{APP_ID}""#)));
    }

    #[test]
    fn profile_names_and_logo_paths_are_escaped_in_both_notifications() {
        for kind in [Kind::Disconnected, Kind::Restored] {
            let payload = Notice::new(kind, Lang::Ru, Some(r#"Офис <2> & "дом""#))
                .xml(Some("file:///C:/folder/logo.png?one=1&two=2"));
            assert!(payload.contains("ToastGeneric"));
            assert!(payload.contains("appLogoOverride"));
            assert!(payload.contains("Офис &lt;2&gt; &amp; &quot;дом&quot;"));
            assert!(payload.contains("?one=1&amp;two=2"));
            assert!(payload.contains(r#"arguments="open""#));
        }
    }
}
