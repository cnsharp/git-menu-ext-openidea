//! Exports files changed between exactly two selected commits.
//! Port of `ExportChangedFilesAction.kt`. OpenIDEA has no Vcs.Log context menu,
//! so commits are chosen from a native picker fed by `Project::vcs_log`.

use crate::{git, parse, prompt, settings};
use openidea_plugin::{Error, Invocation, PickItem};

pub const TITLE: &str = "Git Menu Ext";
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// A regular blob from the selected revision, with its exact Git path.
pub struct ExportFile {
    pub blob: String,
    pub path: String,
}

/// Parses NUL-delimited `git diff --raw -z --no-renames` output, keeping only
/// regular blobs (100644 / 100755). Symlinks (120000), gitlinks (160000) and
/// unsafe paths are skipped, and paths are preserved verbatim.
pub fn changed_blobs(raw: &str) -> Vec<ExportFile> {
    let mut fields = raw.split('\0');
    let mut out = Vec::new();
    while let Some(meta) = fields.next() {
        let Some(path) = fields.next() else { break };
        if !safe_git_path(path) {
            continue;
        }
        let Some(meta) = meta.strip_prefix(':') else { continue };
        let mut parts = meta.split(' ');
        let (Some(_old_mode), Some(new_mode), Some(_old_sha), Some(blob), Some(_status)) =
            (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if (new_mode != "100644" && new_mode != "100755")
            || !matches!(blob.len(), 40 | 64)
            || !blob.bytes().all(|b| b.is_ascii_hexdigit())
        {
            continue;
        }
        out.push(ExportFile { blob: blob.to_owned(), path: path.to_owned() });
    }
    out
}

/// Git tree paths are slash-separated, relative and cannot escape the worktree or `.git`.
fn safe_git_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == ".." || part.eq_ignore_ascii_case(".git"))
}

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
    let diff = git::run(
        &project,
        &["diff", "--raw", "-z", "--no-renames", "--no-abbrev", "--diff-filter=ACMR", &base, newest],
    )?;
    if diff.status != Some(0) {
        return Err(format!("git diff failed: {}", diff.stderr.trim()).into());
    }
    let blobs = changed_blobs(&diff.stdout);
    let paths: Vec<String> = blobs.iter().map(|file| file.path.clone()).collect();
    let allowed = parse::filter_extensions(&paths, &extensions);
    let files: Vec<ExportFile> = blobs.into_iter().filter(|file| allowed.contains(&file.path)).collect();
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
    let target = result
        .stdout
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("EXPORT_TARGET="))
        .ok_or("Export did not report a target path.")?;

    task.report(4, Some(4), None);
    let detail = format!("Exported {} file(s) to:\n{target}", files.len());
    prompt::info(TITLE, &detail);
    Ok(Some(detail))
}

