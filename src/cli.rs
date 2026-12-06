use crate::*;
use std::{
    ffi::OsStr,
    io::{Read, Write},
    path::{Path, PathBuf},
};
const COMMANDS: &[&str] = &[
    "init",
    "update",
    "check",
    "doctor",
    "context",
    "test-snapshot",
    "import-test",
    "view",
];
fn help(command: &str) -> &'static str {
    match command {
        "init" => include_str!("help/init.txt"),
        "update" => include_str!("help/update.txt"),
        "check" => include_str!("help/check.txt"),
        "doctor" => include_str!("help/doctor.txt"),
        "context" => include_str!("help/context.txt"),
        "test-snapshot" => include_str!("help/test-snapshot.txt"),
        "import-test" => include_str!("help/import-test.txt"),
        "view" => include_str!("help/view.txt"),
        _ => include_str!("help/main.txt"),
    }
}
fn usage(command: &str) -> String {
    help(command).split("\n\n").next().unwrap().to_string() + "\n"
}
fn parse_error(command: &str, message: &str) -> (i32, String, String) {
    (
        2,
        String::new(),
        format!(
            "{}tabula{}: error: {message}\n",
            usage(command),
            if command.is_empty() {
                String::new()
            } else {
                format!(" {command}")
            }
        ),
    )
}
fn integer(text: &str) -> Option<i64> {
    let text = text.trim_matches(compat::is_space);
    let (negative, digits) = if let Some(t) = text.strip_prefix('-') {
        (true, t)
    } else {
        (false, text.strip_prefix('+').unwrap_or(text))
    };
    let mut value = 0i64;
    let mut previous_digit = false;
    let mut count = 0;
    for c in digits.chars() {
        if c == '_' {
            if !previous_digit {
                return None;
            }
            previous_digit = false;
            continue;
        }
        let d = compat::decimal(c)?;
        count += 1;
        value = value.saturating_mul(10).saturating_add(d as i64);
        previous_digit = true;
    }
    if count == 0 || !previous_digit {
        None
    } else {
        Some(if negative { -value } else { value })
    }
}
fn optional(text: &str) -> bool {
    text.starts_with('-')
        && text != "-"
        && !regex::Regex::new(r"^-[0-9]+(?:\.[0-9]*)?$")
            .unwrap()
            .is_match(text)
}
pub fn run(args: &[String], input: &[u8]) -> (i32, String, String) {
    run_with_review(args, input, |_, _| {
        Err(Error::new(
            "Interactive review requires the tabula executable",
        ))
    })
}

