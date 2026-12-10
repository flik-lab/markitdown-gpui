//! The main window: a file list on the left, the Markdown of the selected file on the right.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use gpui::{Entity, Subscription};
use gpui_component::{input::{Input, InputEvent, InputState}, text::TextView};
use pulldown_cmark::{Event, Options, Parser, Tag};
use crate::table_renderer;
use crate::rules::{self, Rule};

use gpui::{
    AnyElement, ClipboardItem, Context, Div, ExternalPaths, FontWeight, Hsla, ListAlignment,
    ListState, ObjectFit, PathPromptOptions, SharedString, Stateful, StyledImage, Window, div, img,
    list, prelude::*, px, rgb,
};

use crate::converter::{Conversion, Converter};

enum Status {
    Converting,
    Done(Arc<Conversion>),
    Failed(SharedString),
}

struct Item {
    path: PathBuf,
    status: Status,
    saved_to: Option<PathBuf>,
    working: String,
    saved_text: Option<String>,
    editor: Option<Entity<InputState>>,
    editor_subscription: Option<Subscription>,
    undo: Vec<String>,
    redo: Vec<String>,
    rule_status: Option<SharedString>,
}

impl Item {
    fn file_name(&self) -> SharedString {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into()
    }

    fn dirty(&self) -> bool {
        self.conversion().is_some_and(|c| self.working.as_str() != self.saved_text.as_deref().unwrap_or(c.markdown.as_str()))
    }

    fn conversion(&self) -> Option<&Arc<Conversion>> {
        match &self.status {
            Status::Done(c) => Some(c),
            _ => None,
        }
    }
}

enum BackendState {
    Starting,
    Ready(Converter),
    Missing(SharedString),
}

/// One row of the preview: a Markdown line, a line that is only an image (shown large),
/// or a line mixing text and images (e.g. a table row; images shown as thumbnails).
enum PreviewLine {
    Markdown(SharedString),
    Table { table: table_renderer::Table, dir: PathBuf },
    Text(SharedString),
    Image { path: PathBuf, alt: SharedString },
    Mixed(Vec<Segment>),
}

