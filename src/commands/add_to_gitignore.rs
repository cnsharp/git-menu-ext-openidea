//! Adds the selected file(s)/folder(s) to `.gitignore`, untracking them first when they
//! are already tracked (`git rm --cached`, same as the Kotlin action).

use crate::{git, parse};
use openidea_plugin::{Error, Invocation};

pub fn run(ctx: &Invocation) -> Result<Option<String>, Error> {
    let project = ctx.project().ok_or("no project is open")?;
    let paths = ctx.selected_paths();
    if paths.is_empty() {
        return Err("Select one or more files in the project view.".into());
    }

    let root = git::root(&project)?;
    let gitignore = format!("{}/.gitignore", root.trim_end_matches('/'));

    let mut entries: Vec<String> = Vec::new();
    let mut untracked = 0usize;
    for path in paths {
        let Some(relative) = relative_path(&root, &path) else { continue };
        if relative.is_empty() {
            continue;
        }
        let is_dir = std::path::Path::new(&path).is_dir();
        let entry = gitignore_entry(&relative, is_dir);
        if entries.contains(&entry) {
            continue;
        }

        // git ls-files succeeds only for tracked paths; --cached keeps the working tree file.
        let check = git::run(&project, &["ls-files", "--error-unmatch", "--", &relative])?;
        if check.status == Some(0) {
            let mut args = vec!["rm", "--cached"];
            if is_dir {
                args.push("-r");
            }
            args.push("--");
            args.push(&relative);
            let removed = git::run(&project, &args)?;
            if removed.status != Some(0) {
                return Err(format!("Failed to untrack '{relative}': {}", removed.stderr.trim()).into());
            }
            untracked += 1;
        }
        entries.push(entry);
    }

    if entries.is_empty() {
        return Ok(None);
    }

    // Read through bash so this works even when the git root is above the IDE project root.
    let existing = git::bash(&project, &format!("cat {} 2>/dev/null || true", parse::shell_quote(&gitignore)))?;
    let content = parse::append_gitignore(&existing.stdout, &entries);
    let write = format!(
        "printf '%s' {} > {}",
        parse::shell_quote(&content),
        parse::shell_quote(&gitignore)
    );
    let result = git::bash(&project, &write)?;
    if result.status != Some(0) {
        return Err(format!("Failed to write .gitignore: {}", result.stderr.trim()).into());
    }

    let detail = format!(
        "Added {} entr{} to .gitignore{}",
        entries.len(),
        if entries.len() == 1 { "y" } else { "ies" },
        if untracked > 0 { format!("\nUntracked {untracked} file(s) with git rm --cached") } else { String::new() }
    );
    Ok(Some(detail))
}

/// A directory needs a trailing slash so git treats the entry as a directory.
fn gitignore_entry(relative: &str, is_dir: bool) -> String {
    if is_dir { format!("{relative}/") } else { relative.to_owned() }
}

fn relative_path(root: &str, path: &str) -> Option<String> {
    let root = root.trim_end_matches('/');
    let path = path.trim_end_matches('/');
    if path == root {
        return Some(String::new());
    }
    path.strip_prefix(&format!("{root}/")).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_root_relative_path() {
        assert_eq!(relative_path("/repo", "/repo/src/a.txt").as_deref(), Some("src/a.txt"));
        assert_eq!(relative_path("/repo/", "/repo").as_deref(), Some(""));
        assert_eq!(relative_path("/repo", "/other/a.txt"), None);
    }

    #[test]
    fn directory_entries_get_a_trailing_slash() {
        assert_eq!(gitignore_entry("src/generated", true), "src/generated/");
        assert_eq!(gitignore_entry("src/a.txt", false), "src/a.txt");
    }
}
