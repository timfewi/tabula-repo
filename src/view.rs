//! A local, derived HTML snapshot of the same evidence used by `check`.
//!
//! The page renders each registered card as an inscribed tablet and explains,
//! in plain words, what every file in `.tabula` is for.
use crate::prose::{escape, Prose};
use crate::storage::{safe_path, write_atomic, Result};
use crate::*;
use std::{path::Path, time::SystemTime};

pub const OUTPUT: &str = ".tabula/index.html";

fn badge(value: &str) -> String {
    let tone = match value {
        "current" | "acknowledged" | "pass" => "good",
        "stale" | "invalidated" | "fail" | "removed" | "error" => "attention",
        _ => "neutral",
    };
    format!("<span class=\"badge {tone}\">{}</span>", escape(value))
}

fn freshness_note(value: &str) -> &'static str {
    match value {
        "current" => "The linked files are exactly as they were at the last update.",
        "stale" => "This text or a file it links to changed since the last update. Re-read it against the code.",
        "removed" => "This section was in the last receipt but no longer exists in the guide.",
        _ => "Nothing has been recorded yet, so there is nothing to compare with.",
    }
}

fn review_note(value: &str) -> &'static str {
    match value {
        "acknowledged" => "Someone confirmed this explanation against exactly these bytes.",
        "invalidated" => "It was confirmed once, but the text or its files changed since.",
        _ => "Nobody has confirmed this explanation yet.",
    }
}

fn path_list<'a>(paths: impl Iterator<Item = &'a str>) -> String {
    let paths: Vec<_> = paths
        .map(|path| format!("<li><code>{}</code></li>", escape(path)))
        .collect();
    if paths.is_empty() {
        "<p class=\"muted\">No linked files.</p>".into()
    } else {
        format!("<ul class=\"paths\">{}</ul>", paths.join(""))
    }
}

fn marginalia(key: &str, section: &V, freshness: &str) -> String {
    let review = s(&section["review"]);
    let sources: Vec<_> = items(&section["sources"]).map(s).collect();
    let noun = if sources.len() == 1 { "file" } else { "files" };
    format!(
        "<aside class=\"marginalia\" aria-label=\"Evidence for this section\">\
<div class=\"mark\"><span class=\"mark-label\">Files</span>{}<p>{}</p></div>\
<div class=\"mark\"><span class=\"mark-label\">Review</span>{}<p>{}</p></div>\
<details class=\"sources\"><summary>{} linked {noun}</summary>{}</details>\
<p class=\"section-id\" title=\"Use with tabula update . --review\">ID <code>{}</code></p></aside>",
        badge(freshness),
        freshness_note(freshness),
        badge(review),
        review_note(review),
        sources.len(),
        path_list(sources.iter().copied()),
        escape(key),
    )
}

fn guide(report: &V, comparison: &V, has_receipt: bool) -> String {
    let mut out = String::new();
    for (id, card) in entries(&report["cards"]) {
        let path = s(&card["path"]);
        let mut texts: Vec<_> = entries(&card["sections"]).collect();
        texts.sort_by_key(|(_, section)| section["line"].as_u64());
        let full: String = texts
            .iter()
            .map(|(_, section)| s(&section["text"]))
            .collect();
        let prose = Prose::new(&full, path);
        let role = if id == "entry" {
            "Front page".to_string()
        } else {
            format!("Topic card “{}”", escape(id))
        };
        out.push_str(&format!(
            "<article class=\"tablet card\" data-card id=\"card-{}\"><p class=\"card-path\"><span>{role}</span> · <code>{}</code></p>",
            escape(id),
            escape(path),
        ));
        let mut rendered = 0;
        for (key, section) in entries(&comparison["sections"]).filter(|(_, v)| s(&v["card"]) == id)
        {
            let freshness = if has_receipt {
                s(&section["freshness"])
            } else {
                "unrecorded"
            };
            let notes = marginalia(key, section, freshness);
            let attributes = format!(
                "data-section data-freshness=\"{}\" data-review=\"{}\"",
                escape(freshness),
                escape(s(&section["review"]))
            );
            match card["sections"].get(key.as_str()) {
                Some(original) => {
                    let text = prose.section(s(&original["text"]));
                    let heading = text.heading.unwrap_or_else(|| {
                        format!("<h3>{}</h3>", escape(s(&original["heading"])))
                    });
                    out.push_str(&format!(
                        "<section class=\"passage\" {attributes}><div class=\"passage-text\">{heading}{}</div>{notes}</section>",
                        text.body,
                    ));
                }
                None => out.push_str(&format!(
                    "<section class=\"passage removed\" {attributes}><div class=\"passage-text\"><h3 class=\"erased\">{}</h3><p class=\"muted\">This part of the guide was deleted or renamed. Run <code>tabula update .</code> to forget it.</p></div>{notes}</section>",
                    escape(key.split_once('/').map(|(_, rest)| rest).unwrap_or(key)),
                )),
            }
            rendered += 1;
        }
        if rendered == 0 {
            out.push_str("<p class=\"muted chiselled\">This card could not be read, so there is nothing to show. The problem is listed under “Problems found”.</p>");
        }
        out.push_str("</article>");
    }
    if out.is_empty() {
        out.push_str("<p class=\"muted\">No readable cards. Inspect the problems below and .tabula/ENTRY.md.</p>");
    }
    out
}