enum Segment {
    Text(SharedString),
    Image { path: PathBuf, alt: SharedString },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode { Preview, Split, Raw }

struct RuleRow {
    rule: Rule,
    find: Entity<InputState>,
    replace: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}
struct RulesPopup {
    rows: Vec<RuleRow>,
    all_files: bool,
    advanced: bool,
    auto_apply: bool,
    file_dialog_open: bool,
}

pub struct ConverterView {
    backend: BackendState,
    items: Vec<Item>,
    selected: Option<usize>,
    preview_lines: Vec<PreviewLine>,
    preview: ListState,
    notice: Option<SharedString>,
    mode: Mode,
    wrap_lines: bool,
    rule_settings: rules::Settings,
    popup: Option<RulesPopup>,
    confirm_clear: bool,
    more_open: bool,
}

// Palette (dark).
const BG: u32 = 0x1e1f22;
const PANEL: u32 = 0x2b2d31;
const BORDER: u32 = 0x3c3f45;
const TEXT: u32 = 0xdcdde0;
const MUTED: u32 = 0x8b8e94;
const ACCENT: u32 = 0x4c8dff;
const OK: u32 = 0x4fbf73;
const ERR: u32 = 0xe5534b;
const WARN: u32 = 0xe5a83b;

impl ConverterView {
    /// `initial` are files passed on the command line; they convert once the worker is up.
    pub fn new(initial: Vec<PathBuf>, cx: &mut Context<Self>) -> Self {
        let start = cx.background_executor().spawn(async { Converter::start() });
        cx.spawn(async move |this, cx| {
            let result = start.await;
            this.update(cx, |this, cx| {
                this.backend = match result {
                    Ok(c) => BackendState::Ready(c),
                    Err(e) => BackendState::Missing(format!("{e:#}").into()),
                };
                // Files added while starting were listed as "converting"; start them now.
                let pending: Vec<usize> = (0..this.items.len())
                    .filter(|&ix| matches!(this.items[ix].status, Status::Converting))
                    .collect();
                for ix in pending {
                    if let BackendState::Missing(msg) = &this.backend { this.items[ix].status = Status::Failed(msg.clone()); }
                    else { this.convert(ix, cx); }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();

        let (rule_settings, rule_load_notice) = match rules::load() {
            Ok(settings) => (settings, None),
            Err(e) => (rules::Settings::default(), Some(format!("Could not load saved rules: {e:#}").into())),
        };
        let mut this = Self {
            backend: BackendState::Starting,
            items: Vec::new(),
            selected: None,
            preview_lines: Vec::new(),
            preview: ListState::new(0, ListAlignment::Top, px(600.)),
            notice: None,
            mode: Mode::Raw,
            wrap_lines: true,
            rule_settings,
            popup: None,
            confirm_clear: false,
            more_open: false,
        };
        // Show the files right away as "converting"; they start once the worker is ready.
        this.add_files(initial, cx);
        if rule_load_notice.is_some() { this.notice = rule_load_notice; }
        this
    }

    fn open_files(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Convert".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                this.update(cx, |this, cx| this.add_files(paths, cx)).ok();
            }
        })
        .detach();
    }

    fn add_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let converter = match &self.backend {
            BackendState::Ready(c) => Some(c.clone()),
            BackendState::Starting => None,
            BackendState::Missing(_) => None,
        };

        for path in paths.into_iter().filter(|p| p.is_file()) {
            // Adding a file that is already listed is a no-op.
            if self.items.iter().any(|i| i.path == path) {
                continue;
            }
            let ix = self.items.len();
            let direct_md = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"));
            let status = if direct_md {
                match std::fs::read_to_string(&path) {
                    Ok(markdown) => Status::Done(Arc::new(Conversion { markdown, dir: path.parent().unwrap_or(Path::new(".")).to_path_buf(), images: Vec::new(), warning: None })),
                    Err(e) => Status::Failed(e.to_string().into()),
                }
            } else if let BackendState::Missing(msg) = &self.backend { Status::Failed(msg.clone()) }
            else { Status::Converting };
            let working = match &status { Status::Done(c) => c.markdown.clone(), _ => String::new() };
            let needs_conversion = matches!(&status, Status::Converting);
            self.items.push(Item { path, status, working, saved_to: None, saved_text: None, editor: None, editor_subscription: None, undo: Vec::new(), redo: Vec::new(), rule_status: None });
            if self.items[ix].conversion().is_some() { self.auto_apply_to_new(ix); }
            if needs_conversion && converter.is_some() { self.convert(ix, cx); }
        }
        if self.selected.is_none() && !self.items.is_empty() {
            self.select(0, cx);
        }
        cx.notify();
    }

    fn convert(&mut self, ix: usize, cx: &mut Context<Self>) {
        let BackendState::Ready(converter) = &self.backend else { return };
        let converter = converter.clone();
        let path = self.items[ix].path.clone();
        self.items[ix].status = Status::Converting;
        cx.spawn(async move |this, cx| {
            let result = converter.convert(path).await;
            this.update(cx, |this, cx| {
                let Some(item) = this.items.get_mut(ix) else { return };
                item.status = match result {
                    Ok(c) => { item.working = c.markdown.clone(); item.editor = None; item.editor_subscription = None; item.undo.clear(); item.redo.clear(); Status::Done(Arc::new(c)) },
                    Err(e) => Status::Failed(format!("{e:#}").into()),
                };
                if this.items[ix].conversion().is_some() { this.auto_apply_to_new(ix); }
                if this.selected == Some(ix) {
                    this.refresh_preview();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        let Some(ix) = self.selected else { return };
        if !matches!(self.items[ix].status, Status::Failed(_)) { return; }
        if self.items[ix].path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")) {
            let path = self.items[ix].path.clone();
            match std::fs::read_to_string(&path) {
                Ok(markdown) => { self.items[ix].working = markdown.clone(); self.items[ix].status = Status::Done(Arc::new(Conversion { markdown, dir: path.parent().unwrap_or(Path::new(".")).to_path_buf(), images: Vec::new(), warning: None })); }
                Err(e) => self.items[ix].status = Status::Failed(e.to_string().into()),
            }
            if self.items[ix].conversion().is_some() { self.auto_apply_to_new(ix); }
        } else { self.convert(ix, cx); }
        self.refresh_preview();
        cx.notify();
    }

    /// Run saved rules once on the initial Markdown of each successfully opened file.
    /// Never re-run on selection, preview rendering or manual editing.
    fn auto_apply_to_new(&mut self, ix: usize) {
        let item = &mut self.items[ix];
        if !self.rule_settings.auto_apply || rules::active_count(&self.rule_settings.rules) == 0 {
            item.rule_status = None;
            return;
        }
        match rules::apply(&item.working, &self.rule_settings.rules) {
            Ok((out, count)) => {
                if out != item.working { item.undo.push(std::mem::replace(&mut item.working, out)); item.redo.clear(); }
                item.rule_status = Some(format!("Auto rules: {count} replacements").into());
            }
            Err(e) => { item.rule_status = Some(format!("Auto rules failed: {e:#}").into()); }
        }
    }

    fn run_saved_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.selected else { return; };
        if self.items[ix].conversion().is_none() { return; }
        if rules::active_count(&self.rule_settings.rules) == 0 {
            self.notice = Some("No active saved rules. Open Rules to add and save them.".into()); cx.notify(); return;
        }
        match rules::apply(&self.items[ix].working, &self.rule_settings.rules) {
            Ok((out, count)) => {
                self.replace_working(ix, out, window, cx, true);
                let msg: SharedString = format!("Rules run: {count} replacements").into();
                self.items[ix].rule_status = Some(msg.clone()); self.notice = Some(msg);
            }
            Err(e) => self.notice = Some(format!("Rules failed: {e:#}").into()),
        }
        cx.notify();
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = Some(ix);
        self.confirm_clear = false;
        self.notice = None;
        self.refresh_preview();
        cx.notify();
    }

    fn refresh_preview(&mut self) {
        if self.mode == Mode::Raw { self.preview_lines.clear(); self.preview.reset(0); return; }
        self.preview_lines = self
            .selected
            .and_then(|ix| self.items.get(ix))
            .and_then(|item| item.conversion().map(|c| (item, c)))
            .map(|(item, c)| markdown_blocks(&item.working, &c.dir))
            .unwrap_or_default();
        self.preview.reset(self.preview_lines.len());
    }

    fn selected_item(&self) -> Option<&Item> {
        self.selected.and_then(|ix| self.items.get(ix))
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.selected_item().and_then(Item::conversion) {
            cx.write_to_clipboard(ClipboardItem::new_string(self.selected_item().unwrap().working.clone()));
            self.notice = Some(if c.images.is_empty() {
                "Copied".into()
            } else {
                "Copied · Save to keep images".into()
            });
            cx.notify();
        }
    }

    fn save_as(&mut self, cx: &mut Context<Self>) {
        let Some(ix) = self.selected else { return };
        let Some(item) = self.items.get(ix) else { return };
        let Some(conversion) = item.conversion().cloned() else { return };
        let dir = item.path.parent().map(Path::to_path_buf).unwrap_or_default();
        let name = md_path_for(&item.path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        let markdown = item.working.clone();
        let rx = cx.prompt_for_new_path(&dir, name.as_deref());
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(target))) = rx.await {
                this.update(cx, |this, cx| {
                    if !this.items.get(ix).and_then(Item::conversion).is_some_and(|c| Arc::ptr_eq(c, &conversion)) { return; }
                    let result = conversion.save_markdown_to(&target, &markdown);
                    this.after_save(ix, target, markdown, result, cx);
                }).ok();
            }
        })
        .detach();
    }

    /// Writes every converted file as `<name>.md` (plus its images folder) next to its source.
    fn save_all(&mut self, cx: &mut Context<Self>) {
        let mut saved = 0;
        let mut errors = Vec::new();
        let source_paths: Vec<_> = self.items.iter().map(|i| i.path.clone()).collect();
        for item in &mut self.items {
            let Some(c) = item.conversion() else { continue };
            let target = md_path_for(&item.path);
            if source_paths.contains(&target) || (target.exists() && item.saved_to.as_ref() != Some(&target)) {
                errors.push(format!("{}: output exists; use Save as to confirm", item.file_name()));
                continue;
            }
            match c.save_markdown_to(&target, &item.working) {
                Ok(()) => {
                    item.saved_to = Some(target);
                    item.saved_text = Some(item.working.clone());
                    saved += 1;
                }
                Err(e) => errors.push(format!("{}: {e:#}", item.file_name())),
            }
        }
        self.notice = Some(if errors.is_empty() {
            format!("Saved {saved} file(s) next to their sources").into()
        } else {
            format!("Saved {saved}; failed: {}", errors.join("; ")).into()
        });
        cx.notify();
    }

    fn after_save(&mut self, ix: usize, target: PathBuf, markdown: String, result: anyhow::Result<()>, cx: &mut Context<Self>) {
        self.notice = Some(match result {
            Ok(()) => {
                let msg = format!("Saved {}", target.display());
                if let Some(item) = self.items.get_mut(ix) {
                    item.saved_to = Some(target);
                    item.saved_text = Some(markdown);
                }
                msg.into()
            }
            Err(e) => format!("Save failed: {e:#}").into(),
        });
        cx.notify();
    }

    fn reveal(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.selected_item().and_then(|i| i.saved_to.clone()) {
            cx.reveal_path(&path);
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        if self.items.iter().any(|i| matches!(i.status, Status::Converting)) { return; }
        if self.items.iter().any(Item::dirty) && !self.confirm_clear {
            self.confirm_clear = true;
            self.notice = Some("Unsaved edits. Click Clear again to discard, or Save first.".into());
            cx.notify(); return;
        }
        self.confirm_clear = false;
        self.items.clear();
        self.selected = None;
        self.notice = None;
        self.refresh_preview();
        cx.notify();
    }

    fn ensure_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.selected else { return };
        let item = &self.items[ix];
        if item.conversion().is_none() || item.editor.is_some() || self.mode == Mode::Preview { return; }
        let text = item.working.clone();
        let wrap = self.wrap_lines;
        let editor = cx.new(|cx| InputState::new(window, cx).code_editor("markdown").line_number(true).searchable(true).soft_wrap(wrap).default_value(text));
        let subscription = cx.observe(&editor, move |this, editor, cx| {
            let value = editor.read(cx).value().to_string();
            let Some(item) = this.items.get_mut(ix) else { return };
            if item.editor.as_ref() != Some(&editor) || item.working == value { return; }
            item.undo.push(std::mem::replace(&mut item.working, value));
            if item.undo.len() > 100 { item.undo.remove(0); }
            item.redo.clear();
            item.rule_status = None;
            this.confirm_clear = false;
            if this.selected == Some(ix) { this.refresh_preview(); }
            cx.notify();
        });
        self.items[ix].editor = Some(editor);
        self.items[ix].editor_subscription = Some(subscription);
    }

    fn replace_working(&mut self, ix: usize, value: String, window: &mut Window, cx: &mut Context<Self>, record: bool) {
        let item = &mut self.items[ix];
        if item.working == value { return; }
        let old = std::mem::replace(&mut item.working, value.clone());
        item.rule_status = None;
        if record { item.undo.push(old); if item.undo.len() > 100 { item.undo.remove(0); } item.redo.clear(); }
        if let Some(editor) = &item.editor { editor.update(cx, |state, cx| state.set_value(value, window, cx)); }
        self.confirm_clear = false;
        if self.selected == Some(ix) { self.refresh_preview(); }
        cx.notify();
    }

    fn undo_redo(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.selected else { return };
        let item = &mut self.items[ix];
        let next = if redo { item.redo.pop() } else { item.undo.pop() };
        if let Some(next) = next {
            if redo { item.undo.push(item.working.clone()); } else { item.redo.push(item.working.clone()); }
            self.replace_working(ix, next, window, cx, false);
        }
    }

    fn render_editor_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let item = self.selected_item().unwrap();
        let mut row = div().flex().items_center().gap_2().px_3().py_1().bg(rgb(PANEL)).border_b_1().border_color(rgb(BORDER))
            .child(div().flex_1().min_w_0().truncate().text_sm().font_weight(FontWeight::BOLD)
                .child(item.path.with_extension("md").file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()))
            .when(item.dirty(), |d| d.child(div().text_color(rgb(WARN)).child("●")));
        for (id, name, mode) in [("raw-mode", "Raw", Mode::Raw), ("split-mode", "Split", Mode::Split), ("preview-mode", "Preview", Mode::Preview)] {
            row = row.child(button(id, name, true, self.mode == mode).on_click(cx.listener(move |this, _, _, cx| { this.mode = mode; this.refresh_preview(); cx.notify(); })));
        }
        row.child(button("beautify", "Format", true, false).on_click(cx.listener(|this, _, window, cx| {
                if let Some(ix) = this.selected { let text = rules::beautify(&this.items[ix].working); this.replace_working(ix, text, window, cx, true); }
            })))
            .child(button("undo", "Undo", !item.undo.is_empty(), false).on_click(cx.listener(|this, _, window, cx| this.undo_redo(false, window, cx))))
    }

