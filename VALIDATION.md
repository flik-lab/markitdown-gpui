# Workspace v2 — single-phase release validation

## Implemented in source, pending native verification
- Preview / Split / Raw, per-document working state, editor with syntax highlighting and line numbers.
- Rules modal, add/remove/toggle rules, optional regex/case/whole-word, current/all converted files, before/after snippet, save/apply, JSON import/export.
- Copy/save use edited Markdown; original reset, undo/redo, edited indicator, clear guard.
- Standalone worker lookup, portable build script, optional installer, CI workflow.

## Test checklist on Windows
- [ ] Resolve dependencies and regenerate Cargo.lock, cargo test and cargo build --release.
- [ ] Launch in Windows 10/11 x64; open, drag/drop multiple files, and verify the UI in light/dark OS modes.
- [ ] Open a Markdown document with converter unavailable; edit across files without losing text.
- [ ] Check headings, paragraphs, emphasis, lists, table, fenced code and extracted images in preview.
- [ ] Change raw content; verify split preview, keyboard input, Ctrl+F, clipboard, undo/redo and reset.
- [ ] Open Rules; verify input focus, modal mouse/keyboard isolation, close without applying, add/remove, empty replacements, regex validation, count, snippets, applying to one or all files.
- [ ] Import a manually created or exported rules JSON, verify draft replacement, cancel/close without saving, export draft, reimport, test malformed JSON and regex, empty list and Unicode.
- [ ] Reopen app and verify saved rules; check Unicode, links, image paths and code remain intact.
- [ ] Verify Save as, Save all, asset export, and modified marker. Check output collisions (same stem) and overwrite behavior before releasing.
- [ ] Build portable/installer; open them on a clean VM with no Python/Rust/Internet. Test DOCX/PPTX/XLSX/PDF/HTML/CSV, including images and Unicode paths.
- [ ] Confirm packaged dependency licenses, size, antivirus behavior, installer and uninstaller.

## Known limitations / release gates
- The delivery environment has no Cargo/Rust or Windows GUI/PowerShell, and dependency downloads are blocked. Native compilation, GUI behavior, PyInstaller bundling and installer execution are unverified.
- Cargo.lock still reflects the original dependency set; regenerate via Cargo before a reproducible locked build.
- Rule preview is limited to the first changed snippet per file. No full diff or in-app named preset manager yet; persistent rule list and external JSON files act as simple reusable presets. JSON import/export Rust tests and native dialogs are unverified.
- Beautify is deliberately conservative, not a full table/list reformatter. Independent scroll panes; no synchronized scrolling. No crash recovery/autosave or unsaved-close guard yet. Clear protects modified content.
- Native table preview supports GFM tables only. Arbitrary HTML, exact Word layout, and remote images are not supported by this specialized renderer. Relative image export for directly imported .md files and newly inserted image links needs further validation/implementation; existing extracted conversion assets are preserved.
- No release binaries are included. Optional audio/video/online converters may need additional tools or connectivity. Third-party dependency license inventory is not yet generated.

## Rules execution update
- Global settings persist the auto-apply toggle; legacy rule arrays are accepted. Portable import/export remain JSON arrays.
- Auto-apply uses saved rules on direct Markdown open, successful conversion and retry, once per successful open; it does not run when selecting a file or editing.
- Run rules executes saved rules on the current document; popup Apply uses draft rules and scope. Per-document status and zero-match diagnostics are displayed.
- Explicit InputEvent::Change subscriptions refresh the rule preview; adjacent source text events are merged. A plain-text occurrence in heading, table and paragraph is covered by a regression test. Protected or formatted-across-node text can still be skipped.
- Removed unused save_to wrapper and updated its integration test.
- Windows manual regression: create a temporary Markdown file with four plain-text occurrences of `Document ID` and open it; create Document ID -> Record ID; expect four replacements; save; open a different copy of the temporary file; expect four automatic replacements; restart and reopen; disable auto apply and save; open another copy; verify Run rules works; Undo restores original. Test current/all scope and imported draft vs saved rules.
- Native Rust build, unit tests and GUI execution are still unverified in this environment. The exact document from the screenshot was not provided.

## Previous editor-first and table update (HTML strategy superseded below)
- Raw is now the default; mode selection persists during the session. Borderless code editor, active filename, modified state, line/word count, native search and optional word wrap. Preview parsing is skipped when hidden.
- GFM table blocks are intercepted before the old image-line fallback. HTML tables parse as a constrained XML-compatible subset. Native grid cells use row/column placement including spans; nested tables scroll horizontally in their own cells.
- DOCX files containing tables take the Mammoth HTML path. Simple rectangular tables become GFM (literal pipes escaped); nested, merged or multiline cells become HTML, with relative image assets preserved. Other document types continue through the original worker. Existing corrupted Markdown needs reconversion from source.
- Rules replace source-backed prose inside HTML table cells while protecting attributes, code and links. Matches that cross formatting or encoded entities remain skipped.
- Six Python table-interception tests passed locally (simple image/pipe, nested/merged, safety/multiparagraph, detection, multiple/missing markers, lost image). Python syntax checked. These tests use synthetic HTML, not a full Mammoth/MarkItDown DOCX conversion.
- Added a DOCX regression fixture and expanded the frozen-worker smoke test to check image tables, nested tables and image asset files. Added Rust regression tests for table parsing/placement and rule protection. They have not been executed here.
- No Cargo/Rust, Mammoth or MarkItDown in this environment; cannot verify native compilation, full DOCX integration, GUI/grid sizing, or standalone build. Original user DOCX was not provided.
- Historical HTML-table validation is superseded by the Markdown-only strategy below. Toggle Wrap and Split; test Ctrl+F and edit. Apply Document ID -> Record ID, confirm nested prose changes, then Save as and check image paths.

