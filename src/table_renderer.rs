//! Native GFM table preview with fixed, content-aware column widths.
use std::path::{Path, PathBuf};
use gpui::{AnyElement, Div, FontWeight, ObjectFit, SharedString, StyledImage, div, img, prelude::*, px, rgb};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

#[derive(Clone, Debug, Default)]
pub struct Table { rows: Vec<Vec<Cell>> }
#[derive(Clone, Debug)]
struct Cell { header: bool, content: Vec<Part> }
impl Cell {
    fn new(header: bool) -> Self { Self { header, content: Vec::new() } }
}
#[derive(Clone, Debug)]
enum Part {
    Text(String, bool, bool, bool), // value, bold, italic, code
    Image(String, String), // relative path, alt
    Break,
}

pub fn parse_markdown(source: &str) -> Option<Table> {
    let mut table = Table::default();
    let (mut header, mut row, mut cell) = (false, Vec::new(), None::<Cell>);
    let (mut strong, mut em) = (0usize, 0usize);
    let mut image: Option<(String, String)> = None;
    let mut seen = false;
    for event in Parser::new_ext(source, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Start(Tag::Table(_)) => seen = true,
            Event::Start(Tag::TableHead) => { header = true; row.clear(); }
            Event::End(TagEnd::TableHead) => { header = false; table.rows.push(std::mem::take(&mut row)); }
            Event::Start(Tag::TableRow) => row.clear(),
            Event::End(TagEnd::TableRow) => table.rows.push(std::mem::take(&mut row)),
            Event::Start(Tag::TableCell) => { cell = Some(Cell::new(header)); strong = 0; em = 0; }
            Event::End(TagEnd::TableCell) => { if let Some(c) = cell.take() { row.push(c); } }
            Event::Start(Tag::Strong) => strong += 1,
            Event::End(TagEnd::Strong) => strong = strong.saturating_sub(1),
            Event::Start(Tag::Emphasis) => em += 1,
            Event::End(TagEnd::Emphasis) => em = em.saturating_sub(1),
            Event::Start(Tag::Image { dest_url, .. }) => image = Some((dest_url.to_string(), String::new())),
            Event::End(TagEnd::Image) => {
                if let (Some(c), Some((url, alt))) = (cell.as_mut(), image.take()) { c.content.push(Part::Image(url, alt)); }
            }
            Event::Text(text) | Event::Code(text) if image.is_some() => {
                if let Some((_, alt)) = image.as_mut() { alt.push_str(&text); }
            }
            Event::Text(text) => { if let Some(c) = cell.as_mut() { c.content.push(Part::Text(text.to_string(), strong > 0, em > 0, false)); } }
            Event::Code(text) => { if let Some(c) = cell.as_mut() { c.content.push(Part::Text(text.to_string(), false, false, true)); } }
            Event::SoftBreak | Event::HardBreak => { if let Some(c) = cell.as_mut() { c.content.push(Part::Break); } }
            Event::InlineHtml(html) => { if let Some(c) = cell.as_mut() {
                if matches!(html.trim(), "<br>" | "<br/>" | "<br />") { c.content.push(Part::Break); }
                else { c.content.push(Part::Text(html.to_string(), false, false, false)); }
            } }
            _ => {}
        }
    }
    (seen && !table.rows.is_empty()).then_some(table)
}

// Explicit cell widths avoid the flex-wrap/min-content collapse that caused
// single-character columns in the previous native grid implementation.
fn column_widths(table: &Table) -> Vec<f32> {
    let cols = table.rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![112.0f32; cols];
    for row in &table.rows {
        for (i, cell) in row.iter().enumerate() {
            let mut chars = 0usize;
            let mut image = false;
            for part in &cell.content {
                match part {
                    Part::Text(text, ..) => chars += text.chars().count(),
                    Part::Image(..) => image = true,
                    Part::Break => {}
                }
            }
            let text_width = (chars.min(58) as f32 * 7.2 + 24.).clamp(112., 440.);
            widths[i] = widths[i].max(if image { text_width.max(240.) } else { text_width });
        }
    }
    widths
}