    fn rule_row(rule: Rule, window: &mut Window, cx: &mut Context<Self>) -> RuleRow {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find text").default_value(rule.find.clone()));
        let replace = cx.new(|cx| InputState::new(window, cx).placeholder("Replace with (empty = remove)").default_value(rule.replace.clone()));
        let subscriptions = vec![
            cx.subscribe(&find, |_, _, event: &InputEvent, cx| { if matches!(event, InputEvent::Change) { cx.notify(); } }),
            cx.subscribe(&replace, |_, _, event: &InputEvent, cx| { if matches!(event, InputEvent::Change) { cx.notify(); } }),
        ];
        RuleRow { rule, find, replace, _subscriptions: subscriptions }
    }

    fn open_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.is_some() { return; }
        let mut rows: Vec<_> = self.rule_settings.rules.clone().into_iter().map(|r| Self::rule_row(r, window, cx)).collect();
        if rows.is_empty() { rows.push(Self::rule_row(Rule::default(), window, cx)); }
        self.notice = None;
        if let Some(row) = rows.first() { row.find.update(cx, |state, cx| state.focus(window, cx)); }
        self.popup = Some(RulesPopup { rows, all_files: false, advanced: false, auto_apply: self.rule_settings.auto_apply, file_dialog_open: false });
        cx.notify();
    }

