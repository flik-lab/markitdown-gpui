"""Offline tests for the packaging helpers; no generated document examples."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / 'scripts' / (name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


package = load('package-worker')
xattr = load('prepare-linux-xattr')


class BuildHelpers(unittest.TestCase):
    def test_model_files_staged_recursively(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            source = root / 'source'
            model = source / 'standard_v3_3'
            model.mkdir(parents=True)
            (model / 'model.onnx').write_bytes(b'fake model for test')
            (model / 'config.json').write_text('{}')
            destination = root / '_internal' / 'magika' / 'models'
            package.stage_assets(source, destination)
            self.assertEqual((destination / 'standard_v3_3' / 'model.onnx').read_bytes(), b'fake model for test')
            self.assertTrue((destination / 'standard_v3_3' / 'config.json').is_file())

    def test_empty_model_directory_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(RuntimeError):
                package.stage_assets(Path(d), Path(d) / 'output')

    def test_xattr_replaces_only_targeted_constant(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / 'mod.rs'
            path.write_text('// before\n' + xattr.ORIGINAL + '\n// after\n')
            xattr.patch_source(path)
            text = path.read_text()
            self.assertIn('::libc::ENODATA', text)
            self.assertIn('::libc::ENOATTR', text)
            self.assertEqual(text, '// before\n' + xattr.PATCHED + '\n// after\n')
            with self.assertRaises(RuntimeError):
                xattr.patch_source(path)


if __name__ == '__main__':
    unittest.main()