fn render_grid(table: &Table, dir: &Path) -> Div {
    let widths = column_widths(table);
    if widths.len() > 512 || table.rows.len() >= 30_000 {
        return div().p_2().child("Large table — open Raw.");
    }
    let total: f32 = widths.iter().sum();
    let mut body = div().flex().flex_col().w(px(total + 1.)).min_w(px(total + 1.))
        .border_t_1().border_l_1().border_color(rgb(0x41454d));
    for (r, cells) in table.rows.iter().enumerate() {
        let mut row = div().flex().flex_row().w_full();
        for (i, width) in widths.iter().copied().enumerate() {
            let cell = cells.get(i);
            let header = cell.map_or(r == 0, |c| c.header);
            row = row.child(div().flex_none().w(px(width)).min_w(px(width)).p_2()
                .border_b_1().border_r_1().border_color(rgb(0x41454d))
                .when(header, |d| d.bg(rgb(0x2b3038)).font_weight(FontWeight::BOLD))
                .when_some(cell, |d, c| d.child(render_parts(&c.content, dir, width - 18.))));
        }
        body = body.child(row);
    }
    body
}
fn local_image(dir: &Path, url: &str) -> Option<PathBuf> {
    if url.is_empty() || url.contains("://") || url.starts_with("data:") || url.starts_with("file:") || url.starts_with("//") || url.starts_with("\\\\") { return None; }
    let path = dir.join(url);
    path.is_file().then_some(path)
}
// Text uses a bounded block, not one flex item per Markdown token. This
// keeps words together, including ID strings and mixed emphasis.
fn flush_text(col: Div, text: &mut String, bold: &mut bool, italic: &mut bool, code: &mut bool) -> Div {
    if text.is_empty() { return col; }
    let result = col.child(div().w_full()
        .when(*bold, |d| d.font_weight(FontWeight::BOLD))
        .when(*italic, |d| d.italic())
        .when(*code, |d| d.font_family("Consolas"))
        .child(std::mem::take(text)));
    *bold = false; *italic = false; *code = false;
    result
}
fn render_parts(parts: &[Part], dir: &Path, width: f32) -> Div {
    let mut col = div().flex().flex_col().w_full().gap_1();
    let (mut text, mut bold, mut italic, mut code) = (String::new(), false, false, false);
    for part in parts {
        match part {
            Part::Text(value, b, i, c) => {
                if text.is_empty() { bold = *b; italic = *i; code = *c; }
                else { bold &= *b; italic &= *i; code &= *c; }
                text.push_str(value);
            }
            Part::Image(url, alt) => {
                col = flush_text(col, &mut text, &mut bold, &mut italic, &mut code);
                if let Some(path) = local_image(dir, url) {
                    let caption: SharedString = format!("[image: {}]", if alt.is_empty() {url} else {alt}).into();
                    col = col.child(img(path).w(px(width.min(240.))).h(px(180.)).object_fit(ObjectFit::ScaleDown)
                        .with_fallback(move || div().text_xs().child(caption.clone()).into_any_element()));
                } else { col = col.child(div().w_full().text_color(rgb(0x9299a5)).child(format!("[image: {}]", if alt.is_empty() {url} else {alt}))); }
            }
            Part::Break => { col = flush_text(col, &mut text, &mut bold, &mut italic, &mut code); }
        }
    }
    flush_text(col, &mut text, &mut bold, &mut italic, &mut code)
}

pub fn render(table: &Table, dir: &Path, ix: usize) -> AnyElement {
    div().px_4().py_2().child(div().id(("native-table", ix)).w_full().min_w_0().overflow_x_scroll().child(render_grid(table, dir))).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn image_table_keeps_four_columns() {
        let t = parse_markdown("| No | Item | Image | Data |\n| --- | --- | --- | --- |\n| 6 | *Quick Change* | ![](images/1.png) | Description |\n").unwrap();
        assert_eq!(t.rows.len(), 2);
        assert_eq!(column_widths(&t).len(), 4);
        assert!(matches!(&t.rows[1][2].content[0], Part::Image(url, _) if url == "images/1.png"));
        assert!(matches!(&t.rows[1][1].content[0], Part::Text(_, _, true, _)));
    }
    #[test] fn short_ids_and_long_descriptions_get_bounded_widths() {
        let t = parse_markdown("| Requirement | ID | Description |\n| --- | --- | --- |\n| Surface track | AXYSMD-0301 | A long description that should wrap at words without collapsing other columns. |\n").unwrap();
        let w = column_widths(&t);
        assert!(w.iter().all(|x| *x >= 112. && *x <= 440.));
        assert!(w[2] > w[0]);
    }
}
