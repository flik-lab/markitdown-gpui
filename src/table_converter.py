"""Convert DOCX table structure to rectangular, editable GFM tables."""
import base64
import re
import uuid
import zipfile
from defusedxml import ElementTree

from bs4 import BeautifulSoup, NavigableString
from markdownify import markdownify

W = '{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'


def has_docx_tables(path):
    with zipfile.ZipFile(path) as z:
        root = ElementTree.fromstring(z.read('word/document.xml'))
        return root.find('.//' + W + 'tbl') is not None


def safe_url(value):
    value = str(value).strip()
    if re.match(r'(?i)^(javascript|vbscript|data|file):', value):
        return ''
    return value


def _cell_text(cell):
    # GFM tables cannot contain block paragraphs/lists. Keep their text in a
    # single cell, with a visible separator between distinct paragraphs.
    value = markdownify(cell.decode_contents(), heading_style='ATX').strip()
    value = re.sub(r'\s*\n(?:[ \t]*\n)+[ \t]*', ' · ', value)
    value = re.sub(r'[ \t]*\n[ \t]*', ' ', value)
    # Escape literal pipes (including pipes preceded by an even number of slashes).
    return re.sub(r'(\\*)\|', lambda m: m[1] + ('\\' if len(m[1]) % 2 == 0 else '') + '|', value)


def _span(cell, name):
    try:
        value = int(cell.get(name, 1))
    except (TypeError, ValueError):
        return 1
    if value > 512:
        raise ValueError('DOCX table span exceeds supported size')
    return max(1, value)


def markdown_tables(table, label):
    """Flatten nested tables into separate GFM tables with explicit references.

    Merged cells occupy the original grid positions; only the top-left cell
    contains the original content. Continuation cells are deliberately blank.
    """
    rows = [r for r in table.find_all('tr') if r.find_parent('table') is table]
    occupied = set()
    values = {}
    children = []
    width = 0
    child_count = 0
    for r, row in enumerate(rows):
        c = 0
        for cell in row.find_all(['td', 'th'], recursive=False):
            colspan, rowspan = _span(cell, 'colspan'), _span(cell, 'rowspan')
            while any((r, x) in occupied for x in range(c, c + colspan)):
                c += 1
            # Work with a copy: replacing a child table must not change the
            # original table iterator or image paths in the extracted assets.
            copied = BeautifulSoup(str(cell), 'html.parser').find(['td', 'th'])
            for nested in list(copied.find_all('table')):
                if nested.find_parent('table') is not None:
                    continue
                child_count += 1
                child_label = f'{label}.{child_count}'
                children.extend(markdown_tables(nested, child_label))
                nested.replace_with(NavigableString(f' See Table {child_label} '))
            values[r, c] = _cell_text(copied)
            for rr in range(r, min(r + rowspan, len(rows))):
                for cc in range(c, c + colspan):
                    occupied.add((rr, cc))
            width = max(width, c + colspan)
            c += colspan
    if not rows or not width:
        return children
    grid = [[values.get((r, c), '') for c in range(width)] for r in range(len(rows))]
    grid.insert(1, ['---'] * width)
    block = '\n'.join('| ' + ' | '.join(row) + ' |' for row in grid)
    caption = table.find('caption', recursive=False)
    title = f'**Table {label}**' if '.' in label else ''
    if caption:
        title = ' — '.join(filter(None, [title, _cell_text(caption)]))
    return ['\n\n'.join(filter(None, [title, block]))] + children


def prepare_html(source, sink, lost_image=None):
    """Replace outer tables with unique markers before generic Markdown conversion."""
    soup = BeautifulSoup(source, 'html.parser')
    for node in soup.select('table script, table style, table iframe, table object'):
        node.decompose()
    for image in soup.find_all('img'):
        # Keep generic conversion unchanged outside tables. Inside tables, write
        # image bytes before converting to Markdown.
        if not image.find_parent('table'):
            continue
        src = str(image.get('src', ''))
        m = re.fullmatch(r'data:image/([\w.+-]+);base64,([A-Za-z0-9+/=\s]+)', src)
        if m:
            ext = {'jpeg':'jpg', 'svg+xml':'svg', 'x-emf':'emf', 'x-wmf':'wmf'}.get(m[1].lower(), m[1].lower())
            data = base64.b64decode(m[2])
            if lost_image is not None and data == lost_image:
                image.replace_with(NavigableString('[image lost]'))
            else:
                image['src'] = sink.add_bytes(data, ext)
        else:
            image['src'] = safe_url(src)
    for link in soup.select("table a[href]"):
        safe = safe_url(link["href"])
        if safe:
            link["href"] = safe
        else:
            del link["href"]
    blocks = {}
    table_number = 0
    for table in list(soup.find_all('table')):
        if table.find_parent('table'):
            continue
        table_number += 1
        block = '\n\n'.join(markdown_tables(table, str(table_number)))
        marker = 'MARKITDOWNTABLE' + uuid.uuid4().hex.upper() + 'END'
        blocks[marker] = block
        p = soup.new_tag('p')
        p.string = marker
        table.replace_with(p)
    return str(soup), blocks


def restore_tables(markdown, blocks):
    for marker, block in blocks.items():
        if markdown.count(marker) != 1:
            raise ValueError('Could not restore a DOCX table after conversion')
        markdown = markdown.replace(marker, '\n\n' + block + '\n\n', 1)
    return markdown
