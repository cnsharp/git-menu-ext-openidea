//! Thin wrappers around the host's approved `git` / `bash` processes.
//! Every command runs in the trusted project's root, just like the Kotlin
//! plugin's `runGit(..., dir = basePath)`.

use openidea_plugin::{Error, ProcessOutput, Project};

/// Runs `git` in the project root and returns the raw process output.
pub fn run(project: &Project, args: &[&str]) -> Result<ProcessOutput, Error> {
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    project.run_process("git", &args, None)
}

/// Runs `git` and returns trimmed stdout, or an error carrying stderr.
pub fn stdout(project: &Project, args: &[&str]) -> Result<String, Error> {
    let out = run(project, args)?;
    if out.status == Some(0) {
        Ok(out.stdout.trim().to_owned())
    } else {
        let detail = if out.stderr.trim().is_empty() { out.stdout } else { out.stderr };
        Err(Error::Failed(format!("git {} failed: {}", args.join(" "), detail.trim())))
    }
}

/// Runs a `bash -c` script in the project root (used for export file writes).
pub fn bash(project: &Project, script: &str) -> Result<ProcessOutput, Error> {
    let args = ["-c".to_owned(), script.to_owned()];
    project.run_process("bash", &args, None)
}

/// The git worktree root, which may differ from the IDE project root.
pub fn root(project: &Project) -> Result<String, Error> {
    match stdout(project, &["rev-parse", "--show-toplevel"]) {
        Ok(path) if !path.is_empty() => Ok(path),
        _ => {
            let project_root = project.root()?;
            Ok(project
                .vcs_repository_at(&project_root)?
                .map(|repo| repo.root)
                .unwrap_or(project_root))
        }
    }
}
