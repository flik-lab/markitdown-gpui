"""Migrate the legacy Cargo.lock without suppressing RustSec findings.

Use Cargo to resolve packages and checksums. Once the known bad versions are
absent, subsequent builds keep the existing lock unless Cargo.toml changes.
"""
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOCK = ROOT / "Cargo.lock"
YANKED = {
    "serde": {"1.0.229"},
    "serde_core": {"1.0.229"},
    "serde_derive": {"1.0.229"},
    "pin-project-lite": {"0.2.17"},
}
MINIMUM = {"serde_json": (1, 0, 157), "url": (2, 5, 9)}


def needs_update(package):
    name, version = package["name"], package["version"]
    if version in YANKED.get(name, ()):
        return True
    if name not in MINIMUM:
        return False
    parts = tuple(int(part) for part in version.split("-", 1)[0].split("+", 1)[0].split("."))
    return parts < MINIMUM[name] or (parts == MINIMUM[name] and "-" in version)


def stale_packages():
    with LOCK.open("rb") as stream:
        packages = tomllib.load(stream).get("package", [])
    return sorted({f'{p["name"]}@{p["version"]}' for p in packages if needs_update(p)})


def main():
    if not LOCK.exists():
        subprocess.run(["cargo", "generate-lockfile"], cwd=ROOT, check=True)
    stale = stale_packages()
    if not stale:
        print("No known legacy Rust dependency versions to migrate.", flush=True)
        return
    print("Updating legacy Rust dependencies: " + ", ".join(stale), flush=True)
    command = ["cargo", "update"]
    for package in stale:
        command.extend(["-p", package])
    subprocess.run(command, cwd=ROOT, check=True)
    remaining = stale_packages()
    if remaining:
        raise SystemExit("Unsafe/yanked legacy versions still resolved: " + ", ".join(remaining))


if __name__ == "__main__":
    main()
