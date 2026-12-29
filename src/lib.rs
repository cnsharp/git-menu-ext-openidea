//! Git Menu Ext for OpenIDEA — a Rust/WebAssembly port of the IntelliJ plugin.

mod commands;
mod git;
mod parse;
mod prompt;
mod settings;

use openidea_plugin::{Context, Error, Event, EventKind, Invocation, Plugin, StatusItem, StatusMenuEntry, host, register_plugin};

/// OpenIDEA 0.1.61 implements plugin API 1.24 and ships a built-in Copy Branch Name action.
const API_WITH_BUILTIN_COPY_BRANCH: (u32, u32) = (1, 24);

fn api_version(version: &str) -> Option<(u32, u32)> {
    let mut parts = version.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn has_builtin_copy_branch(version: &str) -> bool {
    // If we cannot tell, keep the plugin's entry rather than hiding it by mistake.
    api_version(version).is_some_and(|v| v >= API_WITH_BUILTIN_COPY_BRANCH)
}

struct GitMenuExt {
    /// Only show our Copy Branch Name on OpenIDEA versions that lack the built-in one.
    show_copy_branch: bool,
}

impl Default for GitMenuExt {
    fn default() -> Self {
        Self { show_copy_branch: true }
    }
}

/// Show the status-bar menu only while an open project is inside a git repository.
fn sync_status_item(show_copy_branch: bool) -> Result<(), Error> {
    // If we cannot tell, stay visible rather than hiding the button by mistake.
    let in_repo = match host::projects() {
        Ok(projects) => projects.iter().any(|project| matches!(project.vcs_status(), Ok(Some(_)))),
        Err(_) => true,
    };
    if !in_repo {
        host::remove_status_item("git-menu-ext");
        return Ok(());
    }

    let mut entries = Vec::new();
    if show_copy_branch {
        entries.push(StatusMenuEntry::action("Copy Branch Name", "copy-branch-name"));
    }
    entries.extend([
        StatusMenuEntry::action("Delete Branches...", "delete-branches"),
        StatusMenuEntry::action("Delete Outdated Branches...", "delete-outdated-branches"),
        StatusMenuEntry::Separator,
        StatusMenuEntry::action("Export Changed Files...", "export-changed-files"),
    ]);

    // A real drop-down menu: OpenIDEA anchors it to the status bar item.
    host::set_status_item_menu(
        "git-menu-ext",
        &StatusItem {
            text: "Git".into(),
            tooltip: Some("Git Menu Ext".into()),
            command: None,
        },
        &entries,
    )
}

impl Plugin for GitMenuExt {
    fn activate(&mut self, ctx: &Context) -> Result<(), Error> {
        let builtin = has_builtin_copy_branch(&ctx.api_version);
        self.show_copy_branch = !builtin;
        // Also disables the contributed command in Find Action / Keymap (see `when` in plugin.toml).
        host::set_context("builtinCopyBranch", builtin)?;
        // Optional: works only when the user granted `events`.
        let _ = host::subscribe(EventKind::VcsChanged);
        sync_status_item(self.show_copy_branch)
    }

    fn handle_events(&mut self, events: &[Event], _ctx: &Invocation) {
        if events.iter().any(|event| matches!(event, Event::VcsChanged(_))) {
            let _ = sync_status_item(self.show_copy_branch);
        }
    }

    fn run_command(&mut self, id: &str, ctx: &Invocation, _arg: Option<&str>) -> Result<Option<String>, Error> {
        let result = match id {
            "copy-branch-name" if self.show_copy_branch => commands::copy_branch_name::run(ctx),
            "delete-branches" => commands::delete_branches::run(ctx),
            "delete-outdated-branches" => commands::delete_outdated::run(ctx),
            "export-changed-files" => commands::export_changed::run(ctx),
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
    use openidea_plugin::RepositoryStatus;
    use openidea_plugin::mock::MockHost;

    fn menu_labels(host: &MockHost) -> Vec<String> {
        host.status_menu("git-menu-ext")
            .iter()
            .filter_map(|entry| match entry {
                StatusMenuEntry::Action { label, .. } => Some(label.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn status_item_hidden_without_a_git_project() {
        let host = MockHost::install().with_capabilities(&["project.read", "vcs.read"]);
        sync_status_item(true).unwrap();
        assert!(host.status_items().is_empty());
    }

    #[test]
    fn copy_branch_hidden_from_api_1_24_onwards() {
        let host = MockHost::install().with_capabilities(&["project.read", "vcs.read"]);
        host.set_project_root(Some("/repo"));
        host.set_vcs_status(Some(RepositoryStatus::default()));
        let mut plugin = GitMenuExt::default();

        let mut ctx = host.context("cnsharp.git-menu-ext");
        ctx.api_version = "1.23".into();
        plugin.activate(&ctx).unwrap();
        assert!(menu_labels(&host).contains(&"Copy Branch Name".to_string()));
        assert_eq!(host.context_keys().get("builtinCopyBranch"), Some(&openidea_plugin::ContextValue::Flag(false)));

        ctx.api_version = "1.24".into();
        plugin.activate(&ctx).unwrap();
        assert!(!menu_labels(&host).contains(&"Copy Branch Name".to_string()));
        assert_eq!(host.context_keys().get("builtinCopyBranch"), Some(&openidea_plugin::ContextValue::Flag(true)));
        assert!(matches!(
            plugin.run_command("copy-branch-name", &host.invocation(), None),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn cancelled_command_stays_silent() {
        let host = MockHost::install().with_capabilities(&["vcs.read", "process:git"]);
        host.answer_next_prompt(None); // dismiss the keyword prompt
        let result = GitMenuExt::default().run_command("delete-branches", &host.invocation(), None).unwrap();
        assert!(result.is_none());
        assert!(host.notifications().is_empty());
    }
}
