//! Pure document transformations; no UI or worker dependencies.
use anyhow::{Context, Result};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use regex::{Regex, RegexBuilder};
use std::ops::Range;
use std::sync::OnceLock;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::io::Read;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub enabled: bool,
    pub find: String,
    pub replace: String,
    pub whole_word: bool,
    pub match_case: bool,
    pub regex: bool,
}
impl Default for Rule {
    fn default() -> Self {
        Self { enabled: true, find: String::new(), replace: String::new(), whole_word: false, match_case: false, regex: false }
    }
}

/// Match source-backed prose only. Merge adjacent parser text events before matching
/// so a phrase can span parser token boundaries without crossing Markdown markup.
fn html_prose_ranges(source: &str, offset: usize) -> Vec<(Range<usize>, bool)> {
    let Ok(doc) = roxmltree::Document::parse(source) else { return Vec::new(); };
    let root = doc.root_element();
    if !root.has_tag_name("table") { return Vec::new(); }
    root.descendants().filter(|n| n.is_text()).filter_map(|n| {
        let mut in_cell = false;
        for ancestor in n.ancestors().filter(|a| a.is_element()) {
            match ancestor.tag_name().name() {
                "td" | "th" => in_cell = true,
                "a" | "img" | "code" | "pre" | "script" | "style" => return None,
                _ => {}
            }
        }
        let range = n.range();
        // Skip encoded entities / normalized text rather than corrupt source offsets.
        if !in_cell || source.get(range.clone()) != n.text() { return None; }
        Some((offset+range.start..offset+range.end, true))
    }).collect()
}

fn prose_ranges(source: &str) -> Vec<(Range<usize>, bool)> {
    let mut ranges: Vec<(Range<usize>, bool)> = Vec::new();
    let mut protected = 0usize;
    let mut html_start = None;
    let mut options = Options::all();
    options.remove(Options::ENABLE_SMART_PUNCTUATION);
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Start(Tag::HtmlBlock) => { if protected == 0 { html_start = Some(range.start); } protected += 1; }
            Event::End(TagEnd::HtmlBlock) => {
                protected = protected.saturating_sub(1);
                if let Some(start) = html_start.take() {
                    if let Some(html) = source.get(start..range.end) { ranges.extend(html_prose_ranges(html, start)); }
                }
            }
            Event::Start(Tag::CodeBlock(_) | Tag::Link { .. } | Tag::Image { .. }) => protected += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Link | TagEnd::Image) => protected = protected.saturating_sub(1),
            Event::Text(text) if protected == 0 && source.get(range.clone()) == Some(text.as_ref()) => {
                if let Some((last, false)) = ranges.last_mut() {
                    if last.end == range.start { last.end = range.end; continue; }
                }
                ranges.push((range, false));
            }
            _ => {}
        }
    }
    ranges
}

fn compile(rule: &Rule) -> Result<Regex> {
    let pat = if rule.regex { rule.find.clone() } else { regex::escape(&rule.find) };
    let pat = if rule.whole_word { format!(r"\b(?:{pat})\b") } else { pat };
    Ok(RegexBuilder::new(&pat).case_insensitive(!rule.match_case)
        .size_limit(2 * 1024 * 1024).build()?)
}

