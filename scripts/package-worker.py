"""Build the onedir worker and explicitly stage Magika runtime data on both OSes."""
import hashlib
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent


def package_dir(name):
    spec = importlib.util.find_spec(name)
    if spec is None or not spec.submodule_search_locations:
        raise RuntimeError(f"Missing build dependency: {name}")
    return Path(next(iter(spec.submodule_search_locations))).resolve()


def asset_files(source):
    return sorted(p for p in source.rglob('*') if p.is_file()
                  and '__pycache__' not in p.parts and p.suffix not in {'.pyc', '.pyo'})


def stage_assets(source, destination):
    """Copy actual installed data, not PyInstaller's inferred data list."""
    files = asset_files(source)
    if not files:
        raise RuntimeError(f'No runtime assets found in {source}')
    for item in files:
        target = destination / item.relative_to(source)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(item, target)
        if hashlib.sha256(item.read_bytes()).digest() != hashlib.sha256(target.read_bytes()).digest():
            raise RuntimeError(f'Bundled data checksum mismatch: {target}')
    print(f'Staged and verified {len(files)} files: {destination}', flush=True)


def main():
    from magika import Magika
    from markitdown import MarkItDown
    from importlib.metadata import version

    # The installed version must itself initialize before we spend time freezing it.
    magika = Magika()
    get_model = getattr(magika, "get_model_name", None) or magika.get_model_version
    model = get_model()
    magika.identify_bytes(b'Local document conversion check. ' * 16)
    MarkItDown(enable_plugins=False)
    source = package_dir('magika')
    model_dir = source / 'models' / model
    if not model_dir.is_dir() or not asset_files(model_dir):
        raise RuntimeError(f'Installed Magika {version("magika")} has no usable model data at {model_dir}')
    print(f'Worker preflight: Magika {version("magika")}, model {model}', flush=True)
    build = ROOT / 'build'
    dist = build / 'worker-dist'
    command = [sys.executable, '-m', 'PyInstaller', '--noconfirm', '--clean', '--onedir', '--console',
               '--name', 'markitdown-worker', '--distpath', str(dist), '--workpath', str(build / 'worker-work'),
               '--specpath', str(build)]
    for name in ('markitdown', 'pdfminer', 'mammoth', 'markdownify', 'magika'):
        command += ['--collect-all', name]
    command += ['--collect-binaries', 'onnxruntime', '--recursive-copy-metadata', 'markitdown',
                '--copy-metadata', 'magika', str(ROOT / 'src' / 'worker.py')]
    subprocess.run(command, cwd=ROOT, check=True)
    folder = dist / 'markitdown-worker'
    destination = folder / '_internal' / 'magika'
    stage_assets(source / 'models', destination / 'models')
    if (source / 'config').is_dir():
        stage_assets(source / 'config', destination / 'config')
    if not (destination / 'models' / model).is_dir():
        raise RuntimeError(f'Bundled Magika model directory missing: {model}')
    executable = folder / ('markitdown-worker.exe' if os.name == 'nt' else 'markitdown-worker')
    subprocess.run([sys.executable, str(ROOT / 'tests' / 'smoke_worker.py'), str(executable)], cwd=ROOT, check=True)


if __name__ == '__main__':
    main()