    fn draft_rules(&self, cx: &Context<Self>) -> Vec<Rule> {
        self.popup.as_ref().map(|p| p.rows.iter().map(|r| Rule { find: r.find.read(cx).value().to_string(), replace: r.replace.read(cx).value().to_string(), ..r.rule.clone() }).collect()).unwrap_or_default()
    }

    fn rule_changes(&self, cx: &Context<Self>) -> anyhow::Result<Vec<(usize, String, usize)>> {
        let rules = self.draft_rules(cx);
        rules::apply("", &rules)?;
        let all = self.popup.as_ref().is_some_and(|p| p.all_files);
        self.items.iter().enumerate().filter(|(i, item)| item.conversion().is_some() && (all || self.selected == Some(*i)))
            .map(|(i,item)| rules::apply(&item.working, &rules).map(|(out,n)| (i,out,n))).collect()
    }

    fn commit_rules(&mut self, apply: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.popup.as_ref().is_some_and(|p| p.file_dialog_open) { return; }
        let draft = self.draft_rules(cx);
        let changes = if apply { match self.rule_changes(cx) { Ok(c) => c, Err(e) => { self.notice = Some(e.to_string().into()); cx.notify(); return; } } } else { Vec::new() };
        if apply && changes.iter().all(|(_,_,n)| *n == 0) { return; }
        if let Err(e) = rules::apply("", &draft) { self.notice = Some(e.to_string().into()); cx.notify(); return; }
        let settings = rules::Settings { rules: draft, auto_apply: self.popup.as_ref().unwrap().auto_apply };
        if let Err(e) = rules::save(&settings) { self.notice = Some(format!("Could not save rules: {e}").into()); cx.notify(); return; }
        self.rule_settings = settings;
        let count: usize = changes.iter().map(|(_,_,n)| *n).sum();
        for (ix, out, n) in changes {
            self.replace_working(ix, out, window, cx, true);
            self.items[ix].rule_status = Some(format!("Rules run: {n} replacements").into());
        }
        self.popup = None;
        self.notice = Some(if apply { format!("Applied {count} replacements") } else { format!("{} rules saved", rules::active_count(&self.rule_settings.rules)) }.into());
        cx.notify();
    }