/// Each rule sees the previous rule's output. Code, links, images, HTML tags,
/// escaped/entity text and bare URLs are not rewritten. HTML table prose is supported.
pub fn apply(source: &str, rules: &[Rule]) -> Result<(String, usize)> {
    static PROTECTED: OnceLock<Regex> = OnceLock::new();
    let protected = PROTECTED.get_or_init(|| Regex::new(r"(?i)(?:[a-z][a-z0-9+.-]*://|www\.)[^\s<>]+|\\[^\s]").unwrap());
    let mut out = source.to_owned();
    let mut total = 0;
    for (i, rule) in rules.iter().enumerate() {
        if !rule.enabled || rule.find.is_empty() { continue; }
        let re = compile(rule).with_context(|| format!("Rule {}: invalid pattern", i+1))?;
        let mut edits = Vec::new();
        for (range, html) in prose_ranges(&out) {
            let text = &out[range.clone()];
            let blocked: Vec<_> = protected.find_iter(text).map(|m| m.range()).collect();
            for caps in re.captures_iter(text) {
                let Some(m) = caps.get(0) else { continue; };
                if m.is_empty() || blocked.iter().any(|r| r.start < m.end() && m.start() < r.end) { continue; }
                let mut replacement = String::new();
                if rule.regex { caps.expand(&rule.replace, &mut replacement); }
                else { replacement = rule.replace.clone(); }
                if replacement != m.as_str() {
                    if html { replacement = replacement.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', "&#10;").replace('\r', "&#13;"); }
                    edits.push((range.start+m.start()..range.start+m.end(), replacement));
                }
            }
        }
        // Apply source offsets backwards. Parser offsets are UTF-8 byte ranges.
        edits.sort_by_key(|(range, _)| range.start);
        total += edits.len();
        for (range, replacement) in edits.into_iter().rev() { out.replace_range(range, &replacement); }
    }
    Ok((out, total))
}

pub fn active_count(rules: &[Rule]) -> usize {
    rules.iter().filter(|r| r.enabled && !r.find.is_empty()).count()
}

/// Diagnostic only: check raw Markdown for matching patterns even in protected areas.
pub fn raw_has_match(source: &str, rules: &[Rule]) -> bool {
    rules.iter().filter(|r| r.enabled && !r.find.is_empty()).any(|r| {
        compile(r).is_ok_and(|re| re.find_iter(source).any(|m| !m.is_empty()))
    })
}

/// Conservative formatting: normalize line endings and surrounding empty lines only.
/// Internal blank lines, list indentation, trailing hard-break spaces and code are preserved.
pub fn beautify(source: &str) -> String {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let content = normalized.trim_matches('\n');
    if content.is_empty() { String::new() } else { format!("{content}\n") }
}

fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from).unwrap_or_else(|| std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(".config"));
    base.join("MarkItDown").join("rules.json")
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub rules: Vec<Rule>,
    pub auto_apply: bool,
}
impl Default for Settings {
    fn default() -> Self { Self { rules: vec![Rule::default()], auto_apply: true } }
}
#[derive(Deserialize)]
#[serde(untagged)]
enum StoredSettings { Legacy(Vec<Rule>), Current(Settings) }
fn decode_settings(bytes: &[u8]) -> Result<Settings> {
    let settings = match serde_json::from_slice::<StoredSettings>(bytes)? {
        StoredSettings::Legacy(rules) => Settings { rules, auto_apply: true },
        StoredSettings::Current(settings) => settings,
    };
    apply("", &settings.rules)?;
    Ok(settings)
}
pub fn load() -> Result<Settings> {
    let path = config_path();
    if !path.exists() { return Ok(Settings::default()); }
    decode_settings(&std::fs::read(path)?)
}
pub fn save(settings: &Settings) -> Result<()> {
    let path = config_path();
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, serde_json::to_vec_pretty(settings)?)?;
    Ok(())
}

/// Read the portable JSON rule array (independent of app settings). Import is all-or-nothing.
pub fn decode_rules(bytes: &[u8]) -> Result<Vec<Rule>> {
    let entries: Vec<serde_json::Value> = serde_json::from_slice(bytes).context("Expected a JSON array of rules")?;
    for (i, entry) in entries.iter().enumerate() {
        anyhow::ensure!(entry.get("find").and_then(|v| v.as_str()).is_some() && entry.get("replace").and_then(|v| v.as_str()).is_some(), "Rule {} must contain string fields find and replace", i + 1);
    }
    let rules: Vec<Rule> = serde_json::from_value(serde_json::Value::Array(entries))?;
    apply("", &rules)?;
    Ok(rules)
}

pub fn import_file(path: &Path) -> Result<Vec<Rule>> {
    const MAX_BYTES: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() as u64 <= MAX_BYTES, "Rules file exceeds 1 MiB");
    decode_rules(&bytes)
}