## Markdown-only tables and compact UI (0.2.0)
- DOCX tables always use rectangular GFM Markdown. Nested tables become separate GFM tables referenced from their parent cells. Row/column spans are expanded; continuation cells are blank, and multiline cell paragraphs are joined. Exact original merged-cell geometry is intentionally not retained.
- Removed native HTML table rendering and the grid/flex-token layout. GFM cells use explicit bounded content-aware widths, non-shrinking columns, and contiguous text blocks. Wide tables scroll horizontally; image cells use bounded thumbnails. Mixed inline formatting within one text block is simplified in preview, not in raw Markdown.
- Combined filename and mode controls into one editor header; shortened popup copy and status; moved secondary actions into More. Raw is still default. Import/export, saved rules, auto-apply and Run rules retained.
- Seven Python table-conversion tests passed locally, including nested tables, merged cells, multiple paragraphs, images, escaped pipes and deep nesting. Python syntax checks passed. Frozen-worker smoke test and Rust unit tests updated but not executed here.
- Reconvert a locally prepared complex DOCX (or generate one temporarily with `make_table_docx` in `tests/smoke_worker.py`); expect no HTML table markup, intact image links, separate nested tables, and readable ID and description columns in Preview and Split. Check More actions and Rules popup. Native GPUI layout and packaging still unverified (Cargo, Mammoth and MarkItDown unavailable locally).

## Cross-platform build and security update
- Removed the examples directory. Smoke tests generate all fixtures in temporary storage, including a complex DOCX with a PNG, nested table and merged cells.
- Added Windows/Linux x64 matrix workflow, Linux build/dependency scripts, per-platform RustSec and pip-audit checks, Bandit and Gitleaks checks, and weekly Dependabot updates.
- Switched image deduplication to SHA-256 and DOCX XML detection to defusedxml. Added an XML entity rejection regression test.
- Python table unit tests, shell syntax, generated fixture structure, YAML parsing and Python syntax can be checked locally; native builds, full frozen-worker tests, security scans, signing and clean-machine GUI tests remain unverified here.
- Linux target is Ubuntu 24.04 x64, not a universal Linux binary. Confirm shared libraries, Vulkan, graphical environment and launch on a clean VM.
- Resolve and commit Cargo.lock before treating the build as reproducible. Python transitive packages are not locked.

## CI dependency remediation (v0.2.0)

- Based on the Windows and Linux workflow failure logs: cargo audit detected three serde_json advisories and one url advisory. Python dependency audit passed.
- Raised manifest security floors for serde_json and url. Allowed Cargo to select non-yanked serde releases without assuming an unverified version. Added targeted legacy lock migration before audit on both platforms.
- Updated SHA-pinned checkout, setup-python and upload-artifact to versions verified to use Node.js 24. All security checks and build gates remain active.
- The shipped Cargo.lock is the existing seed, not a verified new resolution. Cargo and registry access are unavailable in the editing environment; actual lock resolution, Rust tests, cargo audit, and Windows/Linux builds must be verified in CI.
- Local validation: Python table tests (8 passing), simulated lock migration checks, TOML and workflow parsing, Python and Bash syntax and ZIP integrity.

## Frozen worker packaging fix (0.2.0)

- Addressed CI worker startup error `MagikaError: model dir not found` by adding `--collect-all magika` and `--collect-binaries onnxruntime` on both platforms.
- Added installed-versus-bundled Magika model asset checks to the existing smoke test, before worker initialization and after staging. No hardcoded model version.
- Local checks: eight table unit tests, synthetic model asset check (complete, missing and truncated), Python compilation, Bash syntax, archive integrity.
- Not run locally: PyInstaller build, actual frozen-worker startup, Rust compilation or CI security audit. FFmpeg is not bundled; audio support remains conditional.

## Cross-platform build blocker remediation

- Linux: verified registry xattr 0.2.3 archive and narrow ENODATA compatibility patch applied in a local build directory. Audit the original registry lock and the patched lock, compile the patched lock, restore the registry lock on exit. No shared cache mutation or libc downgrade.
- Windows and Linux: shared packaging script, Magika startup preflight, explicit data staging and SHA-256 verification, frozen worker smoke test and staged worker smoke test. No security bypass.
- Native Cargo, PyInstaller, actual Magika initialization and CI are not available in the delivery environment. Only local Python/shell/config checks and synthetic regression tests are possible.

## Automatic GitHub Releases
- Added a tag-only release job gated on source security and successful Windows/Linux matrix builds. Validates the tag against Cargo.toml, downloads artifacts from the same run, checks all three binaries are present and nonempty, emits SHA256SUMS.txt and publishes using GitHub CLI. Existing releases are not overwritten.
- Workflow YAML and embedded Bash syntax validated locally. Actual CI, token permissions, release publication and native builds remain unverified.
