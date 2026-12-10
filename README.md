# MarkItDown Workspace (GPUI) v0.2.0 — implementation candidate

Native desktop document-to-Markdown converter and editor (Rust + GPUI), with a bundled Microsoft MarkItDown conversion worker for Windows and Linux release builds.

## End users (after building the release)

Extract `MarkItDown-Portable-x64.zip` completely and open `MarkItDown.exe`, or run `MarkItDown-Setup-x64.exe`. No installed Python, pip, Rust, or mandatory login. Keep the `runtime/converter/` folder next to the EXE. Local supported conversions are offline; optional media, online services and external tools are not guaranteed offline. On Linux, extract `MarkItDown-Linux-x64.tar.gz` and run `./MarkItDown` from the extracted directory. The Linux build targets Ubuntu 24.04 x86_64 and needs a compatible graphical desktop, system libraries and working Vulkan drivers. This repository archive is source code, not a compiled release.

## Workspace

1. Open or drag files into the window. Markdown files can open without the converter.
2. **Raw** is the default editor-first mode. **Split** shows raw Markdown and live formatted output; **Preview** shows only the rendered document. The editor is borderless, with line numbers, a Markdown highlighter, a Wrap toggle under More, document name and edit status. Search via Ctrl+F. The status bar shows line and word counts. Preview parsing is skipped in Raw mode.
3. **Format** conservatively normalizes line endings and outer blank lines; indentation, inner blank lines and hard breaks are preserved. Undo is on the editor bar. Redo, Wrap and Restore original are under More. Save all, Show in folder and Clear files are also in More.
4. **Rules** opens a centered popup, not a permanent sidebar. Enter Find / Replace, toggle rules, optionally use Advanced (whole word, match case, regex), choose Current file / All files, review changed snippets, and Apply. Save rules persists the rule list without editing documents. Closing without saving discards the draft rule settings. Import JSON replaces the draft list after validation; Save rules or Apply persists it. Export JSON writes the current draft to a user-selected file (including disabled rules and advanced options). Import/export does not apply rules or change documents. Import/export use an ordered JSON array; local storage also retains the auto-apply setting (legacy arrays are migrated on save).
5. Copy, Save as and Save all export the working Markdown. Original conversion is preserved in memory for Reset. Existing extracted image assets are copied on export. Clear asks twice if there are unsaved edits. Close-window protection is not yet implemented; save edits before closing.

Saved rules are global. Auto apply is enabled by default and runs once after each successful conversion or direct Markdown open (including retry). Toggle it in Rules and Save rules. Run rules in the toolbar executes saved rules on the current file. Apply rules executes the draft on the selected scope and saves it. The original Markdown is retained; Undo or Reset can restore it. Rules run sequentially on parsed prose spans; adjacent source-backed text events are merged, but matches cannot cross formatting markup. Links, inline/fenced code, images, bare URLs and HTML attributes are protected. Plain source-backed text inside valid HTML table cells is replaceable; HTML replacements are escaped. Literal replacement does not expand `$`; regex replacement supports capture groups. Preview is a count plus abbreviated first changed snippet (up to eight files), not a full diff. Rules are stored under `%APPDATA%/MarkItDown/rules.json` on Windows. Rule persistence is independent of document persistence. Markdown renderer uses GPUI Component for ordinary blocks and fixed-width native rows for GFM tables. Local images stay inside their cells; wide tables scroll horizontally. No custom HTML table preview. The two panes scroll independently.

## Developer build

Windows x64 build machine: Rust (see rust-toolchain.toml), Visual Studio C++ build tools/Windows SDK, Python 3.12 (with `py` launcher), and optional Inno Setup 6. Internet is required to download dependencies at build time, not to use the bundled app for supported offline documents.

```powershell
# Development with an external Python interpreter
py -3.12 -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r packaging/requirements.txt
$env:MARKITDOWN_PYTHON = (Resolve-Path .\.venv\Scripts\python.exe).Path
cargo run --release

# Build and package (with optional installer)
.\scripts\build-windows.ps1 -Installer
```

The build scripts freeze the worker with PyInstaller one-folder mode, run table unit tests and frozen-worker smoke tests, run Rust tests and stage the runtime. Smoke tests generate their own DOCX, HTML and text files in a temporary directory; no example files or user documents are needed.

Linux (Ubuntu 24.04 x86_64): install the system dependencies using `bash scripts/install-linux-deps.sh`, install Rust (rustup) and Python 3.12 with venv support, then run:

```bash
bash scripts/build-linux.sh
```

For local dependency audits, install `cargo-audit` (`cargo +stable install cargo-audit --version 0.22.2 --locked`) and pass `-SecurityCheck` on Windows or `--security-check` on Linux.

## GitHub Actions

`.github/workflows/ci.yml` runs on push, pull request, version tags and manual dispatch. Source security (Bandit and Gitleaks) gates the Windows and Linux matrix builds. Each platform scans the resolved Cargo.lock (RustSec) and installed Python environment (pip-audit) before packaging. Vulnerability findings that fail a scanner stop that build; inspect the Actions logs, update the affected dependencies and rerun. No vulnerabilities are silently ignored. Cargo audit informational warnings are not all fatal.