    fn import_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.popup.as_mut() else { return; };
        if p.file_dialog_open { return; }
        p.file_dialog_open = true;
        self.notice = None;
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true, directories: false, multiple: false,
            prompt: Some("Import rules JSON (replace draft)".into()),
        });
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = rx.await;
            this.update_in(cx, |this, window, cx| {
                let Some(p) = this.popup.as_mut() else { return; };
                p.file_dialog_open = false;
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            match rules::import_file(path) {
                                Ok(rules) => {
                                    let count = rules.len();
                                    let mut rows: Vec<_> = rules.into_iter().map(|r| Self::rule_row(r, window, cx)).collect();
                                    if rows.is_empty() { rows.push(Self::rule_row(Rule::default(), window, cx)); }
                                    let p = this.popup.as_mut().unwrap();
                                    p.rows = rows;
                                    this.notice = Some(format!("Imported {count} rules. Save to keep.").into());
                                }
                                Err(e) => this.notice = Some(format!("Import failed: {e:#}").into()),
                            }
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => this.notice = Some("Could not open rules file dialog".into()),
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    fn export_rules(&mut self, cx: &mut Context<Self>) {
        if self.popup.as_ref().is_none_or(|p| p.file_dialog_open) { return; }
        let draft = self.draft_rules(cx);
        if let Err(e) = rules::apply("", &draft) {
            self.notice = Some(format!("Export failed: {e:#}").into()); cx.notify(); return;
        }
        let dir = self.selected_item().and_then(|item| item.path.parent()).map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok()).unwrap_or_else(|| PathBuf::from("."));
        self.popup.as_mut().unwrap().file_dialog_open = true;
        self.notice = None;
        let rx = cx.prompt_for_new_path(&dir, Some("rules.json"));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = rx.await;
            this.update(cx, |this, cx| {
                let Some(p) = this.popup.as_mut() else { return; };
                p.file_dialog_open = false;
                match result {
                    Ok(Ok(Some(path))) => {
                        this.notice = Some(match rules::export_file(&path, &draft) {
                            Ok(()) => format!("Exported {} rules to {}", draft.len(), path.display()).into(),
                            Err(e) => format!("Export failed: {e:#}").into(),
                        });
                    }
                    Ok(Ok(None)) => {}
                    _ => this.notice = Some("Could not open export file dialog".into()),
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    fn render_rules_popup(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.popup.as_ref().unwrap();
        let changes = self.rule_changes(cx);
        let total = changes.as_ref().map(|c| c.iter().map(|(_,_,n)| n).sum::<usize>()).unwrap_or(0);
        let mut rows = div().id("rule-rows").max_h(px(230.)).overflow_y_scroll().flex().flex_col().gap_2();
        for (ix, row) in p.rows.iter().enumerate() {
            let mut line = div().id(("rule-row", ix)).flex().flex_col().gap_1();
            line = line.child(div().flex().items_center().gap_2()
                .child(div().id(("enabled",ix)).cursor_pointer().text_color(rgb(if row.rule.enabled { OK } else { MUTED })).child(if row.rule.enabled { "☑" } else { "☐" }).on_click(cx.listener(move |this,_,_,cx| { if let Some(p) = this.popup.as_mut() { p.rows[ix].rule.enabled = !p.rows[ix].rule.enabled; } cx.notify(); })))
                .child(div().flex_1().min_w_0().child(Input::new(&row.find)))
                .child("→").child(div().flex_1().min_w_0().child(Input::new(&row.replace)))
                .child(div().id(("remove-rule",ix)).cursor_pointer().text_color(rgb(MUTED)).child("×").on_click(cx.listener(move |this,_,_,cx| { if let Some(p) = this.popup.as_mut() { p.rows.remove(ix); } cx.notify(); }))));
            if p.advanced {
                let mut opts = div().flex().gap_3().pl_5().text_xs();
                for (j,name,enabled) in [(0,"Whole word",row.rule.whole_word),(1,"Match case",row.rule.match_case),(2,"Regex",row.rule.regex)] {
                    opts = opts.child(div().id(("rule-option",ix*3+j)).cursor_pointer().child(format!("{} {name}",if enabled {"☑"} else {"☐"})).on_click(cx.listener(move |this,_,_,cx| { if let Some(p) = this.popup.as_mut() { let r=&mut p.rows[ix].rule; match j {0=>r.whole_word=!r.whole_word,1=>r.match_case=!r.match_case,_=>r.regex=!r.regex} } cx.notify(); })));
                }
                line = line.child(opts);
            }
            rows = rows.child(line);
        }
        let mut review = div().id("rules-review").max_h(px(160.)).overflow_y_scroll().p_2().rounded_md().bg(rgb(BG)).text_xs().flex().flex_col().gap_1();
        match &changes {
            Err(e) => review = review.child(div().text_color(rgb(ERR)).child(e.to_string())),
            Ok(changes) => {
                let draft = self.draft_rules(cx);
                let active = rules::active_count(&draft);
                review = review.child(div().text_color(rgb(MUTED)).child(format!("{total} replacements · {} files", changes.len())));
                if total == 0 {
                    let reason = if active == 0 { "Enter text in Find." }
                    else if changes.is_empty() { "No file selected." }
                    else if changes.iter().any(|(ix, _, _)| rules::raw_has_match(&self.items[*ix].working, &draft)) { "Match protected or unchanged." }
                    else { "No matching text." };
                    review = review.child(div().text_color(rgb(WARN)).child(reason));
                }
                for (ix, after, n) in changes.iter().filter(|(_,_,n)| *n > 0).take(8) {
                    let before = &self.items[*ix].working;
                    review = review.child(div().font_weight(FontWeight::BOLD).child(format!("{} · {n}", self.items[*ix].file_name())));
                    // Full before/after for the first changed span; cap review for large files.
                    let mut prefix = 0;
                    for (a,b) in before.chars().zip(after.chars()) { if a!=b {break;} prefix+=a.len_utf8(); }
                    let start = before[..prefix].rfind('\n').map_or(0,|i|i+1);
                    review = review.child(div().text_color(rgb(ERR)).child(format!("− {}", before[start..].chars().take(180).collect::<String>())))
                        .child(div().text_color(rgb(OK)).child(format!("+ {}", after[start..].chars().take(180).collect::<String>())));
                }
            }
        }
        div().id("rules-overlay").absolute().inset_0().occlude().bg(gpui::rgba(0x00000099)).flex().items_center().justify_center()
            .child(div().id("rules-popup").w(px(620.)).max_w_full().max_h_full().overflow_y_scroll().p_4().rounded_lg().border_1().border_color(rgb(BORDER)).bg(rgb(PANEL)).flex().flex_col().gap_3()
                .child(div().flex().items_center().child(div().text_lg().font_weight(FontWeight::BOLD).child("Rules")).child(div().flex_1()).child(button("close-rules","Close",!p.file_dialog_open,false).on_click(cx.listener(|this,_,_,cx| { if !this.popup.as_ref().is_some_and(|p| p.file_dialog_open) { this.popup=None; cx.notify(); } }))))
                .child(div().flex().items_center().gap_2()
                    .child(button("import-rules","Import",!p.file_dialog_open,false).on_click(cx.listener(|this,_,window,cx| this.import_rules(window,cx))))
                    .child(button("export-rules","Export",!p.file_dialog_open && changes.is_ok(),false).on_click(cx.listener(|this,_,_,cx| this.export_rules(cx))))
                    .child(div().flex_1()))
                .child(div().flex().gap_2().pl_6().text_xs().text_color(rgb(MUTED)).child(div().flex_1().child("Find")).child(div().flex_1().child("Replace with")))
                .child(rows)
                .child(div().flex().items_center().gap_2()
                    .child(button("add-rule","+ Add rule",true,false).on_click(cx.listener(|this,_,window,cx| { let row=Self::rule_row(Rule::default(),window,cx); if let Some(p)=this.popup.as_mut(){p.rows.push(row);} cx.notify(); })))
                    .child(button("advanced-rule","Advanced",true,p.advanced).on_click(cx.listener(|this,_,_,cx| { if let Some(p)=this.popup.as_mut(){p.advanced=!p.advanced;} cx.notify(); })))
                    .child(div().flex_1())
                    .child(button("scope-current","Current file",true,!p.all_files).on_click(cx.listener(|this,_,_,cx| { if let Some(p)=this.popup.as_mut(){p.all_files=false;} cx.notify(); })))
                    .child(button("scope-all","All files",true,p.all_files).on_click(cx.listener(|this,_,_,cx| { if let Some(p)=this.popup.as_mut(){p.all_files=true;} cx.notify(); }))))
                .child(div().id("auto-apply-rules").cursor_pointer().text_sm().text_color(rgb(if p.auto_apply { ACCENT } else { MUTED }))
                    .child(if p.auto_apply { "☑ Auto apply to new files" } else { "☐ Auto apply to new files" })
                    .on_click(cx.listener(|this,_,_,cx| { if let Some(p) = this.popup.as_mut() { p.auto_apply = !p.auto_apply; } cx.notify(); })))
                .child(review)
                .when_some(self.notice.clone(), |d, msg| d.child(div().text_xs().text_color(rgb(WARN)).child(msg)))
                .child(div().flex().justify_end().gap_2()
                    .child(button("save-rules","Save rules",!p.file_dialog_open && changes.is_ok(),false).on_click(cx.listener(|this,_,window,cx| this.commit_rules(false,window,cx))))
                    .child(button("apply-rules","Apply rules",!p.file_dialog_open && total>0 && changes.is_ok(),true).on_click(cx.listener(|this,_,window,cx| this.commit_rules(true,window,cx))))))
    }

    // ---------- rendering ----------

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let item = self.selected_item();
        let has_md = item.and_then(Item::conversion).is_some();
        let failed = matches!(item.map(|i| &i.status), Some(Status::Failed(_)));
        let any_done = self.items.iter().any(|i| i.conversion().is_some());
        div().flex().flex_col().bg(rgb(PANEL)).border_b_1().border_color(rgb(BORDER))
            .child(div().flex().items_center().gap_2().px_3().py_2()
                .child(button("open", "Open files", true, true).on_click(cx.listener(|this, _, _, cx| this.open_files(cx))))
                .child(button("copy", "Copy", has_md, false).on_click(cx.listener(|this, _, _, cx| this.copy(cx))))
                .child(button("save", "Save as", has_md, false).on_click(cx.listener(|this, _, _, cx| this.save_as(cx))))
                .when(failed, |d| d.child(button("retry", "Retry", true, false).on_click(cx.listener(|this, _, _, cx| this.retry(cx)))))
                .child(div().flex_1())
                .child(button("run-rules", "Run rules", has_md && rules::active_count(&self.rule_settings.rules) > 0, false).on_click(cx.listener(|this, _, window, cx| this.run_saved_rules(window, cx))))
                .child(button("rules", "Rules", true, false).on_click(cx.listener(|this, _, window, cx| { this.more_open = false; this.open_rules(window, cx); })))
                .child(button("more", if self.more_open { "Less" } else { "More" }, true, self.more_open).on_click(cx.listener(|this, _, _, cx| { this.more_open = !this.more_open; cx.notify(); }))))
            .when(self.more_open, |d| d.child(div().flex().flex_wrap().items_center().gap_2().px_3().py_2().border_t_1().border_color(rgb(BORDER))
                .child(button("save-all", "Save all", any_done, false).on_click(cx.listener(|this, _, _, cx| this.save_all(cx))))
                .child(button("reveal", "Show in folder", item.is_some_and(|i| i.saved_to.is_some()), false).on_click(cx.listener(|this, _, _, cx| this.reveal(cx))))
                .child(button("clear", if self.confirm_clear { "Discard & clear" } else { "Clear files" }, !self.items.is_empty() && !self.items.iter().any(|i| matches!(i.status, Status::Converting)), false).on_click(cx.listener(|this, _, _, cx| this.clear(cx))))
                .child(div().flex_1())
                .child(button("wrap-lines", "Wrap", has_md, self.wrap_lines).on_click(cx.listener(|this, _, window, cx| {
                    this.wrap_lines = !this.wrap_lines; let wrap = this.wrap_lines;
                    for item in &this.items { if let Some(editor) = &item.editor { editor.update(cx, |state, cx| state.set_soft_wrap(wrap, window, cx)); } }
                    cx.notify();
                })))
                .child(button("redo", "Redo", item.is_some_and(|i| !i.redo.is_empty()), false).on_click(cx.listener(|this, _, window, cx| this.undo_redo(true, window, cx))))
                .child(button("reset", "Restore original", item.is_some_and(|i| i.conversion().is_some_and(|c| c.markdown != i.working)), false).on_click(cx.listener(|this, _, window, cx| {
                    if let Some(ix) = this.selected { if let Some(c) = this.items[ix].conversion() { let original = c.markdown.clone(); this.replace_working(ix, original, window, cx, true); } }
                })))))
    }

    fn render_file_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut col = div()
            .id("files")
            .flex()
            .flex_col()
            .w(px(210.))
            .h_full()
            .overflow_y_scroll()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(BORDER))
            .p_1();

        if self.items.is_empty() {
            col = col.child(div().p_3().text_sm().text_color(rgb(MUTED)).child("No files yet"));
        }

        col = col.child(div().px_2().py_2().text_xs().font_weight(FontWeight::BOLD).text_color(rgb(MUTED)).child(format!("Files ({})", self.items.len())));
        for (ix, item) in self.items.iter().enumerate() {
            let (badge, color): (&str, u32) = match &item.status {
                Status::Converting => ("…", MUTED),
                Status::Done(c) if c.warning.is_some() => ("⚠", WARN),
                Status::Done(_) => ("✓", OK),
                Status::Failed(_) => ("✕", ERR),
            };
            let selected = self.selected == Some(ix);
            col = col.child(
                div()
                    .id(("file", ix))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected, |d| d.bg(rgb(0x35373c)))
                    .hover(|s| s.bg(rgb(0x313338)))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(ix, cx)))
                    .child(div().w(px(14.)).text_color(rgb(color)).child(badge))
                    .child(div().flex_1().truncate().text_sm().child(item.file_name()))
                    .when(item.dirty(), |d| d.child(div().text_color(rgb(WARN)).child("●"))),
            );
        }
        col
    }

    fn render_main(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.selected_item() else {
            return drop_hint().into_any_element();
        };
        match &item.status {
            Status::Converting => {
                let msg = if matches!(self.backend, BackendState::Starting) {
                    "Starting MarkItDown (first start takes a few seconds)…".to_string()
                } else {
                    format!("Converting {}…", item.file_name())
                };
                centered(msg.into(), MUTED).into_any_element()
            }
            Status::Failed(err) => centered(format!("Could not convert {}\n\n{err}", item.file_name()).into(), ERR).into_any_element(),
            Status::Done(c) => div()
                .size_full()
                .flex()
                .flex_col()
                .when_some(c.warning.clone(), |d, warning| {
                    d.child(
                        div()
                            .mx_3()
                            .mt_3()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(WARN))
                            .bg(rgb(0x3a2f1c))
                            .text_color(rgb(WARN))
                            .font_family("Segoe UI")
                            .child(format!("⚠ {warning}")),
                    )
                })
                .child(self.render_editor_toolbar(cx))
                .child(div().flex_1().min_h_0().flex().when(self.mode != Mode::Preview, |d| {
                    d.child(div().flex_1().min_w_0().h_full().flex().flex_col().bg(rgb(BG))
                        .when(self.mode == Mode::Split, |d| d.child(div().px_3().py_1().text_xs().text_color(rgb(MUTED)).border_b_1().border_color(rgb(BORDER)).child("Raw")))
                        .child(div().flex_1().min_h_0().font_family("Consolas")
                            .when_some(item.editor.as_ref(), |d, editor| d.child(Input::new(editor).h_full().appearance(false).disabled(self.popup.is_some())))))
                }).when(self.mode != Mode::Raw, |d| {
                    d.child(div().flex_1().min_w_0().h_full().flex().flex_col().when(self.mode == Mode::Split, |d| d.border_l_1().border_color(rgb(BORDER)).child(div().px_3().py_1().text_xs().text_color(rgb(MUTED)).border_b_1().border_color(rgb(BORDER)).child("Preview"))).child(div().flex_1().min_h_0().child(self.render_preview_list(cx))))
                }))
                .into_any_element(),
        }
    }

    fn render_preview_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        list(
                self.preview.clone(),
                cx.processor(|this, ix: usize, window, cx| match this.preview_lines.get(ix) {
                    Some(PreviewLine::Markdown(md)) => div().px_5().py_1().font_family("Segoe UI")
                        .child(TextView::markdown(("markdown-block", ix), md.clone(), window, cx)).into_any_element(),
                    Some(PreviewLine::Table { table, dir }) => table_renderer::render(table, dir, ix),
                    Some(PreviewLine::Image { path, alt }) => render_image(path.clone(), alt.clone()),
                    Some(PreviewLine::Mixed(segments)) => render_mixed(segments),
                    Some(PreviewLine::Text(line)) => {
                        let heading = line.starts_with('#');
                        div()
                            .px_4()
                            .min_h(px(20.))
                            .when(heading, |d| d.text_color(rgb(ACCENT)).font_weight(FontWeight::BOLD))
                            .child(line.clone())
                            .into_any_element()
                    }
                    None => div().into_any_element(),
                }),
            )
            .size_full()
            .py_3()
    }

    fn status_text(&self) -> SharedString {
        if let Some(notice) = &self.notice {
            return notice.clone();
        }
        if let Some(msg) = self.selected_item().and_then(|i| i.rule_status.as_ref()) { return msg.clone(); }
        match &self.backend {
            BackendState::Starting => "Starting…".into(),
            BackendState::Missing(_) => "MarkItDown not available".into(),
            BackendState::Ready(_) => {
                let done = self.items.iter().filter(|i| i.conversion().is_some()).count();
                format!("{done}/{} ready", self.items.len()).into()
            }
        }
    }
}