fn run_with_review(
    args: &[String],
    input: &[u8],
    start_review: impl FnOnce(&Path, bool) -> Result<()>,
) -> (i32, String, String) {
    let Some(command) = args.first().map(String::as_str) else {
        return parse_error("", "the following arguments are required: command");
    };
    if command.starts_with("--") && command.len() > 2 && "--version".starts_with(command) {
        return (0, "Tabula 0.1.0\n".into(), String::new());
    }
    if command == "-h"
        || (command.starts_with("--") && command.len() > 2 && "--help".starts_with(command))
    {
        return (0, help("").into(), String::new());
    }
    if optional(command) {
        return parse_error("", "the following arguments are required: command");
    }
    if !COMMANDS.contains(&command) {
        return parse_error(
            "",
            &format!(
                "argument command: invalid choice: {} (choose from {})",
                compat::repr(&json!(command)),
                COMMANDS
                    .iter()
                    .map(|x| format!("'{x}'"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }
    let mut root = None;
    let mut purpose = None;
    let mut files = vec![];
    let mut review = vec![];
    let mut upgrade = false;
    let mut as_json = false;
    let mut open = false;
    let mut serve_review = false;
    let mut max_bytes = None;
    let mut unknown = vec![];
    let mut i = 1;
    let mut positional = false;
    while i < args.len() {
        let arg = &args[i];
        if !positional && (arg == "--help" || arg == "-h") {
            return (0, help(command).into(), String::new());
        }
        if !positional && arg == "--" {
            positional = true;
            i += 1;
            continue;
        }
        let (option, inline) = if !positional {
            arg.split_once('=')
                .map(|(a, b)| (a, Some(b.to_string())))
                .unwrap_or((arg, None))
        } else {
            (arg.as_str(), None)
        };
        let mut options = vec!["--help", "--json"];
        match command {
            "init" => options.push("--purpose"),
            "update" => options.extend(["--upgrade", "--review"]),
            "context" => options.extend(["--files", "--max-bytes"]),
            "test-snapshot" => options.push("--files"),
            "view" => options.extend(["--open", "--review"]),
            _ => {}
        }
        let matches: Vec<_> = options
            .iter()
            .filter(|x| option.starts_with("--") && x.starts_with(option))
            .copied()
            .collect();
        let option = if !positional && matches.len() == 1 {
            matches[0]
        } else {
            option
        };
        if !positional && matches.len() > 1 {
            return parse_error(
                command,
                &format!(
                    "ambiguous option: {option} could match {}",
                    matches.join(", ")
                ),
            );
        }
        let switch = ["--help", "--json", "--upgrade", "--open"].contains(&option)
            || (command == "view" && option == "--review");
        if !positional && switch {
            if let Some(value) = &inline {
                return parse_error(
                    command,
                    &format!(
                        "argument {option}: ignored explicit argument {}",
                        compat::repr(&json!(value))
                    ),
                );
            }
            if option == "--help" {
                return (0, help(command).into(), String::new());
            }
        }
        if !positional && option == "--json" {
            as_json = true;
        } else if !positional && option == "--upgrade" && command == "update" {
            upgrade = true;
        } else if !positional && option == "--open" && command == "view" {
            open = true;
        } else if !positional && option == "--review" && command == "view" {
            serve_review = true;
        } else if !positional
            && ((option == "--purpose" && command == "init")
                || (option == "--max-bytes" && command == "context"))
        {
            let value = if let Some(value) = inline {
                value
            } else {
                if i + 1 >= args.len() || optional(&args[i + 1]) {
                    return parse_error(
                        command,
                        &format!("argument {option}: expected one argument"),
                    );
                }
                i += 1;
                args[i].clone()
            };
            if option == "--purpose" {
                purpose = Some(value);
            } else {
                match integer(&value) {
                    Some(n) => max_bytes = Some(n),
                    None => {
                        return parse_error(
                            command,
                            &format!(
                                "argument --max-bytes: invalid int value: {}",
                                compat::repr(&json!(value))
                            ),
                        )
                    }
                }
            }
        } else if !positional
            && ((option == "--files" && ["context", "test-snapshot"].contains(&command))
                || (option == "--review" && command == "update"))
        {
            let mut values = vec![];
            if let Some(value) = inline {
                values.push(value);
            } else {
                while i + 1 < args.len() && !optional(&args[i + 1]) {
                    i += 1;
                    values.push(args[i].clone());
                }
            }
            if values.is_empty() {
                return parse_error(
                    command,
                    &format!("argument {option}: expected at least one argument"),
                );
            }
            if option == "--files" {
                files = values;
            } else {
                review = values;
            }
        } else if !positional && optional(arg) {
            unknown.push(arg.clone());
        } else if root.is_none() {
            root = Some(arg.clone());
        } else {
            unknown.push(arg.clone());
        }
        i += 1;
    }
    let mut required = vec![];
    if command == "init" && purpose.is_none() {
        required.push("--purpose");
    }
    if ["context", "test-snapshot"].contains(&command) && files.is_empty() {
        required.push("--files");
    }
    if command == "context" && max_bytes.is_none() {
        required.push("--max-bytes");
    }
    if !required.is_empty() {
        return parse_error(
            command,
            &format!(
                "the following arguments are required: {}",
                required.join(", ")
            ),
        );
    }
    if !unknown.is_empty() {
        return parse_error(
            "",
            &format!("unrecognized arguments: {}", unknown.join(" ")),
        );
    }
    if serve_review && as_json {
        return parse_error(command, "--review cannot be combined with --json");
    }
    let result = (|| -> Result<V> {
        let root = PathBuf::from(root.as_deref().unwrap_or(".")).canonicalize()?;
        if !root.is_dir() {
            return Err(Error::new("repository root must be a directory"));
        }
        match command {
            "init" => operations::initialize(&root, purpose.as_deref().unwrap()),
            "update" => operations::update(&root, upgrade, &review),
            "check" => operations::check(&root),
            "doctor" => operations::doctor(&root),
            "context" => context::context(&root, &files, max_bytes.unwrap(), as_json),
            "test-snapshot" => evidence::test_snapshot(&root, &files),
            "import-test" => evidence::import_test(&root, input),
            "view" => {
                if !storage::safe_path(&root, ".tabula")?.is_dir() {
                    return Err(Error::new("no Tabula guide; use tabula init first"));
                }
                if serve_review {
                    start_review(&root, open)?;
                    return Ok(V::Null);
                }
                project::prepare(&root)?;
                let mut result = view::write(&root)?;
                if open {
                    match open_browser(root.join(view::OUTPUT).as_os_str()) {
                        Ok(()) => result["browser"] = json!("requested"),
                        Err(_) => {
                            result["browser"] = json!("unavailable");
                            result["hint"] = json!("Open .tabula/index.html in your browser; the HTML was generated successfully.");
                        }
                    }
                }
                Ok(result)
            }
            _ => unreachable!(),
        }
    })();
    let result = match result {
        Ok(V::Null) if serve_review => return (0, String::new(), String::new()),
        Ok(v) => v,
        Err(e) => {
            let mut v = json!({"status":"error"});
            for (k, x) in entries(&e.diagnostic(None, None)) {
                v[k] = x.clone();
            }
            v
        }
    };
    let code = match s(&result["status"]) {
        "error" => 2,
        "stale" => 1,
        _ => 0,
    };
    let mut output = context::render(&result, as_json);
    if command == "init" && code == 0 && !as_json {
        output.push_str(concat!(
            "\nTo make the guide discoverable, add this to AGENTS.md or your ",
            "coding agent's project instructions:\n\n",
            "Read [.tabula/ENTRY.md](.tabula/ENTRY.md) before editing. ",
            "After changing a card or a cited file, run `tabula check .`. ",
            "Review affected sections and correct the guide before running `tabula update .`. ",
            "If there is no local baseline, review all cards before recording one.\n",
        ));
    }
    if command == "context" && max_bytes.is_some_and(|n| n <= 0 || output.len() > n as usize) {
        return (
            2,
            String::new(),
            "tabula: byte budget cannot fit response; increase --max-bytes\n".into(),
        );
    }
    (code, output, String::new())
}

fn open_browser(target: &OsStr) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("/usr/bin/open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = std::process::Command::new("xdg-open");
    let status = command
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("browser launcher failed"))
    }
}
fn serve_review(root: &Path, open: bool) -> Result<()> {
    let server = review_server::ReviewServer::bind()?;
    let url = server.url();
    {
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "Local review: {url}\nPress Ctrl+C to stop.")?;
        stdout.flush()?;
    }
    if open {
        let launch = std::thread::Builder::new().spawn(move || {
            if let Err(e) = open_browser(OsStr::new(&url)) {
                eprintln!("tabula: cannot open the browser: {e}; open the printed URL manually");
            }
        });
        if let Err(e) = launch {
            eprintln!(
                "tabula: cannot start the browser launcher: {e}; open the printed URL manually"
            );
        }
    }
    server.serve(root)
}

pub fn main() -> i32 {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let mut input = vec![];
    if args.first().is_some_and(|x| x == "import-test") {
        if let Err(e) = std::io::stdin().take(16001).read_to_end(&mut input) {
            eprintln!("tabula: {e}");
            return 2;
        }
    }
    let (code, out, err) = run_with_review(&args, &input, serve_review);
    let _ = std::io::stdout().write_all(out.as_bytes());
    let _ = std::io::stderr().write_all(err.as_bytes());
    code
}

#[cfg(test)]
mod tests {
    use super::{run_with_review, Path};

    #[test]
    fn review_uses_interactive_dispatch_only_with_a_guide_and_without_json() {
        let repo = tempfile::tempdir().unwrap();
        std::fs::create_dir(repo.path().join(".tabula")).unwrap();
        let root = repo.path().to_str().unwrap();
        let args = |options: &[&str]| {
            ["view", root]
                .into_iter()
                .chain(options.iter().copied())
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let review = args(&["--review", "--open"]);
        let served = |root: &Path, open: bool| {
            assert_eq!(root, repo.path().canonicalize().unwrap());
            assert!(open);
            Ok(())
        };
        assert_eq!(run_with_review(&review, &[], served).0, 0);
        assert!(!repo.path().join(".tabula/index.html").exists());
        let with_json = args(&["--json", "--review"]);
        let (code, out, err) = run_with_review(&with_json, &[], |_, _| panic!("started review"));
        assert_eq!(code, 2);
        assert!(out.is_empty());
        assert!(err.contains("--review cannot be combined with --json"));
    }
}