Download the successful job's artifacts under **Actions → Build and security → Artifacts**:

| Artifact | Contents |
| --- | --- |
| MarkItDown-Windows-x64 | Portable ZIP and Inno Setup installer |
| MarkItDown-Linux-x64 | Portable tar.gz |
| Cargo-lock-Windows / Cargo-lock-Linux | Lockfile after dependency resolution (diagnostic; may be unchanged if resolution failed) |

Version tags (`vMAJOR.MINOR.PATCH`) automatically publish a GitHub Release after both platform builds and all security checks succeed. The tag must match the version in `Cargo.toml`. Ordinary branch pushes and pull requests only produce CI artifacts. The release contains the Windows portable ZIP, Windows installer, Linux tar.gz and `SHA256SUMS.txt`. Release notes are generated by GitHub. Existing releases are not overwritten. Binaries are not code-signed.

After committing and pushing the intended source, create and push a new version tag (for the current version):

```bash
git tag -a v0.2.0 -m "MarkItDown v0.2.0"
git push origin v0.2.0
```

Download the published binaries from **Releases**, not Actions. The release job uses the repository's automatically issued `GITHUB_TOKEN` with job-scoped `contents: write` and `actions: read`; repository or organization policy must permit these permissions. No personal access token is required. If a release already exists, publication fails rather than replacing its files. The included Cargo.lock is a legacy resolution seed. The build scripts first run `scripts/resolve-rust-lock.py` to refresh known vulnerable/yanked versions using Cargo, then resolve remaining manifest changes with `cargo fetch`. The resulting lockfile is audited, and tests and compilation use `--locked`. Commit the resolved Cargo.lock from a successful CI build (available as a diagnostic artifact). Until then builds are not fully reproducible, and Python transitive dependencies are not locked. Dependabot proposes weekly Cargo, pip and GitHub Actions updates. See `SECURITY.md` for scope and limitations.

## Architecture

- `src/view.rs`: workspace, file state, editor, modal rule UI, preview and export.
- `src/rules.rs`: Markdown-aware replacement, conservative cleanup and rule persistence.
- `src/converter.rs`: long-lived worker via JSON lines; bundled executable takes priority over system Python. A broken bundled runtime does not silently fall back to external Python.
- `src/worker.py`: MarkItDown conversion, damaged Office recovery, image extraction.
- `src/table_converter.py`: intercept DOCX tables in Mammoth HTML before Markdown conversion; all DOCX tables become GFM; nested tables are separated and merged cells expanded into rectangular grids.
- `src/table_renderer.rs`: GFM table parser, native row preview and local image rendering.
- `packaging/`, `scripts/`, `.github/workflows/`: cross-platform distribution and CI tooling.

PDF images are listed under an Images section, not positioned in the exact original text location. Existing non-DOCX extraction paths are preserved. DOCX files containing tables use Mammoth HTML before MarkItDown HTML conversion; nested tables are exported separately with See Table references; merged cells retain content in the first cell and blank continuation cells; paragraphs in a cell are joined with a visible separator. No HTML tables are generated for DOCX. This is a structural conversion, not exact Word page/layout reproduction. Reconvert the original DOCX for previously flattened tables. Reconvert earlier HTML-table outputs from the original DOCX. Arbitrary HTML is not a supported general web renderer.

## Verification

```powershell
python tests/test_table_converter.py
cargo test
$env:MARKITDOWN_TEST_FILE = 'C:\path\to\document-with-images.docx'
cargo test -- --ignored
```

See `VALIDATION.md` for the manual release acceptance checklist and known limitations. This source candidate has not been compiled or run as a desktop application in the delivery environment; it is not a verified release.

[MIT](LICENSE)

### Frozen worker resources

Both platform build scripts explicitly collect Magika package resources (including model files) and ONNX Runtime native libraries. The smoke test compares bundled model assets against the build environment before starting the worker, and is repeated on the staged runtime. Audio conversion can still require FFmpeg; it is not bundled by this fix.

### Linux xattr compatibility and worker packaging

Use `bash scripts/build-linux.sh` rather than bare Cargo on Linux until the GPUI dependency chain is updated. The script audits the original registry lockfile, verifies the published xattr 0.2.3 archive checksum, then prepares a local copy using Linux/Android ENODATA. It compiles using a Cargo config patch and restores the original resolved registry lockfile at exit. No shared Cargo cache is edited, and libc is not downgraded. The original and patched lockfiles are audited when security checking is enabled. Upstream: https://github.com/zed-industries/zed/issues/67211.

Both platforms now use `scripts/package-worker.py`: initialize Magika and MarkItDown before freezing, explicitly copy the installed model and configuration files into the onedir runtime, verify SHA-256 and run the same worker smoke test. Magika remains constrained by the installed MarkItDown version; pip-audit still gates packaging. No model download takes place at runtime.