impl Render for ConverterView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_editor(window, cx);
        let modal = self.popup.is_some();
        div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .font_family("Segoe UI")
            .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(rgb(0x23293a)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if this.popup.is_none() { this.notice = None; this.add_files(paths.paths().to_vec(), cx); }
            }))
            .child(self.render_toolbar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_file_list(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .font_family("Segoe UI")
                            .text_sm()
                            .child(self.render_main(cx)),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .bg(rgb(PANEL))
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .flex().items_center().gap_2().child(div().flex_1().min_w_0().truncate().child(self.status_text()))
                    .when_some(self.selected_item().filter(|i| i.conversion().is_some()), |d, item| d.child(format!("{} lines · {} words", item.working.split('\n').count(), item.working.split_whitespace().count()))),
            )
            .when(modal, |d| d.child(self.render_rules_popup(cx)))
    }
}

/// Parse top-level Markdown blocks rather than rendering individual source lines.
fn markdown_blocks(source: &str, dir: &Path) -> Vec<PreviewLine> {
    let mut result = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut is_table = false;
    let mut is_html = false;
    let mut is_code = false;
    let mut emit = |text: &str, table: bool, html: bool, code: bool| {
        if text.trim().is_empty() { return; }
        // Handle table blocks BEFORE the legacy inline-image fallback. A table
        // is one AST node, even if every cell contains an image.
        if table {
            let parsed = table_renderer::parse_markdown(text);
            if let Some(table) = parsed {
                result.push(PreviewLine::Table { table, dir: dir.to_path_buf() });
                return;
            }
        }
        if !code && !html && text.contains("![") {
            let lines: Vec<_> = text.lines().map(|l| preview_line(l, dir)).collect();
            result.extend(lines.into_iter().map(|l| match l { PreviewLine::Text(t) => PreviewLine::Markdown(t), other => other }));
        } else {
            result.push(PreviewLine::Markdown(text.to_owned().into()));
        }
    };
    for (event, range) in Parser::new_ext(source, Options::all()).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if depth == 0 {
                    start = range.start;
                    is_table = matches!(&tag, Tag::Table(_));
                    is_html = matches!(&tag, Tag::HtmlBlock);
                    is_code = matches!(&tag, Tag::CodeBlock(_));
                }
                depth += 1;
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 { if let Some(text) = source.get(start..range.end) { emit(text, is_table, is_html, is_code); } }
            }
            _ if depth == 0 => { if let Some(text) = source.get(range) { emit(text, false, false, false); } }
            _ => {}
        }
    }
    result
}

