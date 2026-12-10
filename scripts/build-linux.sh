#!/usr/bin/env bash
# Ubuntu 24.04 x86_64, Python 3.12, Rust and GPUI system dependencies.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
security=false
if [[ ${1:-} == --security-check ]]; then security=true; shift; fi
if [[ $# -ne 0 ]]; then echo 'Usage: scripts/build-linux.sh [--security-check]' >&2; exit 2; fi
[[ $(uname -m) == x86_64 ]] || { echo 'This package targets Linux x86_64.' >&2; exit 1; }
ROOT=$(pwd)
BUILD="$ROOT/build"
VENV="$BUILD/venv"
PYTHON="$VENV/bin/python"
mkdir -p "$BUILD"
if [[ ! -x "$PYTHON" ]]; then "${PYTHON_BIN:-python3.12}" -m venv "$VENV"; fi
"$PYTHON" -m pip install --upgrade pip
"$PYTHON" -m pip install -r packaging/requirements.txt
"$PYTHON" -m pip check
"$PYTHON" tests/test_table_converter.py
"$PYTHON" scripts/resolve-rust-lock.py
cargo fetch --target x86_64-unknown-linux-gnu
if $security; then
    AUDIT_PYTHON="$BUILD/security-venv/bin/python"
    if [[ ! -x "$AUDIT_PYTHON" ]]; then "$PYTHON" -m venv "$BUILD/security-venv"; fi
    "$AUDIT_PYTHON" -m pip install -r packaging/security-requirements.txt
    site_packages=$("$PYTHON" -c 'import sysconfig; print(sysconfig.get_path("purelib"))')
    "$AUDIT_PYTHON" -m pip_audit --strict --path "$site_packages"
    cargo audit --file Cargo.lock
fi
"$PYTHON" -m PyInstaller --noconfirm --clean --onedir --console \
    --name markitdown-worker --distpath "$BUILD/worker-dist" \
    --workpath "$BUILD/worker-work" --specpath "$BUILD" \
    --collect-all markitdown --collect-all pdfminer --collect-all mammoth \
    --collect-all markdownify --collect-all magika --collect-binaries onnxruntime \
    --recursive-copy-metadata markitdown src/worker.py
"$PYTHON" tests/smoke_worker.py "$BUILD/worker-dist/markitdown-worker/markitdown-worker"
cargo test --release --locked
cargo build --release --locked
DIST="$ROOT/dist"
STAGE="$DIST/MarkItDown-Linux-x64"
rm -rf -- "$STAGE"
mkdir -p "$STAGE/runtime"
install -m 755 target/release/markitdown-gpui "$STAGE/MarkItDown"
cp -a "$BUILD/worker-dist/markitdown-worker" "$STAGE/runtime/converter"
cp LICENSE "$STAGE/"
cp packaging/PORTABLE-LINUX.txt "$STAGE/PORTABLE.txt"
"$PYTHON" tests/smoke_worker.py "$STAGE/runtime/converter/markitdown-worker"
# tar preserves executable permissions and symbolic links in PyInstaller's runtime.
tar -C "$DIST" -czf "$DIST/MarkItDown-Linux-x64.tar.gz" MarkItDown-Linux-x64
printf 'Release output: %s\n' "$DIST/MarkItDown-Linux-x64.tar.gz"
