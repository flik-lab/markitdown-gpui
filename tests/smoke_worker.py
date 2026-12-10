"""Smoke-test the frozen worker protocol from a release folder on Windows or Linux."""
import json
import importlib.util
import struct
import zlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile


def make_table_docx(path):
    """Generate a private-data-free regression document at test time."""
    w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
    r = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    rels = "http://schemas.openxmlformats.org/package/2006/relationships"
    types = "http://schemas.openxmlformats.org/package/2006/content-types"
    wp = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
    a = "http://schemas.openxmlformats.org/drawingml/2006/main"
    pic = "http://schemas.openxmlformats.org/drawingml/2006/picture"

    def para(text):
        return f"<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"

    def cell(body, props=""):
        return f"<w:tc><w:tcPr>{props}</w:tcPr>{body}</w:tc>"

    def row(*cells):
        return "<w:tr>" + "".join(cells) + "</w:tr>"

    def table(cols, *rows):
        return "<w:tbl><w:tblGrid>" + '<w:gridCol w:w="2000"/>' * cols + "</w:tblGrid>" + "".join(rows) + "</w:tbl>"

    drawing = '<w:p><w:r><w:drawing><wp:inline><wp:extent cx="91440" cy="91440"/><wp:docPr id="1" name="Picture"/><a:graphic><a:graphicData uri="' + pic + '"><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="image.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="91440" cy="91440"/></a:xfrm><a:prstGeom prst="rect"/></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>'
    simple = table(4, row(*(cell(para(s)) for s in ("No", "Item", "Image", "Data"))), row(cell(para("1")), cell(para("Sample")), cell(drawing), cell(para("A | B"))))
    nested = table(2, row(cell(para("Air")), cell(para("Surface"))), row(cell(para("Document ID")), cell(para("Data"))))
    complex_table = table(3, row(cell(para("Document ID"), '<w:vMerge w:val="restart"/>'), cell(para("Nested table") + nested + '<w:p/>', '<w:gridSpan w:val="2"/>')), row(cell('<w:p/>', '<w:vMerge/>'), cell(para("Land")), cell(para("Data"))))
    document = f'<w:document xmlns:w="{w}" xmlns:r="{r}" xmlns:wp="{wp}" xmlns:a="{a}" xmlns:pic="{pic}"><w:body>{para("Table regression")}{simple}{complex_table}</w:body></w:document>'

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff)

    # A valid 1x1 red RGB PNG, distinct from the worker's lost-image placeholder.
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(b"\x00\xff\x00\x00")) + chunk(b"IEND", b"")
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", f'<Types xmlns="{types}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
        z.writestr("_rels/.rels", f'<Relationships xmlns="{rels}"><Relationship Id="rId1" Type="{r}/officeDocument" Target="word/document.xml"/></Relationships>')
        z.writestr("word/_rels/document.xml.rels", f'<Relationships xmlns="{rels}"><Relationship Id="rId1" Type="{r}/image" Target="media/image1.png"/></Relationships>')
        z.writestr("word/document.xml", document)
        z.writestr("word/media/image1.png", png)


def verify_model_assets(source_models, bundled_models):
    """Check the frozen data against the installed Magika model directory."""
    assets = [p.relative_to(source_models) for p in source_models.rglob("*")
              if p.is_file() and p.suffix not in {".py", ".pyc", ".pyo"}
              and "__pycache__" not in p.parts]
    if not assets:
        raise RuntimeError(f"No Magika model assets in build environment: {source_models}")
    missing = [str(p) for p in assets if not (bundled_models / p).is_file()
               or (bundled_models / p).stat().st_size != (source_models / p).stat().st_size]
    if missing:
        raise RuntimeError("Frozen Magika model assets missing or incomplete: " + ", ".join(missing))
    print(f"Magika model assets verified: {len(assets)} files.")


def run(worker):
    worker = Path(worker).resolve(strict=True)
    spec = importlib.util.find_spec("magika")
    if spec is None or not spec.submodule_search_locations:
        raise RuntimeError("Magika must be installed in the build/test environment.")
    source_models = Path(next(iter(spec.submodule_search_locations))) / "models"
    verify_model_assets(source_models, worker.parent / "_internal" / "magika" / "models")
    with tempfile.TemporaryDirectory(prefix="markitdown-smoke-") as temp:
        root = Path(temp)
        html = root / "report.html"
        html.write_text("<h1>System Design</h1><p>software</p><table><tr><td>A</td></tr></table>", encoding="utf-8")
        text = root / "sample.txt"
        text.write_text("offline conversion check", encoding="utf-8")
        docx = root / "sample.docx"
        with zipfile.ZipFile(docx, "w") as z:
            z.writestr("[Content_Types].xml", '<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
            z.writestr("_rels/.rels", '<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
            z.writestr("word/document.xml", '<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Standalone DOCX</w:t></w:r></w:p></w:body></w:document>')
        table_docx = root / "table-regression.docx"
        make_table_docx(table_docx)
        fixtures = [(html, "System Design"), (text, "offline conversion check"), (docx, "Standalone DOCX"), (table_docx, "Table regression")]
        payload = "".join(json.dumps({"id": i, "path": str(path), "out_dir": str(root / f"out-{i}")}) + "\n" for i, (path, _) in enumerate(fixtures, 1))
        env = os.environ.copy()
        env.pop("PYTHONHOME", None)
        env.pop("PYTHONPATH", None)
        env.pop("MARKITDOWN_PYTHON", None)
        env["PATH"] = os.environ.get("SystemRoot", r"C:\Windows") + r"\System32" if os.name == "nt" else "/usr/bin:/bin"
        proc = subprocess.run([str(worker)], input=payload, capture_output=True, text=True, encoding="utf-8", env=env, cwd=root, timeout=180)
        if proc.returncode:
            raise RuntimeError(f"worker exit {proc.returncode}: {proc.stdout}\n{proc.stderr}")
        records = [json.loads(line) for line in proc.stdout.splitlines() if line.strip()]
        assert records[0]["ready"], records
        assert len(records) == len(fixtures)+1, records
        for i, ((_, needle), response) in enumerate(zip(fixtures, records[1:]), 1):
            assert response["id"] == i and response["ok"], response
            assert needle in response["markdown"], response
        table_result = records[-1]
        md = table_result["markdown"]
        assert "| --- | --- | --- | --- |" in md, md
        assert "<table" not in md.lower(), md
        assert "See Table" in md and "**Table " in md, md
        assert table_result["images"], table_result
        for asset in table_result["images"]:
            assert (root / "out-4" / asset).is_file(), asset
            assert asset in md, asset
        print("Frozen worker smoke test passed: HTML, TXT, DOCX, complex DOCX table (PATH without Python).")


if __name__ == "__main__":
    run(sys.argv[1])
