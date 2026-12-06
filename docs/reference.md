# Tabula reference

A small, offline native Rust tool for portable repository context. `tabula` keeps human
explanations in `.tabula/ENTRY.md` and derived evidence in `.tabula/state.json`.
Cards work in any editor or agent without NixOS, a service or a database.

```sh
tabula init /path/to/repo --purpose 'Explain what this repository owns.'
# Edit ENTRY.md to explain components, flow, interfaces and limits.
tabula doctor /path/to/repo --json
tabula update /path/to/repo
tabula check /path/to/repo --json
# After reviewing an explanation against source, copy its ID from check:
tabula update /path/to/repo --review entry/2-source-entrypoints-1
```

`init` never replaces an existing card. `update` atomically replaces the
receipt and preserves explanations. Both also refresh the derived HTML view
and maintain the project's ignore rules and optional Just shortcut as described
below. A plain update records byte freshness, not
review or test success. `--review SECTION...` explicitly acknowledges those
sections against their exact content, ancestor headings, resolved links and
source hashes. The receipt also records the card hash at acknowledgement time.
An acknowledgement is the caller's assertion, not proof of architectural truth.
Unchanged sections retain acknowledgements across updates, including edits to
unrelated prose. Changed evidence invalidates an acknowledgement; updating alone
leaves that section unreviewed. Byte equality does not prove correctness.

`check` keeps the top-level `changed` file list and reports `sections` and
`affected_sections`. Section identity is `CARD-ID/LEVEL-heading-slug-OCCURRENCE`:
heading text is case-folded, runs of punctuation become hyphens, and the count
is per level/slug within the card. Duplicate headings have distinct counts.
Renames remove the old identity and introduce an unreviewed one. Inserting or
reordering duplicate headings can change their identities. Ancestor heading
changes invalidate descendant acknowledgements. Line numbers are diagnostic
locations, not identity or freshness inputs. Removed links affect their previous
sections, even when another section still cites the same source.

Receipts are version 3. Version-1 single-card receipts and version-2 section
receipts remain readable by `check`, `doctor` and `context`; v1 has no review
state. `update --upgrade` explicitly migrates an older receipt without changing
prose or inventing acknowledgements. Compatible v2 acknowledgements survive.
Unknown receipt versions and malformed receipts are rejected; failed updates retain the previous
receipt. A legacy receipt has no historical section mapping, so a changed legacy
card conservatively marks all its current sections affected.

`doctor` is read-only and works even with a broken receipt. It reports actual
card bytes, limits, remaining/exceeded bytes, evidence count, navigation-only
links and diagnostics with card paths and line numbers. It uses file metadata
for oversized cards without reading their contents. Diagnostics distinguish
missing, oversized, unsafe, malformed and unreadable inputs without echoing
source contents or parser exceptions. `check` and `doctor` use exit 2 for invalid
input; `check` uses 1 for stale bytes and 0 for current bytes. Unreviewed sections
do not change the byte-freshness exit code.

## HTML board and local review

```sh
tabula view /path/to/repo
tabula view /path/to/repo --open
# From the project root, when a Justfile exists:
just tabula-view
```

Without `--review`, `view` writes `.tabula/index.html` as a self-contained, offline board. It explains
in plain words what each file in `.tabula` does, renders every registered card
with section notes on cited source paths, byte freshness and review assertions,
and lists changed paths, test evidence and diagnostics. The view uses the same
bounded Rust inspection and receipt comparison as the other commands. It does not
fetch links, execute project code, change a receipt or acknowledge a review.
Card Markdown is rendered with the bounded dialect below; raw HTML is escaped
rather than interpreted. Local links are rebased onto the page, http, https and
mailto links stay absolute, and other schemes and same-document anchors render
as plain text. Links are followed only when clicked. Search and status filters
work locally; the guide and evidence are readable without JavaScript. The
review selector on the offline board only builds a CLI command.

Start interactive review with `tabula view /path/to/repo --review --open`.
Without `--open`, open the printed URL yourself. The foreground session ends
on Ctrl+C and does not support `--json`. It binds only to `127.0.0.1` with a
random session URL; do not share that URL. It serves the board, not the
checkout, so linked paths are shown for opening in an editor rather than
served as HTTP files. Opening or reading the board does not update the receipt.

After comparing the explanations with their linked files, mark the sections
as reviewed and confirm the selection. The button uses the same update logic
as `tabula update . --review ID …`: it refreshes the entire baseline and
records review only for the selected IDs, preserving still-valid previous
reviews. If the guide, cited files or receipt changed since the board was
rendered, reload it and review the current text before retrying. Byte freshness
does not certify correctness or a passing test.

