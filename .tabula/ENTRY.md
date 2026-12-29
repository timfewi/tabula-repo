# Tabula

Tabula creates and checks portable repository guides. Start with the
[README](../README.md), [reference](../docs/reference.md) and
[contributor guide](../CONTRIBUTING.md).

## Guide engine

The [CLI](../src/cli.rs) dispatches eight explicit commands to the Rust library.
After a successful `init`, its text output suggests how to link the guide from
agent instructions without editing those files or changing the JSON output.
[Operations](../src/operations.rs) keep freshness, review and caller-supplied test
assertions separate. Initialization links `.githooks/checks/config.json` without
running its checks. The [card reader](../src/cards.rs) resolves registered cards
using the bounded [Markdown parser](../src/markdown.rs).
[Receipts](../src/receipts.rs) retain versions 1–3 and explicit migration.
[Context selection](../src/context.rs) preserves whole sections within byte budgets.
[Storage](../src/storage.rs) bounds reads and refuses unsafe evidence paths.

## Human overview

The [HTML renderer](../src/view.rs) uses the same card inspection and receipt
comparison to show section freshness, review assertions and test evidence on
a [chalkboard](../src/view.html). [Prose rendering](../src/prose.rs) reuses the
parser's link and code rules and escapes raw HTML. The offline snapshot never
updates the receipt. An opt-in [loopback session](../src/review_server.rs) lets
people confirm selected sections using the normal update path; the shared
baseline is refreshed only after confirmation and the displayed evidence must
still match. The [project integration](../src/project.rs) validates output paths
and skips shared ignore edits for private guides. It never writes Justfiles.
[CLI tests](../tests/view_cli.rs) verify that updates refresh local receipts and
HTML while preserving project files. Initialization and updates refresh
the page automatically; viewing after source changes leaves stale evidence
visible until an explicit update.

## Distribution and verification

[Cargo](../Cargo.toml) builds a native binary without an interpreter.
The [Nix flake](../flake.nix) uses one public pinned input. The
[Node/Bun launcher](../bin/tabula.mjs) starts an exact-version platform package;
[packaging](../packaging/build.mjs) takes an already-built native binary.
[Shell](../install.sh) and [PowerShell](../install.ps1) installers verify local
archives and refuse overwrites. The [replay tests](../tests/reference.rs) compare
frozen behavior and use POSIX `mkfifo` for named-pipe fixtures; the
[checkout rule](../.gitattributes) preserves embedded help bytes on Windows.
Automatic [CI](../.github/workflows/check.yml) runs only Ubuntu x86-64/ARM64,
using Bun for JavaScript adapters and Node.js for npm compatibility.
macOS and Windows remain manual build targets. [Verification](../docs/verification.md)
distinguishes local results from hosted results and unexecuted publication checks.
