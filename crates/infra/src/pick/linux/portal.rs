//! Desktop portal SaveFile. The suggested basename is independent of whether the file exists.
use super::{FileDialog, OsStrExt, Path, PathBuf, tr};
use std::collections::HashMap;
use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, fdo::DBusProxy},
    message::Type,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";

fn options(
    dialog: &FileDialog,
    name: &'static str,
    folder: Option<&Path>,
) -> HashMap<&'static str, Value<'static>> {
    let mut options = HashMap::from([("current_name", Value::from(name))]);
    if let Some(dir) = folder.filter(|p| p.is_absolute() && p.is_dir()) {
        // The portal expects a NUL-terminated byte array, including for non-UTF-8 folders.
        let mut bytes = dir.as_os_str().as_bytes().to_vec();
        bytes.push(0);
        options.insert("current_folder", Value::new(bytes));
    }
    let filters: Vec<_> = dialog
        .filters
        .iter()
        .map(|&filter| {
            let (label, patterns) = FileDialog::filter_parts(filter);
            // Filter type 0 denotes a glob.
            (
                label,
                patterns.into_iter().map(|pattern| (0u32, pattern)).collect::<Vec<_>>(),
            )
        })
        .collect();
    options.insert("filters", Value::new(filters));
    options
}

pub(super) struct Request {
    events: MessageIterator,
    handle: OwnedObjectPath,
    owner: String,
}

impl Request {
    pub(super) fn save(dialog: &FileDialog, name: &'static str, folder: Option<&Path>) -> zbus::Result<Self> {
        let connection = Connection::session()?;
        // Responses are directed to this connection. Listen before calling SaveFile so
        // even an immediate response is queued. Also stop waiting if the portal exits.
        DBusProxy::new(&connection)?.add_match_rule(
            MatchRule::builder()
                .msg_type(Type::Signal)
                .sender("org.freedesktop.DBus")?
                .interface("org.freedesktop.DBus")?
                .member("NameOwnerChanged")?
                .add_arg(DESKTOP)?
                .build(),
        )?;
        let events = MessageIterator::from(&connection);
        let reply = connection.call_method(
            Some(DESKTOP),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.FileChooser"),
            "SaveFile",
            &("", dialog.title, options(dialog, name, folder)),
        )?;
        let owner = reply.header().sender().ok_or(zbus::Error::MissingField)?.to_string();
        Ok(Self {
            events,
            handle: reply.body().deserialize()?,
            owner,
        })
    }

    pub(super) fn wait(self) -> zbus::Result<Option<PathBuf>> {
        for event in self.events {
            let event = event?;
            let header = event.header();
            if header.message_type() != Type::Signal {
                continue;
            }
            let sender = header.sender().map(|s| s.as_str());
            let member = header.member().map(|s| s.as_str());
            if sender == Some("org.freedesktop.DBus") && member == Some("NameOwnerChanged") {
                let body = event.body();
                let (_, previous, _): (&str, &str, &str) = body.deserialize()?;
                if previous == self.owner {
                    break;
                }
            } else if sender == Some(self.owner.as_str())
                && header.path().is_some_and(|p| p.as_str() == self.handle.as_str())
                && header
                    .interface()
                    .is_some_and(|i| i.as_str() == "org.freedesktop.portal.Request")
                && member == Some("Response")
            {
                let (status, mut data): (u32, HashMap<String, OwnedValue>) = event.body().deserialize()?;
                if status == 1 {
                    return Ok(None);
                }
                if status == 0 {
                    let uris = Vec::<String>::try_from(data.remove("uris").ok_or(zbus::Error::MissingField)?)?;
                    if let [uri] = uris.as_slice()
                        && let Some(path) = local_file(uri)
                    {
                        return Ok(Some(path));
                    }
                    return Err(zbus::Error::Failure(
                        tr!("Недопустимый путь", "Invalid selection").into(),
                    ));
                }
                break;
            }
        }
        Err(zbus::Error::Failure(
            tr!("Диалог выбора недоступен", "File chooser unavailable").into(),
        ))
    }
}

fn local_file(uri: &str) -> Option<PathBuf> {
    let url = url::Url::parse(uri).ok()?;
    let path = url.to_file_path().ok()?;
    (url.scheme() == "file" && path.is_absolute() && !path.as_os_str().as_bytes().contains(&0)).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::super::{Dialog::*, spec};
    use super::*;

    #[test]
    fn new_saves_pass_the_suggested_name_separately_from_the_folder() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Café & C64");
        std::fs::create_dir(&dir).unwrap();
        for (mode, name) in [
            (Export, "monkey-commander-settings.txt"),
            (SaveJson, "ultimate-configuration.json"),
            (ExportMonkey, "Game.mfreeze"),
            (ExportFreeze, "Game-freeze.crt"),
            (SaveMcReu, "Game-save.mcreu"),
            (SaveMcGeo, "Game-save.mcgeo"),
            (SavePrg, "Game-save.prg"),
            (SaveDisk, "Game-save.d64"),
            (SaveReu, "Memory.reu"),
            (SaveGeoRam, "Memory.georam"),
        ] {
            let dialog = spec(mode);
            let opts = options(&dialog, dialog.save_name.unwrap(), Some(&dir));
            assert_eq!(opts["current_name"], Value::from(name));
            assert_eq!(
                opts["current_folder"],
                Value::new(format!("{}\0", dir.display()).into_bytes())
            );
            assert_eq!(opts["filters"].value_signature().to_string(), "a(sa(us))");
            assert!(!dir.join(name).exists());
            let opts = options(&dialog, dialog.save_name.unwrap(), None);
            assert_eq!(opts["current_name"], Value::from(name));
            assert!(!opts.contains_key("current_folder"));
        }
    }

    #[test]
    fn selected_files_preserve_escaped_names_and_reject_remote_uris() {
        assert_eq!(
            local_file("file:///tmp/Caf%C3%A9%20%23%201%25.txt"),
            Some("/tmp/Café # 1%.txt".into())
        );
        for uri in [
            "https://example.com/a",
            "file://server/a",
            "file:///tmp/bad%00name",
            "invalid",
        ] {
            assert!(local_file(uri).is_none());
        }
    }
}