/// Splits a Markdown line on local `![alt](path)` image links.
fn preview_line(line: &str, dir: &Path) -> PreviewLine {
    let mut segments = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find("![") {
        let after = &rest[start + 2..];
        let Some(mid) = after.find("](") else { break };
        let Some(close) = after[mid + 2..].find(')') else { break };
        let alt = &after[..mid];
        let target = &after[mid + 2..mid + 2 + close];
        let path = dir.join(target);
        let local = !target.contains("://") && !target.starts_with("data:") && path.is_file();
        let consumed = start + 2 + mid + 2 + close + 1;
        if local {
            if start > 0 {
                segments.push(Segment::Text(rest[..start].to_owned().into()));
            }
            segments.push(Segment::Image { path, alt: alt.to_owned().into() });
        } else {
            segments.push(Segment::Text(rest[..consumed].to_owned().into()));
        }
        rest = &rest[consumed..];
    }
    if !rest.is_empty() {
        segments.push(Segment::Text(rest.to_owned().into()));
    }

    let images = segments.iter().filter(|s| matches!(s, Segment::Image { .. })).count();
    let only_image = images == 1
        && segments.iter().all(|s| match s {
            Segment::Image { .. } => true,
            Segment::Text(t) => t.trim().is_empty(),
        });
    if images == 0 {
        PreviewLine::Text(line.to_owned().into())
    } else if only_image {
        let Some(Segment::Image { path, alt }) = segments.into_iter().find(|s| matches!(s, Segment::Image { .. })) else {
            unreachable!()
        };
        PreviewLine::Image { path, alt }
    } else {
        PreviewLine::Mixed(segments)
    }
}

