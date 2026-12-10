"""Tests for the lossless table interception step, independent of MarkItDown."""
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'src'))
from table_converter import has_docx_tables, prepare_html, restore_tables


class Sink:
    def __init__(self):
        self.images = []

    def add_bytes(self, data, ext):
        self.images.append((data, ext))
        return f'Doc_images/img-{len(self.images):03d}.{ext}'


class Tables(unittest.TestCase):
    def test_simple_table_with_image_and_pipe(self):
        sink = Sink()
        html, blocks = prepare_html('<p>Before</p><table><tr><td>No</td><td>Name</td><td>Image</td><td>Data</td></tr><tr><td>6</td><td><em>Quick Change Identity</em></td><td><img src="data:image/png;base64,YQ=="/></td><td>A | B</td></tr></table><p>After</p>', sink)
        marker, table = next(iter(blocks.items()))
        self.assertIn(marker, html)
        self.assertEqual(len(blocks), 1)
        self.assertIn('| --- | --- | --- | --- |', table)
        self.assertIn('![](Doc_images/img-001.png)', table)
        self.assertIn(r'A \| B', table)
        self.assertEqual(sink.images, [(b'a', 'png')])
        result = restore_tables('Before\n\n' + marker + '\n\nAfter', blocks)
        self.assertIn(table, result)
        self.assertLess(result.index('Before'), result.index(table))
        self.assertLess(result.index(table), result.index('After'))

    def test_nested_table_merged_cells_and_image(self):
        sink = Sink()
        _, blocks = prepare_html('<table><tr><td rowspan="2">Document ID</td><td colspan="2"><table><tr><td><img src="data:image/png;base64,YQ=="/><p>Air &amp; Surface</p></td></tr></table></td></tr><tr><td>Land</td><td>Data</td></tr></table>', sink)
        self.assertEqual(len(blocks), 1)
        table = next(iter(blocks.values()))
        self.assertNotIn('<table', table)
        self.assertIn('| Document ID | See Table 1.1 |  |', table)
        self.assertIn('|  | Land | Data |', table)
        self.assertIn('**Table 1.1**', table)
        self.assertIn('![](Doc_images/img-001.png)', table)
        self.assertIn('Air & Surface', table)
        self.assertEqual(table.count('img-001.png'), 1)

    def test_multiparagraph_and_safety(self):
        _, blocks = prepare_html('<table><tr><td><p>A</p><p>B</p><a href="javascript:alert(1)">Link</a><script>bad</script></td></tr></table>', Sink())
        table = next(iter(blocks.values()))
        self.assertIn('A · B', table)
        self.assertIn('Link', table)
        self.assertNotIn('javascript:', table)
        self.assertNotIn('bad', table)
        self.assertNotIn('<table', table)

    def test_ragged_rows_and_deep_nesting(self):
        _, blocks = prepare_html('<table><tr><td>A</td><td>B</td></tr><tr><td colspan="2"><table><tr><td><table><tr><td>Deep</td></tr></table></td></tr></table></td></tr></table>', Sink())
        table = next(iter(blocks.values()))
        self.assertIn('| See Table 1.1 |  |', table)
        self.assertIn('**Table 1.1.1**', table)
        self.assertIn('| Deep |', table)
        self.assertNotIn('<table', table)

    def test_detection(self):
        for has_table in (False, True):
            with tempfile.TemporaryDirectory() as folder:
                path = Path(folder) / 'sample.docx'
                with zipfile.ZipFile(path, 'w') as z:
                    z.writestr('word/document.xml', '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>' + ('<w:tbl/>' if has_table else '<w:p/>') + '</w:body></w:document>')
                self.assertEqual(has_docx_tables(path), has_table)

    def test_reject_xml_entity_expansion(self):
        from defusedxml.common import EntitiesForbidden
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'unsafe.docx'
            with zipfile.ZipFile(path, 'w') as z:
                z.writestr('word/document.xml', '<!DOCTYPE root [<!ENTITY test "blocked">]><root>&test;</root>')
            with self.assertRaises(EntitiesForbidden):
                has_docx_tables(path)

    def test_multiple_and_missing_markers(self):
        _, blocks = prepare_html('<table><tr><td>A</td></tr></table><table><tr><td>B</td></tr></table>', Sink())
        self.assertEqual(len(blocks), 2)
        self.assertIn('| B |', restore_tables('\n\n'.join(blocks), blocks))
        with self.assertRaises(ValueError):
            restore_tables('Missing marker', blocks)

    def test_lost_image(self):
        _, blocks = prepare_html('<table><tr><td>Image</td></tr><tr><td><img src="data:image/png;base64,YQ=="/></td></tr></table>', Sink(), b'a')
        self.assertIn('[image lost]', next(iter(blocks.values())))


if __name__ == '__main__':
    unittest.main()