fn file_entry(path: &str, kind: &str, title: &str, body: &str, meta: &str, absent: bool) -> String {
    format!(
        "<li class=\"file{}\"><div class=\"file-head\"><code class=\"file-name\">{}</code><span class=\"file-kind\">{kind}</span></div><h3>{title}</h3><p>{body}</p><p class=\"file-meta\">{meta}</p></li>",
        if absent { " absent" } else { "" },
        escape(path),
    )
}

fn card_meta(card: &V) -> String {
    match card["bytes"].as_u64() {
        Some(bytes) => {
            let sections = len(&card["sections"]);
            format!(
                "{sections} section{} · {bytes} of 10,000 bytes used",
                if sections == 1 { "" } else { "s" }
            )
        }
        None => "Missing or unreadable — see “Problems found”.".into(),
    }
}

fn files(root: &Path, report: &V, stored: &V) -> String {
    let exists = |name: &str| root.join(name).symlink_metadata().is_ok();
    let mut out = String::new();
    out.push_str(&file_entry(
        ".tabula/ENTRY.md",
        "written by people · commit it",
        "The front page of the guide",
        "A short explanation, in the project’s own words, of what this repository does and how its parts fit together. Every link to a project file is a promise: “this paragraph is about that file”. Tabula checks those links; it never rewrites the text.",
        &card_meta(&report["cards"]["entry"]),
        false,
    ));
    let topics: Vec<_> = entries(&report["cards"])
        .filter(|(id, _)| *id != "entry")
        .collect();
    if !report["registration_sha256"].is_null() {
        out.push_str(&file_entry(
            ".tabula/cards.json",
            "written by people · commit it",
            "The list of extra topic cards",
            "When one front page is not enough, deeper topics get their own cards. This file names them. Tabula only reads the cards listed here and never goes looking for other files.",
            &format!(
                "Lists {} topic card{}",
                topics.len(),
                if topics.len() == 1 { "" } else { "s" }
            ),
            false,
        ));
    } else if exists(".tabula/cards.json") {
        out.push_str(&file_entry(
            ".tabula/cards.json",
            "written by people · commit it",
            "The list of extra topic cards",
            "This file should name extra topic cards, but Tabula could not read it.",
            "Unreadable — see “Problems found”.",
            false,
        ));
    } else {
        out.push_str(&file_entry(
            ".tabula/cards.json",
            "optional · not used here",
            "The list of extra topic cards",
            "Not present, so the whole guide lives in ENTRY.md. Add this file only when you want separate cards for bigger topics.",
            "Not present",
            true,
        ));
    }
    for (id, card) in topics {
        out.push_str(&file_entry(
            s(&card["path"]),
            "written by people · commit it",
            &format!("Topic card “{}”", escape(id)),
            "A deeper explanation of one area of the project, with its own links to the files it describes. It is checked exactly like the front page.",
            &card_meta(card),
            false,
        ));
    }
    let (state_meta, state_absent) = match stored["version"].as_u64() {
        Some(version) => {
            (
                format!(
                "Receipt version {version} · remembers {} file{} · {} review{} · {} test note{}",
                len(&stored["sources"]),
                if len(&stored["sources"]) == 1 { "" } else { "s" },
                len(&stored["reviews"]),
                if len(&stored["reviews"]) == 1 { "" } else { "s" },
                len(&stored["tests"]),
                if len(&stored["tests"]) == 1 { "" } else { "s" },
            ),
                false,
            )
        }
        None if exists(".tabula/state.json") => (
            "Present but unreadable — see “Problems found”.".into(),
            false,
        ),
        None => (
            "Not created yet. Run <code>tabula update .</code> once the guide looks right.".into(),
            true,
        ),
    };
    out.push_str(&file_entry(
        ".tabula/state.json",
        "generated · stays on this machine",
        "Tabula’s memory: the receipt",
        "Each <code>tabula update</code> writes down a fingerprint of the guide and of every file it links to, which sections someone confirmed, and any test results you recorded. Later, Tabula compares today’s files with these fingerprints. That is how it notices an explanation that may be out of date. Git ignores it.",
        &state_meta,
        state_absent,
    ));
    out.push_str(&file_entry(
        ".tabula/index.html",
        "generated · stays on this machine",
        "This page",
        "A picture of the guide at one moment, made for reading. It is rebuilt by <code>tabula view</code>, <code>init</code> and <code>update</code>, never on its own, and it never changes the receipt. Git ignores it.",
        "You are reading it",
        false,
    ));
    out
}

