//! Exports files changed between exactly two selected commits.
//! Port of `ExportChangedFilesAction.kt`. OpenIDEA has no Vcs.Log context menu,
//! so commits are chosen from a native picker fed by `Project::vcs_log`.

use crate::{git, parse, prompt, settings};
use openidea_plugin::{Error, Invocation, PickItem};

pub const TITLE: &str = "Git Menu Ext";
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

pub fn run(ctx: &Invocation) -> Result<Option<String>, Error> {
    let project = ctx.project().ok_or("no project is open")?;

    let commits = project.vcs_log(None, 200)?;
    if commits.len() < 2 {
        return Err("Select at least two commits in a repository with history.".into());
    }
    let items: Vec<PickItem> = commits
        .iter()
        .map(|commit| {
            PickItem::new(&commit.id, &format!("{} {}", commit.short_id, commit.subject))
                .description(&commit.author)
        })
        .collect();
    let selected = prompt::pick_many("Select exactly two commits (newest and oldest)", &items)?;
    if selected.len() != 2 {
        return Err("Select exactly two commits.".into());
    }

    let initial_extensions = settings::extensions();
    let extensions = prompt::input(
        "File extensions (e.g. vue ts js, empty for all):",
        if initial_extensions.is_empty() { None } else { Some(&initial_extensions) },
    )?;
    let stored_dir = settings::output_dir();
    let output_dir = prompt::directory(
        "Select output directory",
        if stored_dir.is_empty() { None } else { Some(&stored_dir) },
    )?;
    let zip_prompt = if settings::as_zip() {
        "Pack the exported files into a zip archive? (last time: yes)"
    } else {
        "Pack the exported files into a zip archive? (last time: no)"
    };
    let as_zip = prompt::confirm("Export as zip?", zip_prompt)?;
    settings::set_export(&extensions, &output_dir, as_zip);

    let task = prompt::task("Exporting changed files");
    if task.is_cancelled() {
        return Err(Error::Cancelled);
    }
    task.report(0, Some(4), Some("Resolving commit range"));

    let mut log_args = vec!["log", "--format=%H", "--topo-order"];
    for hash in &selected {
        log_args.push(hash);
    }
    let log = git::stdout(&project, &log_args)?;
    let ordered = parse::order_commits(&log, &selected);
    let newest = ordered.first().ok_or("Could not order the selected commits.")?;
    let oldest = ordered.last().ok_or("Could not order the selected commits.")?;

    task.report(1, Some(4), Some("Collecting changed files"));
    let parent_arg = format!("{oldest}^");
    let has_parent = git::run(&project, &["rev-parse", "--verify", &parent_arg])?.status == Some(0);
    let base = if has_parent { format!("{oldest}~1") } else { EMPTY_TREE.to_owned() };
    let diff = git::stdout(
        &project,
        &["diff", "--name-only", "--diff-filter=ACMR", &base, newest],
    )?;
    let files: Vec<String> = diff.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect();
    let files = parse::filter_extensions(&files, &extensions);
    if files.is_empty() {
        prompt::info(TITLE, "No files matched the selected range and extensions.");
        return Ok(None);
    }

    task.report(2, Some(4), Some("Writing files"));
    let git_root = git::root(&project)?;
    let project_name = project
        .root()?
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("project")
        .to_owned();
    let name = format!("{}-{}-{}", project_name, oldest.chars().take(7).collect::<String>(), newest.chars().take(7).collect::<String>());
    let script = export_script(&git_root, &output_dir, &name, &files, as_zip);
    let result = git::bash(&project, &script)?;
    if result.status != Some(0) {
        let detail = if result.stderr.trim().is_empty() { result.stdout } else { result.stderr };
        return Err(format!("Export failed: {}", detail.trim()).into());
    }

    task.report(4, Some(4), None);
    let target = if as_zip {
        format!("{}/{name}.zip", output_dir.trim_end_matches('/'))
    } else {
        format!("{}/{name}", output_dir.trim_end_matches('/'))
    };
    let detail = format!("Exported {} file(s) to:\n{target}", files.len());
    prompt::info(TITLE, &detail);
    Ok(Some(detail))
}

/// Builds a `bash -c` script that copies the changed files into a directory
/// tree under `output_dir`, optionally zipping it. The host's `Project::write_file`
/// is text-only and `fs.write:<path>` requires a static grant, so a granted
/// `process:bash` handles writes to a user-chosen directory. Every path is
/// single-quoted through `shell_quote`.
fn export_script(git_root: &str, output_dir: &str, name: &str, files: &[String], as_zip: bool) -> String {
    let output_dir = output_dir.trim_end_matches('/');
    let dest_root = format!("{output_dir}/{name}");
    let mut script = String::from("set -eu\n");
    script.push_str(&format!("mkdir -p {}\n", parse::shell_quote(&dest_root)));

    for file in files {
        let src = format!("{}/{}", git_root.trim_end_matches('/'), file);
        let dest = format!("{dest_root}/{file}");
        if let Some(parent) = dest.rfind('/') {
            script.push_str(&format!("mkdir -p {}\n", parse::shell_quote(&dest[..parent])));
        }
        script.push_str(&format!("cp -f {} {}\n", parse::shell_quote(&src), parse::shell_quote(&dest)));
    }

    if as_zip {
        let archive = format!("{name}.zip");
        script.push_str(&format!("cd {}\n", parse::shell_quote(output_dir)));
        script.push_str(&format!(
            "if command -v zip >/dev/null 2>&1; then zip -qr {} {} && rm -rf {}; \
             elif command -v ditto >/dev/null 2>&1; then ditto -c -k --keepParent {} {} && rm -rf {}; \
             else echo 'no zip tool available' >&2; exit 1; fi\n",
            parse::shell_quote(&archive),
            parse::shell_quote(name),
            parse::shell_quote(name),
            parse::shell_quote(name),
            parse::shell_quote(&archive),
            parse::shell_quote(name),
        ));
    }
    script
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::CommitInfo;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn requires_exactly_two_commits() {
        let commit = |id: &str| CommitInfo {
            id: id.into(),
            short_id: id.into(),
            author: "dev".into(),
            author_email: "dev@example.com".into(),
            date: 0,
            subject: id.into(),
            body: String::new(),
            parents: vec![],
        };
        let host = MockHost::install().with_capabilities(&["vcs.read"]);
        host.set_vcs_reads(vec![commit("a"), commit("b"), commit("c")], "", vec![], None);
        host.answer_next_prompt(Some(&["a"])); // only one commit selected

        let err = run(&host.invocation()).unwrap_err();
        assert!(err.to_string().contains("exactly two"), "{err}");
    }

    #[test]
    fn builds_directory_export_script() {
        let script = export_script(
            "/repo",
            "/out/",
            "proj-aaa-bbb",
            &["src/a.txt".to_owned(), "b.vue".to_owned()],
            false,
        );
        assert!(script.contains("mkdir -p '/out/proj-aaa-bbb'"));
        assert!(script.contains("mkdir -p '/out/proj-aaa-bbb/src'"));
        assert!(script.contains("cp -f '/repo/src/a.txt' '/out/proj-aaa-bbb/src/a.txt'"));
        assert!(!script.contains("zip -qr"));
    }

    #[test]
    fn builds_zip_export_script() {
        let script = export_script("/repo", "/out", "proj-a-b", &["a.txt".to_owned()], true);
        assert!(script.contains("zip -qr 'proj-a-b.zip' 'proj-a-b'"));
        assert!(script.contains("ditto -c -k --keepParent"));
    }
}
