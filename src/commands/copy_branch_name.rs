//! Copies the current branch name to the clipboard.
//! The Kotlin version reflected on the selected JTree node in the branch popup;
//! OpenIDEA exposes the current branch through `Project::vcs_status()`, with a
//! `git branch --format` picker as a fallback.

use crate::{git, parse, prompt};
use openidea_plugin::host;
use openidea_plugin::{Error, Invocation, PickItem};

pub fn run(ctx: &Invocation) -> Result<Option<String>, Error> {
    let project = ctx.project().ok_or("no project is open")?;

    let branch = match project.vcs_status()?.and_then(|status| status.branch) {
        Some(branch) => branch,
        None => {
            let list = git::stdout(&project, &["branch", "-a", "--format=%(refname:short)"])?;
            let names = parse::local_branches(&list);
            if names.is_empty() {
                return Err("No branches found in this repository.".into());
            }
            let items: Vec<PickItem> = names.iter().map(|name| PickItem::new(name, name)).collect();
            prompt::pick("Select a branch to copy", &items)?
        }
    };

    host::copy_to_clipboard(&branch)?;
    Ok(Some(format!("Copied branch name: {branch}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::RepositoryStatus;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn copies_the_current_branch() {
        let host = MockHost::install().with_capabilities(&["vcs.read", "clipboard"]);
        host.set_vcs_status(Some(RepositoryStatus {
            branch: Some("feature/x".into()),
            ..RepositoryStatus::default()
        }));
        let result = run(&host.invocation()).unwrap().unwrap();
        assert_eq!(result, "Copied branch name: feature/x");
        assert!(host.notifications().is_empty());
    }
}