fn tests(comparison: &V) -> String {
    let mut rows = String::new();
    for test in items(&comparison["tests"]["results"]) {
        let applicability = s(&test["applicability"]);
        rows.push_str(&format!(
            "<li><div class=\"test-head\"><code>{}</code><span class=\"location\">{} assertion</span></div><div class=\"test-seals\"><span class=\"mark-label\">Outcome</span>{}<span class=\"mark-label\">Files</span>{}</div><p class=\"muted\">{}</p><details class=\"sources\"><summary>Recorded files</summary>{}</details></li>",
            escape(s(&test["check_id"])),
            escape(s(&test["provenance"])),
            badge(s(&test["outcome"])),
            badge(applicability),
            if applicability == "current" {
                "The files this result was recorded for are unchanged."
            } else {
                "Files changed after this result was recorded, so it may no longer apply."
            },
            path_list(entries(&test["sources"]).map(|(name, _)| name.as_str())),
        ));
    }
    if rows.is_empty() {
        "<p class=\"muted\">No test results recorded. Tabula never runs tests itself; you can record the result of a test you ran with <code>tabula test-snapshot</code> and <code>tabula import-test</code>.</p>".into()
    } else {
        format!("<ul class=\"tests\">{rows}</ul>")
    }
}

fn diagnostics(report: &V) -> String {
    let mut rows = String::new();
    for diagnostic in items(&report["diagnostics"]) {
        let line = diagnostic["line"]
            .as_u64()
            .map(|n| format!(":{n}"))
            .unwrap_or_default();
        rows.push_str(&format!(
            "<li><span class=\"diagnostic-kind\">{}</span><div><code>{}{}</code><p>{}</p></div></li>",
            escape(s(&diagnostic["kind"])), escape(s(&diagnostic["file"])), line,
            escape(s(&diagnostic["message"])),
        ));
    }
    if rows.is_empty() {
        "<p class=\"muted\">No problems. Every card and linked file could be read.</p>".into()
    } else {
        format!("<ul class=\"diagnostics\">{rows}</ul>")
    }
}

