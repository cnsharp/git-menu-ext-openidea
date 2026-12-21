//! Deletes local branches matching a keyword, optionally the remote ones too.
//! Port of `DeleteBranchesAction.kt`; keyword parsing is done in Rust instead
//! of shelling out to `grep`, and the dialogs are native prompts.

use crate::{git, parse, prompt, settings};
use openidea_plugin::{Error, Invocation};

pub const TITLE: &str = "Git Menu Ext";

pub fn run(ctx: &Invocation) -> Result<Option<String>, Error> {
    let project = ctx.project().ok_or("no project is open")?;

    let keyword = prompt::input("Branch keyword (e.g. release-):", Some(&settings::keyword()))?;
    if keyword.trim().is_empty() {
        return Err("The keyword must not be empty.".into());
    }
    settings::set_keyword(&keyword);

    let branches = git::stdout(&project, &["branch"])?;
    let current = parse::current_branch(&branches).unwrap_or_default();
    let matched: Vec<String> = parse::filter_by_keyword(&parse::local_branches(&branches), &keyword)
        .into_iter()
        .filter(|branch| branch != &current)
        .collect();
    if matched.is_empty() {
        prompt::info(TITLE, &format!("No branches found matching: {keyword}"));
        return Ok(None);
    }

    let remote_output = git::stdout(&project, &["branch", "-r"]).unwrap_or_default();
    let delete_remote = !remote_output.trim().is_empty()
        && prompt::confirm(
            "Delete remote branches",
            "Also delete matching remote branches?",
        )?;
    let remote_matches: Vec<(String, String)> = if delete_remote {
        let local_names: std::collections::HashSet<&str> = matched.iter().map(String::as_str).collect();
        parse::filter_by_keyword(
            &parse::remote_branches(&remote_output)
                .iter()
                .map(|(remote, branch)| format!("{remote}/{branch}"))
                .collect::<Vec<_>>(),
            &keyword,
        )
        .iter()
        .filter_map(|line| parse::split_remote(line))
        // Only delete a remote branch when its name matches a local branch being deleted.
        .filter(|(_, branch)| local_names.contains(branch.as_str()))
        .collect()
    } else {
        Vec::new()
    };

    let mut body = format!("The following local branches will be deleted:\n\n{}", matched.join("\n"));
    if !current.is_empty() && current.to_lowercase().contains(&keyword.trim().to_lowercase()) {
        body.push_str(&format!("\n\n(Skipping current branch: {current})"));
    }
    if !remote_matches.is_empty() {
        let names = remote_matches.iter().map(|(r, b)| format!("{r}/{b}")).collect::<Vec<_>>().join("\n");
        body.push_str(&format!("\n\nRemote branches to delete:\n{names}"));
    }
    prompt::require_confirm("Confirm Branch Deletion", &body)?;

    let task = prompt::task("Deleting branches");
    if task.is_cancelled() {
        return Err(Error::Cancelled);
    }

    task.report(0, Some(2), Some("Deleting local branches"));
    let mut delete_args = vec!["branch", "-D"];
    for branch in &matched {
        delete_args.push(branch);
    }
    let deleted = git::run(&project, &delete_args)?;
    if deleted.status != Some(0) {
        let detail = if deleted.stderr.trim().is_empty() { deleted.stdout } else { deleted.stderr };
        return Err(format!("Error deleting branches: {}", detail.trim()).into());
    }

    if !remote_matches.is_empty() {
        if task.is_cancelled() {
            return Err(Error::Cancelled);
        }
        task.report(1, Some(2), Some("Deleting remote branches"));
        let mut grouped: Vec<(String, Vec<String>)> = Vec::new();
        for (remote, branch) in remote_matches.iter() {
            if let Some((_, branches)) = grouped.iter_mut().find(|(name, _)| name == remote) {
                branches.push(branch.clone());
            } else {
                grouped.push((remote.clone(), vec![branch.clone()]));
            }
        }
        for (remote, branches) in grouped {
            let mut args = vec!["push", &remote];
            let refspecs: Vec<String> = branches.iter().map(|b| format!(":refs/heads/{b}")).collect();
            for refspec in &refspecs {
                args.push(refspec);
            }
            let result = git::run(&project, &args)?;
            if result.status != Some(0) {
                prompt::warning(TITLE, &format!("Failed to delete remote branches on {remote}: {}", result.stderr.trim()));
            }
        }
    }

    task.report(2, Some(2), None);
    let detail = format!("Deleted {} local branch(es).", matched.len());
    prompt::info(TITLE, &detail);
    Ok(Some(detail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::{ProcessOutput, mock::MockHost};

    #[test]
    fn deletes_matching_branches_but_not_the_current_one() {
        let host = MockHost::install().with_capabilities(&["storage", "process:git"]);
        host.answer_next_prompt(Some(&["release-"])); // keyword
        host.answer_next_prompt(None); // do not delete remote branches
        host.answer_next_prompt(Some(&[])); // confirm deletion
        host.on_process("git", |args, _| {
            let stdout = match args.first().map(String::as_str) {
                Some("branch") if args.len() == 1 => "* main\n  release-1\n  release-2\n  feature/x\n",
                Some("branch") if args.get(1).map(String::as_str) == Some("-r") => "  origin/main\n",
                Some("branch") if args.get(1).map(String::as_str) == Some("-D") => {
                    "Deleted branch release-1.\nDeleted branch release-2.\n"
                }
                _ => "",
            };
            Ok(ProcessOutput { status: Some(0), stdout: stdout.into(), ..ProcessOutput::default() })
        });

        let detail = run(&host.invocation()).unwrap().unwrap();
        assert!(detail.contains("Deleted 2 local branch(es)"));
        let runs = host.process_runs();
        let deleted = runs
            .iter()
            .find(|run| run.args.get(1).map(String::as_str) == Some("-D"))
            .expect("a git branch -D call");
        assert!(deleted.args.contains(&"release-1".to_owned()));
        assert!(deleted.args.contains(&"release-2".to_owned()));
        assert!(!deleted.args.contains(&"main".to_owned()));
    }

    #[test]
    fn does_not_delete_remote_branches_without_a_matching_local_branch() {
        let host = MockHost::install().with_capabilities(&["storage", "process:git"]);
        host.answer_next_prompt(Some(&["release-"])); // keyword
        host.answer_next_prompt(Some(&[])); // also delete remote branches
        host.answer_next_prompt(Some(&[])); // confirm deletion
        host.on_process("git", |args, _| {
            let stdout = match args.first().map(String::as_str) {
                Some("branch") if args.len() == 1 => "* main\n  release-1\n",
                Some("branch") if args.get(1).map(String::as_str) == Some("-r") => {
                    "  origin/main\n  origin/release-1\n  origin/release-remote-only\n"
                }
                Some("branch") if args.get(1).map(String::as_str) == Some("-D") => {
                    "Deleted branch release-1.\n"
                }
                _ => "",
            };
            Ok(ProcessOutput { status: Some(0), stdout: stdout.into(), ..ProcessOutput::default() })
        });

        let detail = run(&host.invocation()).unwrap().unwrap();
        assert!(detail.contains("Deleted 1 local branch(es)"));
        let push = host
            .process_runs()
            .into_iter()
            .find(|run| run.args.first().map(String::as_str) == Some("push"))
            .expect("a git push call");
        assert!(push.args.iter().any(|arg| arg == ":refs/heads/release-1"));
        assert!(!push.args.iter().any(|arg| arg == ":refs/heads/release-remote-only"));
    }
}