The file can be opened directly with `file://`; no server, build step, external
font or network request is needed. The generation time identifies a snapshot,
not live filesystem monitoring. Rerun `view` after changes. A missing receipt is
shown as unrecorded; malformed receipts and broken sources have visible
diagnostics. Successful HTML generation exits 0, including when the view shows
stale bytes or diagnostics. Use `check` for freshness exit codes. `--json`
reports `status: rendered`, the relative `path` and the displayed `state`.
Unsafe or unwritable output paths fail with exit 2.

In offline mode, only `--open` requests the fixed operating-system browser launcher (xdg-open on
Linux, open on macOS, rundll32 on Windows), with the generated path passed as an
argument without a shell. A missing or failing launcher leaves the generated
HTML available and reports `browser: unavailable` with a manual-opening hint.
It does not certify that a browser window displayed the file.

`init`, `update` and `view` preserve existing `.gitignore` content and append
exact root-relative rules for `/.tabula/state.json` and `/.tabula/index.html`.
The rules are idempotent and take precedence over earlier negations. A preexisting
Justfile (`Justfile`, `justfile` or `.justfile`) gets a `tabula-view` recipe
running `tabula view . --open`; an existing recipe or alias with that name is
preserved. Tabula does not create a Justfile when none exists. UTF-8 text is
bounded to 1 MiB per integration file; symlinks and nonregular destinations are
refused before integration writes. Integration files are written separately;
an I/O failure can leave an earlier ignore or recipe addition in place.

Commit the guide, ignore rules and shortcut. Generated receipts and HTML stay
local. Ignore rules do not untrack files already in Git; if necessary, explicitly
remove generated files from the index while keeping their local copies.

## Markdown evidence contract

Use Markdown links relative to the containing card, for example
`[parser](../src/parser.rs#L10)`. Supported evidence syntax includes inline links,
full/collapsed/shortcut references, angle destinations, percent-encoded spaces,
fragments, escaped punctuation, balanced destination parentheses and optional
single-quoted, double-quoted or parenthesized titles. Reference labels are
case-insensitive with whitespace normalized; definitions use one physical line.
HTML character entities in destinations are decoded. ATX and single-line setext
headings identify sections. Ordinary flat, single-line list items work.

Fenced code, indented code and paired inline code spans are examples, not
evidence. External URLs, autolinks, same-document anchors and directory links
are navigation only; they are never fetched. Cite files for freshness evidence.
Every card needs source-file evidence. Undefined references, duplicate reference
definitions, nested links/lists, indented paragraph continuations, images, HTML
and blockquote/container blocks produce actionable diagnostics; move such
examples into code fences or use ordinary Markdown links.
Escape literal brackets in prose. This deliberately bounded dialect is not a
full CommonMark implementation. It has no third-party parser dependency.

Cards should explain purpose, ownership, data flow, interfaces, checks and
important limits in their own words, linking details on demand. They are durable
architecture explanations, not a task journal or a full source inventory. No
special instruction precedence is attached to a card.

## Registered topic cards

Keep `.tabula/ENTRY.md` as the default orientation and register optional detail
cards in `.tabula/cards.json`. This is the only registration inventory:

```json
{"version":1,"cards":[
  {"id":"research","path":"research.md"},
  {"id":"desktop","path":"topics/desktop.md"}
]}
```

IDs use lowercase letters, digits and hyphens (start with a letter, at most 32
characters); `entry` is reserved. Paths are normalized `.md` paths relative to
`.tabula`. Link to registered cards using ordinary relative Markdown links.
Links to cards are navigation, not source evidence. Each card needs at least one
source-file link. Unregistered files are never discovered or read. Unregistered
card links, missing cards, duplicate IDs/paths, cycles and excessive depth are
errors. All registered cards are checked, including those not linked from ENTRY.
Keep topic links directed; a topic back-link to ENTRY creates a cycle if ENTRY
links to that topic. Directory links remain navigation, not registration.

Each card has its own sections, source dependencies and acknowledgements. The
receipt records registry freshness, but never becomes a second registration
inventory: traversal always uses cards.json. Removing a card reports its previous
sections as removed. Old single-card repositories need no registry. `doctor` and
`check` report all cards' budgets, evidence coverage and affected sections.

## Task-focused context

```sh
tabula context /path/to/repo --files src/research.rs --max-bytes 6000 --json
```

Paths are repository-relative exact source dependencies, not globs or substring
queries. Selection is deterministic: matching sections come first, then the
first section of ENTRY and of matching topic cards supplies orientation, then
related topic links. Card order is ENTRY first, then topic ID; section order is
source order. Multiple matching paths do not duplicate a section. Unrelated topic
explanations are excluded. Unknown paths, no matches, omitted sections and
topic links omitted by the byte budget are explicit. Oversized candidates are skipped whole so
later, smaller candidates can still fit. No prose is generated or rewritten.