/// Builds a `bash -c` script that writes each blob from the selected revision
/// into a freshly created staging directory with its exact Git path, optionally
/// zipping it. Nothing is read from the live worktree, so symlinks in history
/// cannot leak files from outside the checkout, and a pre-existing link at the
/// destination cannot redirect writes. Cleanup only removes the fresh staging
/// directory. Every path is single-quoted through `shell_quote`.
fn export_script(git_root: &str, output_dir: &str, name: &str, files: &[ExportFile], as_zip: bool) -> String {
    let output_dir = output_dir.trim_end_matches('/');
    let git_root = git_root.trim_end_matches('/');
    let template = if as_zip {
        "\"${TMPDIR:-/tmp}/git-menu-ext.XXXXXX\"".to_owned()
    } else {
        parse::shell_quote(&format!("{output_dir}/{name}.XXXXXX"))
    };
    let mut script = String::from("set -eu\n");
    script.push_str(&format!("staging=$(mktemp -d {template})\n"));
    script.push_str("cleanup=1\n");
    script.push_str("trap 'if [ \"$cleanup\" = 1 ]; then rm -rf \"$staging\"; fi' EXIT\n");
    if as_zip {
        script.push_str(&format!("root=\"$staging\"{}\n", parse::shell_quote(&format!("/{name}"))));
    } else {
        script.push_str("root=\"$staging\"\n");
    }
    script.push_str("mkdir -p \"$root\"\n");

    for file in files {
        script.push_str(&format!("dest=\"$root\"{}\n", parse::shell_quote(&format!("/{}", file.path))));
        script.push_str("mkdir -p \"$(dirname \"$dest\")\"\n");
        script.push_str(&format!(
            "git -C {} cat-file blob {} > \"$dest\"\n",
            parse::shell_quote(git_root),
            parse::shell_quote(&file.blob),
        ));
    }

    if as_zip {
        let archive = "$staging/export.zip";
        let target = format!("{output_dir}/{name}.zip");
        script.push_str(&format!("archive={archive}\n"));
        script.push_str("if command -v zip >/dev/null 2>&1; then\n");
        script.push_str(&format!("  (cd \"$staging\" && zip -qr \"$archive\" {})\n", parse::shell_quote(name)));
        script.push_str("elif command -v ditto >/dev/null 2>&1; then\n");
        script.push_str(&format!("  ditto -c -k --keepParent \"$root\" \"$archive\"\n"));
        script.push_str("else echo 'no zip tool available' >&2; exit 1; fi\n");
        script.push_str(&format!(
            "if [ -e {} ] && [ ! -f {} ] && [ ! -L {} ]; then echo 'destination is a directory' >&2; exit 1; fi\n",
            parse::shell_quote(&target),
            parse::shell_quote(&target),
            parse::shell_quote(&target),
        ));
        script.push_str(&format!("rm -f {}\n", parse::shell_quote(&target)));
        script.push_str(&format!("mv \"$archive\" {}\n", parse::shell_quote(&target)));
        script.push_str(&format!("printf 'EXPORT_TARGET=%s\\n' {}\n", parse::shell_quote(&target)));
    } else {
        script.push_str("cleanup=0\n");
        script.push_str("printf 'EXPORT_TARGET=%s\\n' \"$staging\"\n");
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
    fn changed_blobs_skips_symlinks_and_preserves_exact_paths() {
        let sha = "a".repeat(40);
        let raw = format!(
            ":000000 100644 0000000 {sha} A\0src/a b.txt\0\
             :000000 100755 0000000 {sha} A\0run.sh\0\
             :000000 120000 0000000 {sha} A\0link\0\
             :000000 160000 0000000 {sha} A\0submodule\0\
             :000000 100644 0000000 {sha} A\0../escape\0"
        );
        let files = changed_blobs(&raw);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].path, "src/a b.txt");
        assert_eq!(files[0].blob, sha);
        assert_eq!(files[1].path, "run.sh");
    }

    #[test]
    fn builds_directory_export_script_from_blobs() {
        let files = [ExportFile { blob: "b".repeat(40), path: "src/a b.txt".to_owned() }];
        let script = export_script("/repo", "/out/", "proj-aaa-bbb", &files, false);
        assert!(script.contains("mktemp -d '/out/proj-aaa-bbb.XXXXXX'"));
        assert!(script.contains("trap 'if [ \"$cleanup\" = 1 ]; then rm -rf \"$staging\"; fi' EXIT"));
        assert!(script.contains("dest=\"$root\"'/src/a b.txt'"));
        assert!(script.contains("git -C '/repo' cat-file blob 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' > \"$dest\""));
        assert!(script.contains("cleanup=0"));
        assert!(!script.contains("cp -f"));
    }

    #[test]
    fn builds_zip_export_script() {
        let files = [ExportFile { blob: "c".repeat(40), path: "a.txt".to_owned() }];
        let script = export_script("/repo", "/out", "proj-a-b", &files, true);
        assert!(script.contains("zip -qr \"$archive\" 'proj-a-b'"));
        assert!(script.contains("ditto -c -k --keepParent \"$root\" \"$archive\""));
        assert!(script.contains("rm -f '/out/proj-a-b.zip'"));
        assert!(script.contains("printf 'EXPORT_TARGET=%s\\n' '/out/proj-a-b.zip'"));
        assert!(!script.contains("cleanup=0"));
    }
}
