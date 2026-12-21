//! Git Menu Ext for OpenIDEA — a Rust/WebAssembly port of the IntelliJ plugin.

mod commands;
mod git;
mod parse;
mod prompt;
mod settings;

use openidea_plugin::{Context, Error, Event, EventKind, Invocation, Plugin, StatusItem, StatusMenuEntry, host, register_plugin};

#[derive(Default)]
struct GitMenuExt;

/// Show the status-bar menu only while an open project is inside a git repository.
fn sync_status_item() -> Result<(), Error> {
    // If we cannot tell, stay visible rather than hiding the button by mistake.
    let in_repo = match host::projects() {
        Ok(projects) => projects.iter().any(|project| matches!(project.vcs_status(), Ok(Some(_)))),
        Err(_) => true,
    };
    if !in_repo {
        host::remove_status_item("git-menu-ext");
        return Ok(());
    }

    // A real drop-down menu: OpenIDEA anchors it to the status bar item.
    host::set_status_item_menu(
        "git-menu-ext",
        &StatusItem {
            text: "Git".into(),
            tooltip: Some("Git Menu Ext".into()),
            command: None,
        },
        &[
            StatusMenuEntry::action("Copy Branch Name", "copy-branch-name"),
            StatusMenuEntry::action("Delete Branches...", "delete-branches"),
            StatusMenuEntry::action("Delete Outdated Branches...", "delete-outdated-branches"),
            StatusMenuEntry::Separator,
            StatusMenuEntry::action("Export Changed Files...", "export-changed-files"),
        ],
    )
}

impl Plugin for GitMenuExt {
    fn activate(&mut self, _ctx: &Context) -> Result<(), Error> {
        // Optional: works only when the user granted `events`.
        let _ = host::subscribe(EventKind::VcsChanged);
        sync_status_item()
    }

    fn handle_events(&mut self, events: &[Event], _ctx: &Invocation) {
        if events.iter().any(|event| matches!(event, Event::VcsChanged(_))) {
            let _ = sync_status_item();
        }
    }

    fn run_command(&mut self, id: &str, ctx: &Invocation, _arg: Option<&str>) -> Result<Option<String>, Error> {
        let result = match id {
            "copy-branch-name" => commands::copy_branch_name::run(ctx),
            "delete-branches" => commands::delete_branches::run(ctx),
            "delete-outdated-branches" => commands::delete_outdated::run(ctx),
            "export-changed-files" => commands::export_changed::run(ctx),
            "add-to-gitignore" => commands::add_to_gitignore::run(ctx),
            _ => Err(Error::NotFound(format!("command {id}"))),
        };
        // A dismissed prompt is a normal outcome; the host would otherwise show a failure balloon.
        match result {
            Err(Error::Cancelled) => Ok(None),
            other => other,
        }
    }
}

register_plugin!(GitMenuExt);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn status_item_hidden_without_a_git_project() {
        let host = MockHost::install().with_capabilities(&["project.read", "vcs.read"]);
        sync_status_item().unwrap();
        assert!(host.status_items().is_empty());
    }

    #[test]
    fn cancelled_command_stays_silent() {
        let host = MockHost::install().with_capabilities(&["vcs.read", "process:git"]);
        host.answer_next_prompt(None); // dismiss the keyword prompt
        let result = GitMenuExt.run_command("delete-branches", &host.invocation(), None).unwrap();
        assert!(result.is_none());
        assert!(host.notifications().is_empty());
    }
}
