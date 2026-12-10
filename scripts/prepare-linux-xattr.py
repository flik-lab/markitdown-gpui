"""Generate a narrow local patch of the audited crates.io xattr 0.2.3 archive.

GPUI 0.2.2 -> zed-async-tar 0.5.0-zed -> xattr 0.2.3. Linux libc
removed its deprecated ENOATTR alias; ENODATA is the native equivalent.
Never edit Cargo's shared registry cache or lower the libc security baseline.
"""
import hashlib
import os
from pathlib import Path
import shutil
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parent.parent
VERSION = '0.2.3'
CHECKSUM = '6d1526bbe5aaeb5eb06885f4d987bcdfa5e23187055de9b83fe00156a821fabc'
ORIGINAL = 'pub const ENOATTR: ::libc::c_int = ::libc::ENOATTR;'
PATCHED = '''pub const ENOATTR: ::libc::c_int = {
                #[cfg(any(target_os = "linux", target_os = "android"))]
                { ::libc::ENODATA }
                #[cfg(not(any(target_os = "linux", target_os = "android")))]
                { ::libc::ENOATTR }
            };'''


def patch_source(path):
    source = path.read_text(encoding='utf-8')
    if source.count(ORIGINAL) != 1:
        raise RuntimeError('Unexpected xattr source; review the compatibility patch.')
    path.write_text(source.replace(ORIGINAL, PATCHED, 1), encoding='utf-8')


def main():
    lock = tomllib.loads((ROOT / 'Cargo.lock').read_text(encoding='utf-8'))
    matches = [p for p in lock['package'] if p['name'] == 'xattr' and p['version'] == VERSION]
    if len(matches) != 1 or matches[0].get('checksum') != CHECKSUM:
        raise RuntimeError('Expected the audited crates.io xattr 0.2.3 lock entry. Review upstream changes.')
    cargo_home = Path(os.environ.get('CARGO_HOME') or Path.home() / '.cargo')
    archives = sorted((cargo_home / 'registry' / 'cache').glob(f'*/xattr-{VERSION}.crate'))
    archive = next((a for a in archives if hashlib.sha256(a.read_bytes()).hexdigest() == CHECKSUM), None)
    if archive is None:
        raise RuntimeError('Verified xattr archive not found; run cargo fetch first.')
    base = ROOT / 'build' / 'xattr-compat'
    if base.exists():
        shutil.rmtree(base)
    base.mkdir(parents=True)
    with tarfile.open(archive, 'r:gz') as tar:
        tar.extractall(base, filter='data')
    crate = base / f'xattr-{VERSION}'
    manifest = tomllib.loads((crate / 'Cargo.toml').read_text(encoding='utf-8'))
    if manifest['package']['name'] != 'xattr' or manifest['package']['version'] != VERSION:
        raise RuntimeError('Unexpected xattr archive manifest')
    patch_source(crate / 'src' / 'sys' / 'mod.rs')
    print(f'Prepared verified xattr {VERSION} compatibility patch: {crate}', flush=True)


if __name__ == '__main__':
    main()
