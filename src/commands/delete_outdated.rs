//! Lists and deletes local branches whose remote tracking branch is gone.
//! Port of `DeleteOutdatedBranchesAction.kt`.

use crate::{git, parse, prompt};
use openidea_plugin::{Error, Invocation, PickItem};

pub const TITLE: &str = "Git Menu Ext";

pub fn run(ctx: &Invocation) -> Result<Option<String>, Error> {
    let project = ctx.project().ok_or("no project is open")?;
    let task = prompt::task("Checking outdated branches");

    if task.is_cancelled() {
        return Err(Error::Cancelled);
    }
    task.report(0, Some(4), Some("Fetching all remotes"));
    let fetch = git::run(&project, &["fetch", "--all", "--prune"])?;
    if fetch.status != Some(0) {
        prompt::warning(
            TITLE,
            &format!("Failed to fetch: {}\nContinuing with local data.", fetch.stderr.trim()),
        );
    }

    task.report(1, Some(4), Some("Scanning branches"));
    let current = git::stdout(&project, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let vv = git::stdout(&project, &["branch", "-vv"])?;
    let merged = parse::local_branches(&git::stdout(&project, &["branch", "--merged"])?);
    let outdated = parse::gone_branches(&vv, &current, &merged);

    if outdated.is_empty() {
        prompt::info(TITLE, "No outdated branches found.");
        return Ok(None);
    }

    let items: Vec<PickItem> = outdated
        .iter()
        .map(|branch| {
            let label = if branch.is_merged {
                branch.name.clone()
            } else {
                format!("{}  ⚠ not fully merged", branch.name)
            };
            PickItem::new(&branch.name, &label)
        })
        .collect();
    let selected = prompt::pick_many("Branches whose remote is gone (select to delete)", &items)?;
    if selected.is_empty() {
        return Err(Error::Cancelled);
    }

    task.report(2, Some(4), Some("Deleting branches"));
    let mut results = Vec::new();
    let mut has_error = false;
    for name in &selected {
        if task.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let merged = outdated.iter().any(|branch| &branch.name == name && branch.is_merged);
        let flag = if merged { "-d" } else { "-D" };
        let result = git::run(&project, &["branch", flag, name])?;
        if result.status == Some(0) {
            let line = result.stdout.trim();
            if !line.is_empty() {
                results.push(line.to_owned());
            }
        } else {
            results.push(format!("Failed to delete {name}: {}", result.stderr.trim()));
            has_error = true;
        }
    }

    task.report(4, Some(4), None);
    let detail = if results.is_empty() {
        format!("Deleted {} branch(es).", selected.len())
    } else {
        results.join("\n")
    };
    if has_error {
        prompt::error(TITLE, &detail);
    } else {
        prompt::info(TITLE, &detail);
    }
    Ok(Some(detail))
}
