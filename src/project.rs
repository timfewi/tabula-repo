//! Small, bounded additions to a project's local Tabula workflow.
use crate::storage::{read_file, safe_path, write_atomic, Error, Result};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

const LIMIT: usize = 1024 * 1024;
const GENERATED: [&str; 2] = ["/.tabula/state.json", "/.tabula/index.html"];

fn read_optional(root: &Path, name: &str) -> Result<Option<(String, fs::Permissions)>> {
    let path = safe_path(root, name)?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() {
        return Err(Error::new(format!("{name} must be a regular file")).kind("unsafe"));
    }
    let text = String::from_utf8(read_file(&path, LIMIT)?)
        .map_err(|_| Error::new(format!("{name} must be UTF-8 text")))?;
    Ok(Some((text, metadata.permissions())))
}

fn newline(text: &str) -> &'static str {
    if text
        .find('\n')
        .is_some_and(|index| index > 0 && text.as_bytes().get(index - 1) == Some(&b'\r'))
    {
        "\r\n"
    } else {
        "\n"
    }
}

fn append(text: &mut String, lines: &[&str]) {
    let eol = newline(text);
    if !text.is_empty() {
        if !text.ends_with('\n') {
            text.push_str(eol);
        }
        if !text.ends_with(&format!("{eol}{eol}")) {
            text.push_str(eol);
        }
    }
    for line in lines {
        text.push_str(line);
        text.push_str(eol);
    }
}

fn ignored_rules(text: &str) -> Vec<&'static str> {
    // An exact rule at the end takes precedence over earlier negations. Avoid
    // attempting to interpret the complete Git glob dialect: a later negation
    // conservatively requires a new exact rule, even when it targets another file.
    let lines: Vec<_> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|line| line.trim_end_matches([' ', '\t', '\r']))
        .collect();
    let negation = lines.iter().rposition(|line| line.starts_with('!'));
    GENERATED
        .into_iter()
        .filter(|rule| {
            lines
                .iter()
                .rposition(|line| line == rule)
                .is_none_or(|last| negation.is_some_and(|negation| negation > last))
        })
        .collect()
}

// Let Git resolve global ignores, local excludes, worktrees and negations.
// Only an explicit "not ignored" permits edits in a checkout. An unavailable
// Git or a failed lookup must not prevent a local receipt or view refresh.
fn private_guide(root: &Path, ignore: &str) -> bool {
    if !root.ancestors().any(|dir| dir.join(".git").exists()) {
        // A project may have a .gitignore before git init.
        return ignore
            .trim_start_matches('\u{feff}')
            .lines()
            .rev()
            .find_map(|line| match line.trim_end() {
                ".tabula" | ".tabula/" | "/.tabula" | "/.tabula/" => Some(true),
                "!.tabula" | "!.tabula/" | "!/.tabula" | "!/.tabula/" => Some(false),
                _ => None,
            })
            .unwrap_or(false);
    }
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "core.fsmonitor=false",
            "check-ignore",
            "--no-index",
            "--quiet",
            "--",
            ".tabula/",
        ])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    !matches!(status, Ok(exit) if exit.code() == Some(1))
}

/// Validate local output paths and exclude generated files for shared guides.
pub fn prepare(root: &Path) -> Result<()> {
    let directory = safe_path(root, ".tabula")?;
    if directory.try_exists()? && !directory.is_dir() {
        return Err(Error::new(".tabula must be a directory").kind("unsafe"));
    }
    let output = safe_path(root, ".tabula/index.html")?;
    if output.try_exists()? && !output.is_file() {
        return Err(Error::new(".tabula/index.html must be a regular file").kind("unsafe"));
    }
    let existing = read_optional(root, ".gitignore")?;
    let (mut ignore, permissions) = existing
        .map(|(text, permissions)| (text, Some(permissions)))
        .unwrap_or_default();
    let missing = ignored_rules(&ignore);
    if missing.is_empty() || private_guide(root, &ignore) {
        return Ok(());
    }
    let mut lines = vec!["# Generated Tabula files (local to this checkout)."];
    lines.extend(missing);
    append(&mut ignore, &lines);
    if ignore.len() > LIMIT {
        return Err(
            Error::new(format!("project integration exceeds {LIMIT} bytes")).kind("oversized"),
        );
    }
    write_atomic(root, ".gitignore", ignore.as_bytes())?;
    if let Some(permissions) = permissions {
        fs::set_permissions(safe_path(root, ".gitignore")?, permissions)?;
    }
    Ok(())
}