pub fn export_file(path: &Path, rules: &[Rule]) -> Result<()> {
    apply("", rules)?;
    let bytes = serde_json::to_vec_pretty(rules)?;
    anyhow::ensure!(bytes.len() <= 1024 * 1024, "Rules file exceeds 1 MiB");
    std::fs::write(path, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn protects_markdown_assets_and_code() {
        let s = "# software\n\nsoftware [software](software.md) ![software](software.png) `software`\n\n```txt\nsoftware\n```\n";
        let r = Rule { find: "software".into(), replace: "application".into(), ..Default::default() };
        let (out,n) = apply(s,&[r]).unwrap();
        assert_eq!(n,2); assert!(out.contains("# application"));
        assert!(out.contains("[software](software.md) ![software](software.png) `software`"));
        assert!(out.contains("```txt\nsoftware\n```"));
    }
    #[test] fn literal_dollar_and_whole_word() {
        let r = Rule { find:"cat".into(), replace:"$1".into(), whole_word:true, ..Default::default() };
        assert_eq!(apply("CAT catalog cat", &[r]).unwrap(), ("$1 catalog $1".into(),2));
    }
    #[test] fn preserves_indentation_and_hard_breaks() {
        assert_eq!(beautify("\n# A\r\n\r\n    code\r\nline  \r\n\r\n"), "# A\n\n    code\nline  \n");
    }
    #[test] fn interchange_preserves_order_and_options() {
        let bytes = br#"[{"find":"foo","replace":"bar","regex":true,"whole_word":true},{"find":"bar","replace":"","enabled":false,"match_case":true}]"#;
        let rules = decode_rules(bytes).unwrap();
        let restored = decode_rules(&serde_json::to_vec(&rules).unwrap()).unwrap();
        assert_eq!(restored[0].find, "foo");
        assert!(restored[0].regex && restored[0].whole_word);
        assert!(!restored[1].enabled && restored[1].match_case);
        assert_eq!(restored[1].replace, "");
    }
    #[test] fn invalid_import_is_rejected() {
        assert!(decode_rules(br#"{}"#).is_err());
        assert!(decode_rules(br#"[{}]"#).is_err());
        assert!(decode_rules(br#"[{"find":"[","replace":"x","regex":true}]"#).is_err());
        assert!(decode_rules(br#"[{"find":"x","replace":5}]"#).is_err());
        assert!(decode_rules(b"[]").unwrap().is_empty());
    }
    #[test] fn document_id_in_heading_table_and_prose() {
        let input = "# Document ID\n\n| Document ID | Value |\n| --- | --- |\n| **Document ID** | 42 |\n\nSee Document ID at https://example.com/Document-ID. `Document ID`";
        let rule = Rule { find: "Document ID".into(), replace: "Record ID".into(), ..Default::default() };
        let (out, n) = apply(input, &[rule]).unwrap();
        assert_eq!(n, 4);
        assert!(out.contains("| **Record ID** | 42 |"));
        assert!(out.contains("https://example.com/Document-ID. `Document ID`"));
    }
    #[test] fn settings_migrate_legacy_and_preserve_auto_toggle() {
        let settings = decode_settings(br#"[{"find":"Document ID","replace":"Record ID"}]"#).unwrap();
        assert!(settings.auto_apply);
        assert_eq!(settings.rules[0].find, "Document ID");
        let settings = Settings { auto_apply: false, ..settings };
        let restored = decode_settings(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert!(!restored.auto_apply);
        assert_eq!(restored.rules[0].replace, "Record ID");
    }
    #[test] fn replaces_html_table_prose_not_attributes_or_code() {
        let input = "<table><tr><td>Document ID</td><td><img src=\"Document ID.png\"/><code>Document ID</code></td><td><table><tr><td>Document ID</td></tr></table></td></tr></table>";
        let rule = Rule { find:"Document ID".into(), replace:"A & B".into(), ..Default::default() };
        let (out, count) = apply(input, &[rule]).unwrap();
        assert_eq!(count, 2);
        assert!(out.contains("<td>A &amp; B</td>"));
        assert!(out.contains("src=\"Document ID.png\"/><code>Document ID</code>"));
    }
    #[test] fn invalid_regex_is_error() {
        let r = Rule { find:"[".into(), regex:true, ..Default::default() };
        assert!(apply("text", &[r]).is_err());
    }
}