/// Render current evidence without changing the stored baseline or review assertions.
pub fn write(root: &Path) -> Result<V> {
    safe_path(root, OUTPUT)?;
    let mut report = cards::inspect_repository(root, None);
    let stored = match receipts::load_receipt(root, true) {
        Ok(value) => value,
        Err(error) => {
            report["diagnostics"]
                .as_array_mut()
                .unwrap()
                .push(error.diagnostic(Some(".tabula/state.json"), None));
            V::Null
        }
    };
    let has_receipt = !stored.is_null();
    let comparison = operations::compare(&report, &stored);
    let state = if len(&report["diagnostics"]) > 0 {
        "error"
    } else if !has_receipt {
        "unrecorded"
    } else {
        s(&comparison["status"])
    };
    let (state_message, next_step) = match state {
        "current" => (
            "The guide and cited source bytes match the saved receipt.",
            "Nothing to do. After you change code, run <code>tabula check .</code> to see which explanations need another look.",
        ),
        "stale" => (
            "Source or guide bytes have changed. Review the affected explanations.",
            "Read the sections marked <em>stale</em> below and compare them with the changed files. Fix the wording if needed, then run <code>tabula update .</code> and add <code>--review ID</code> for each section you checked.",
        ),
        "unrecorded" => (
            "No saved receipt. Review the guide, then run tabula update . to record a baseline.",
            "Read the guide below. When it describes the project correctly, run <code>tabula update .</code> so Tabula remembers today’s files.",
        ),
        _ => (
            "Some evidence could not be read or validated. Inspect the diagnostics below.",
            "Fix the items under “Problems found”, then rebuild this page with <code>tabula view .</code>.",
        ),
    };
    let project = root.file_name().unwrap_or_default().to_string_lossy();
    let generated = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let section_count = len(&comparison["sections"]);
    let current_count = entries(&comparison["sections"])
        .filter(|(_, section)| has_receipt && section["freshness"] == "current")
        .count();
    let reviewed_count = entries(&comparison["sections"])
        .filter(|(_, section)| section["review"] == "acknowledged")
        .count();
    let test_count = len(&comparison["tests"]["results"]);
    let changed = if has_receipt && len(&comparison["changed"]) > 0 {
        format!(
            "<p>These files differ from the fingerprints in the receipt:</p>{}",
            path_list(items(&comparison["changed"]).map(s))
        )
    } else if has_receipt {
        "<p class=\"muted\">Nothing changed since the last <code>tabula update</code>.</p>".into()
    } else {
        "<p class=\"muted\">There is no receipt yet, so there is nothing to compare with.</p>"
            .into()
    };
    let receipt = stored["version"]
        .as_u64()
        .map(|n| format!("Receipt v{n}"))
        .unwrap_or_else(|| "No valid receipt".into());
    let replacements = [
        ("<!--TABULA:PROJECT-->", escape(&project)),
        ("<!--TABULA:STATE-->", badge(state)),
        ("<!--TABULA:STATE-MESSAGE-->", state_message.into()),
        ("<!--TABULA:NEXT-STEP-->", next_step.into()),
        ("<!--TABULA:GENERATED-->", generated.to_string()),
        ("<!--TABULA:RECEIPT-->", receipt),
        ("<!--TABULA:SECTION-COUNT-->", section_count.to_string()),
        ("<!--TABULA:CURRENT-COUNT-->", current_count.to_string()),
        (
            "<!--TABULA:SOURCE-COUNT-->",
            len(&report["sources"]).to_string(),
        ),
        ("<!--TABULA:REVIEWED-COUNT-->", reviewed_count.to_string()),
        ("<!--TABULA:TEST-COUNT-->", test_count.to_string()),
        ("<!--TABULA:FILES-->", files(root, &report, &stored)),
        (
            "<!--TABULA:GUIDE-->",
            guide(&report, &comparison, has_receipt),
        ),
        ("<!--TABULA:TESTS-->", tests(&comparison)),
        ("<!--TABULA:CHANGED-->", changed),
        ("<!--TABULA:DIAGNOSTICS-->", diagnostics(&report)),
    ];
    let mut html = include_str!("view.html").to_string();
    for (marker, value) in replacements {
        html = html.replace(marker, &value);
    }
    write_atomic(root, OUTPUT, html.as_bytes())?;
    Ok(
        json!({"status":"rendered","path":OUTPUT,"state":state,"sections":section_count,"sources":len(&report["sources"])}),
    )
}
