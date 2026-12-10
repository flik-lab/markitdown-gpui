# Security checks

GitHub Actions gates build artifacts on:

- **Gitleaks**: committed secrets in Git history; findings are redacted in logs.
- **Bandit**: medium/high severity Python source findings in `src/`.
- **cargo audit**: known RustSec vulnerabilities in the resolved Cargo.lock. Informational warnings remain visible.
- **pip-audit**: known vulnerabilities in each platform's installed conversion/build dependencies, including transitive packages. Security tools live in a separate environment and are not bundled.

All checks are required in CI, with no automatic advisory suppressions. A failed scan or unavailable advisory service stops the affected build. Fix or explicitly review the finding before releasing. The workflow uses read-only repository permissions and disables checkout credential persistence; actions are pinned to commit SHAs. Dependabot checks Cargo, pip and actions weekly.

DOCX table detection uses defusedxml to reject entity expansion; SHA-256 is used for image deduplication. These changes are not a complete sandbox for untrusted documents. Scanners do not prove absence of vulnerabilities, and they do not cover all Rust logic, native/OS libraries, embedded non-Python binaries, archive resource exhaustion or runtime behavior. Releases are not signed. Python transitive dependency locking and a complete SBOM are not implemented.

Report suspected vulnerabilities privately to the repository maintainer; do not include sensitive documents or credentials in public issues or CI logs.

## Dependency remediation (v0.2.0)

RustSec findings RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659 and RUSTSEC-2026-0592 are addressed by minimum manifest versions of serde_json 1.0.157 and url 2.5.9. The build scripts migrate known yanked serde-family and pin-project-lite entries using Cargo before audit. The resolver fails if known bad entries remain; no advisories are ignored. The included legacy lockfile still needs an actual Cargo resolution.
