//! Small helpers over the IDE's native prompts and notifications. They replace
//! the IntelliJ `DialogWrapper` / `Messages` dialogs with OpenIDEA's typed UI.

use openidea_plugin::host;
use openidea_plugin::{Error, NotificationLevel, PickItem, Task};

/// One-line input; `None` (dismissed) becomes a cancellation.
pub fn input(prompt: &str, initial: Option<&str>) -> Result<String, Error> {
    host::input(prompt, initial)?.ok_or(Error::Cancelled)
}

pub fn confirm(title: &str, body: &str) -> Result<bool, Error> {
    host::confirm(title, body)
}

/// Confirmation that aborts the command when declined.
pub fn require_confirm(title: &str, body: &str) -> Result<(), Error> {
    if host::confirm(title, body)? {
        Ok(())
    } else {
        Err(Error::Cancelled)
    }
}

pub fn pick(title: &str, items: &[PickItem]) -> Result<String, Error> {
    host::pick(title, items)?.ok_or(Error::Cancelled)
}

pub fn pick_many(title: &str, items: &[PickItem]) -> Result<Vec<String>, Error> {
    host::pick_many(title, items)?.ok_or(Error::Cancelled)
}

pub fn directory(title: &str, initial: Option<&str>) -> Result<String, Error> {
    host::pick_directory(title, initial)?.ok_or(Error::Cancelled)
}

pub fn info(title: &str, body: &str) {
    host::notify(NotificationLevel::Info, title, body);
}

pub fn warning(title: &str, body: &str) {
    host::notify(NotificationLevel::Warning, title, body);
}

pub fn error(title: &str, body: &str) {
    host::notify(NotificationLevel::Error, title, body);
}

pub fn task(title: &str) -> Task {
    host::begin_task(title, true)
}