The complete stdout, including its final newline, headings, provenance and JSON
structure, fits `--max-bytes` **UTF-8 bytes**. It never cuts a section midway or
emits broken JSON. If minimal metadata cannot fit, it exits 2 with empty stdout
and a short stderr diagnostic. This also holds for invalid input and tiny or
nonpositive budgets. JSON includes original section text, resolved link targets,
card location/hash, section fingerprint, exact source hashes, freshness and review
state. Resolved targets remain relative to the original card; they preserve the
evidence when a reference definition lives in an omitted section. Human output
contains the same provenance. A stale section is labelled stale; an invalidated
review is never presented as acknowledged. Context exits 0 for usable results,
including explicitly labelled stale content or no matches, and 2 for invalid
inputs. Use `check` for the independent byte-freshness exit contract.

## Explicit test evidence

Test evidence is a third state, independent of byte freshness and review. Tabula
never runs a check or infers success from logs, installed packages or timestamps.
A caller can request a bounded template for an exact cited-source snapshot:

```sh
tabula test-snapshot /path/to/repo --files src/research.rs --json
# The caller runs its check separately against those exact bytes, then supplies:
tabula import-test /path/to/repo --json < /path/to/runtime/check-result.json
```

The stdin import contract has exactly these fields:

```json
{"version":1,"check_id":"research-unit","outcome":"pass","provenance":"caller",
 "sources":{"src/research.rs":"64 lowercase hexadecimal SHA-256 characters"}}
```

Replace the illustrative hash with the template's actual hash. The template
starts with outcome `unknown` and provenance `untrusted`. A caller must supply the
check identity (1–80 letters/digits or `._:/-`, beginning with a letter/digit),
outcome (`pass`, `fail`, `unknown`), provenance (`caller`, `untrusted`) and a
nonempty map of exact tested source hashes. The caller is responsible for listing
**all** check inputs and ensuring the check actually ran against those bytes.
Only cited source paths are accepted at import. Metadata remains a caller
assertion, never cryptographic proof of execution; `caller` is not authenticated.
Raw logs, timestamps, arbitrary extra fields and malformed provenance are rejected.
Keep input metadata and raw run data outside source and the Nix store.

Results are stored in state.json, keyed by check identity; importing that identity
again replaces its previous result. Importing never refreshes the architecture
snapshot or acknowledges review. `check`, `doctor` and relevant context expose
outcome, provenance and applicability separately. Changed, missing or no-longer-
cited inputs make applicability stale. Plain update preserves the record and
cannot make it applicable again to different bytes. Failed and untrusted results
remain visible; absent relevant evidence reports `missing`. Byte-freshness exit
codes do not turn into a test runner's exit codes.

## Boundaries and development

All work is bounded; these are byte/file limits, not model-token estimates:

| Resource | Limit |
| --- | ---: |
| ENTRY or one topic card | 10,000 UTF-8 bytes |
| All cards together | 80,000 bytes |
| Cards, including ENTRY | 16 |
| Card path depth below .tabula / linked-card chain | 4 components / 4 cards |
| Sections per card | 256 |
| Unique source files across all cards | 64 |
| One source read | 2 MiB |
| cards.json / one stdin test import | 8,000 / 16,000 bytes |
| Retained test identities / state.json | 16 / 512,000 bytes |
| Context request | 64 paths, 8,000 UTF-8 bytes of path names |

Shared source dependencies are read once per inspection. Registry graph edges
are deduplicated and depths memoized. Limits are independent: a receipt can reach
its own budget before every card reaches its individual maximum. Failed writes
leave the previous receipt intact. Symlinks, special files, repository escapes,
credentials, runtime paths and control characters in paths/cards are rejected.
Never put secrets in cards or cited source. These checks protect ordinary local
use; this operator-owned process is not an isolation boundary against concurrent
hostile filesystem mutation. There is no filesystem-wide atomic snapshot: the
caller must avoid concurrent edits during acknowledgement or test capture.

No command executes project code, evaluates Nix, starts models, follows remote
links or discovers files recursively. Cargo builds the Rust library and CLI.
Nix optionally exposes `default` and `tabula` packages on Linux and macOS for
x86-64 and ARM64. Windows x86-64 uses native MSVC release binaries.

The source map and direct formatting, Clippy and Cargo test commands are in
[CONTRIBUTING.md](../CONTRIBUTING.md). Distribution details and native platform
checks are in [packaging](packaging.md) and [verification](verification.md).
Python is not required to build, test, package or run Tabula.