fn render_mixed(segments: &[Segment]) -> AnyElement {
    let mut row = div().px_4().py_1().flex().flex_wrap().items_center().gap_x_1().gap_y_1();
    for segment in segments {
        row = match segment {
            Segment::Text(t) => row.child(div().child(t.clone())),
            Segment::Image { path, .. } => row.child(
                img(path.clone())
                    .max_w(px(320.))
                    .max_h(px(200.))
                    .object_fit(ObjectFit::ScaleDown)
                    .rounded_sm()
                    .border_1()
                    .border_color(rgb(BORDER)),
            ),
        };
    }
    row.into_any_element()
}

fn render_image(path: PathBuf, alt: SharedString) -> AnyElement {
    let caption: SharedString = if alt.is_empty() {
        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().into()
    } else {
        alt
    };
    let fallback_caption = caption.clone();
    div()
        .px_4()
        .py_2()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            img(path)
                .max_w(px(720.))
                .max_h(px(480.))
                .object_fit(ObjectFit::ScaleDown)
                .rounded_md()
                .with_fallback(move || {
                    div()
                        .p_2()
                        .border_1()
                        .border_dashed()
                        .border_color(rgb(BORDER))
                        .text_color(rgb(MUTED))
                        .child(format!("[image: {fallback_caption} — preview not supported]"))
                        .into_any_element()
                }),
        )
        .child(div().text_xs().text_color(rgb(MUTED)).child(caption))
        .into_any_element()
}

fn button(id: &'static str, label: &'static str, enabled: bool, primary: bool) -> Stateful<Div> {
    let base = div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_md()
        .text_sm()
        .border_1()
        .border_color(rgb(BORDER));
    if !enabled {
        return base.text_color(rgb(0x5c5f66)).child(label);
    }
    let bg: Hsla = if primary { rgb(ACCENT).into() } else { rgb(0x383a40).into() };
    base.bg(bg)
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.7))
        .child(label)
}

fn centered(text: SharedString, color: u32) -> impl IntoElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .text_color(rgb(color))
        .child(text)
}

fn drop_hint() -> impl IntoElement {
    div().size_full().p_6().child(
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .border_2()
            .border_dashed()
            .border_color(rgb(BORDER))
            .rounded_lg()
            .font_family("Segoe UI")
            .child(div().text_xl().child("Drop files here"))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("Word · PDF · Excel · PowerPoint · Markdown"),
            ),
    )
}

/// `report.pdf` → `report.md`; a source that is already `.md` becomes `name.converted.md`.
fn md_path_for(source: &Path) -> PathBuf {
    let is_md = source
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"));
    if is_md {
        source.with_extension("converted.md")
    } else {
        source.with_extension("md")
    }
}

#[cfg(test)]
mod table_preview_tests {
    use super::*;

    #[test]
    fn table_with_image_is_one_preview_block() {
        let md = "# Heading\n\n| No | Image | Description |\n| --- | --- | --- |\n| 6 | ![](image.png) | **Text** |\n\nAfter";
        let blocks = markdown_blocks(md, Path::new("."));
        assert_eq!(blocks.len(), 3);
        assert!(matches!(blocks.get(1), Some(PreviewLine::Table { .. })));
    }

    #[test]
    fn separate_markdown_tables_remain_separate() {
        let md = "| A | B |\n| --- | --- |\n| Document ID | See Table 1.1 |\n\n**Table 1.1**\n\n| Air | Land |\n| --- | --- |\n| ![](a.png) | ![](b.png) |";
        let blocks = markdown_blocks(md, Path::new("."));
        assert_eq!(blocks.len(), 3);
        assert!(matches!(blocks.first(), Some(PreviewLine::Table { .. })));
        assert!(matches!(blocks.get(2), Some(PreviewLine::Table { .. })));
    }
}
