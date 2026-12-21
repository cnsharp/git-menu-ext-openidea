//! Pure parsing / filtering logic ported from the IntelliJ plugin's Kotlin actions.
//! Kept free of host calls so it can be unit-tested natively.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutdatedBranch {
    pub name: String,
    pub is_merged: bool,
}

/// The branch marked with `*` in `git branch` output.
pub fn current_branch(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|line| {
            let line = line.trim();
            line.strip_prefix("* ").map(|name| name.trim().to_owned())
        })
        .filter(|name| !name.is_empty())
}

/// Branch names from `git branch` output, with the leading `*` removed.
pub fn local_branches(output: &str) -> Vec<String> {
    output
        .lines()
        .map(|line| line.trim().trim_start_matches('*').trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect()
}

/// Case-insensitive keyword filter, mirroring `grep -i` in the Kotlin action.
pub fn filter_by_keyword(branches: &[String], keyword: &str) -> Vec<String> {
    let keyword = keyword.trim();
    if keyword.is_empty() {
        return branches.to_vec();
    }
    branches
        .iter()
        .filter(|name| name.to_lowercase().contains(&keyword.to_lowercase()))
        .cloned()
        .collect()
}

/// `origin/foo` -> `("origin", "foo")`. Returns `None` for `HEAD ->` lines.
pub fn split_remote(line: &str) -> Option<(String, String)> {
    if line.is_empty() || line.contains("HEAD ->") {
        return None;
    }
    let mut parts = line.splitn(2, '/');
    let remote = parts.next()?.to_owned();
    let branch = parts.next()?.to_owned();
    (!remote.is_empty() && !branch.is_empty()).then_some((remote, branch))
}

/// Parses `git branch -r` output into `(remote, branch)` pairs.
pub fn remote_branches(output: &str) -> Vec<(String, String)> {
    output.lines().map(str::trim).filter_map(split_remote).collect()
}

/// Parses `git branch -vv` lines whose upstream is `gone`, skipping the current branch.
pub fn gone_branches(vv_output: &str, current: &str, merged: &[String]) -> Vec<OutdatedBranch> {
    vv_output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| {
            let trimmed = line.trim().trim_start_matches('*').trim();
            let name = trimmed.split_whitespace().next()?.to_owned();
            if name == current {
                return None;
            }
            let gone = trimmed
                .split_once('[')
                .and_then(|(_, rest)| rest.split_once(']').map(|(bracket, _)| bracket))
                .is_some_and(|bracket| {
                    bracket.split_once(':').is_some_and(|(_, upstream)| upstream.trim().starts_with("gone"))
                });
            if gone {
                let is_merged = merged.iter().any(|m| m == &name);
                Some(OutdatedBranch { name, is_merged })
            } else {
                None
            }
        })
        .collect()
}

/// Keeps only the selected hashes from `git log --topo-order`; first is newest.
pub fn order_commits(log_output: &str, selected: &[String]) -> Vec<String> {
    log_output
        .lines()
        .map(str::trim)
        .filter(|hash| selected.iter().any(|s| s == hash))
        .map(str::to_owned)
        .collect()
}

/// Extension filter: `"vue ts js"` keeps files ending in `.vue`, `.ts`, `.js`.
pub fn filter_extensions(files: &[String], extensions: &str) -> Vec<String> {
    let exts: Vec<String> = extensions
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(|s| s.trim().trim_start_matches('.').to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    if exts.is_empty() {
        return files.to_vec();
    }
    files
        .iter()
        .filter(|file| exts.iter().any(|ext| file.ends_with(&format!(".{ext}"))))
        .cloned()
        .collect()
}

/// Appends new `.gitignore` entries, skipping ones already present, with a blank separator line.
pub fn append_gitignore(existing: &str, entries: &[String]) -> String {
    let existing_lines: Vec<&str> = existing.lines().map(str::trim).collect();
    let mut out = existing.trim_end_matches('\n').to_owned();
    let mut added = false;
    for entry in entries {
        let entry = entry.trim();
        if entry.is_empty() || existing_lines.contains(&entry) || out.lines().any(|line| line.trim() == entry) {
            continue;
        }
        if !added && !out.is_empty() && !out.ends_with("\n\n") {
            out.push_str("\n\n");
        }
        out.push_str(entry);
        out.push('\n');
        added = true;
    }
    out
}

/// POSIX single-quote escaping for every user-controlled path/argument passed to `bash -c`.
pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_local_branches_and_skips_current() {
        let out = "* main\n  feature/a\n  release-1\n";
        assert_eq!(current_branch(out), Some("main".into()));
        let branches = local_branches(out);
        assert_eq!(branches, ["main", "feature/a", "release-1"]);
        assert_eq!(filter_by_keyword(&branches, "RELEASE"), ["release-1"]);
    }

    #[test]
    fn parses_remote_branches() {
        let out = "  origin/main\n  origin/HEAD -> origin/main\n  origin/release-1\n";
        assert_eq!(
            remote_branches(out),
            [("origin".into(), "main".into()), ("origin".into(), "release-1".into())]
        );
    }

    #[test]
    fn detects_gone_branches_and_merged_state() {
        let vv = "* main 0123 initial\n\
                  gone-one 4567 [origin/gone-one: gone]\n\
                  gone-two 89ab [origin/gone-two: gone]\n\
                  alive cdef [origin/alive]\n";
        let found = gone_branches(vv, "main", &["gone-one".to_owned()]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], OutdatedBranch { name: "gone-one".into(), is_merged: true });
        assert_eq!(found[1], OutdatedBranch { name: "gone-two".into(), is_merged: false });
    }

    #[test]
    fn orders_only_selected_commits() {
        let log = "aaa\nbbb\nccc\n";
        assert_eq!(order_commits(log, &["ccc".into(), "aaa".into()]), ["aaa", "ccc"]);
    }

    #[test]
    fn filters_extensions() {
        let files = ["a.vue".to_owned(), "b.ts".to_owned(), "c.txt".to_owned()];
        assert_eq!(filter_extensions(&files, ".vue ts"), ["a.vue", "b.ts"]);
        assert_eq!(filter_extensions(&files, ""), files);
    }

    #[test]
    fn appends_gitignore_without_duplicates() {
        let out = append_gitignore("node_modules\n", &["dist".into(), "node_modules".into(), "build".into()]);
        assert_eq!(out, "node_modules\n\ndist\nbuild\n");
    }

    #[test]
    fn quotes_shell_arguments() {
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
    }
}
