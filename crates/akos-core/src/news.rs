//! X-Legend news API client and safe HTML-to-rich-text parser for native UI rendering.
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

pub const API_URL: &str = "https://web-api.x-legend.com/api/m_api.php";
pub const NEWS_SITE_URL: &str = "https://www.x-legend.com/online/aurakingdom/news.php";

pub fn post_url(nid: &str) -> String {
    format!(
        "https://www.x-legend.com/online/aurakingdom/news_in.php?nid={}",
        nid.trim()
    )
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum NewsCategory {
    Latest,
    Event,
    Update,
    Important,
}

impl NewsCategory {
    pub fn class_param(self) -> &'static str {
        match self {
            Self::Latest => "1100,1200,1300",
            Self::Event => "1100",
            Self::Update => "1200",
            Self::Important => "1300",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Latest => "LATEST",
            Self::Event => "EVENT",
            Self::Update => "UPDATE",
            Self::Important => "IMPORTANT",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewsItem {
    pub idx: String,
    pub category: String,
    pub tag_label: String,
    pub title: String,
    pub opendate: String,
    pub short_date: String,
    pub fallback_content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewsPage {
    pub items: Vec<NewsItem>,
    pub page: u32,
    pub page_max: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewsArticle {
    pub idx: String,
    pub title: String,
    pub html: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArticleBlock {
    Paragraph(Vec<TextSpan>),
    ListItem {
        ordered: bool,
        index: usize,
        spans: Vec<TextSpan>,
    },
    HorizontalRule,
}

/// Strips a JSONP wrapper like `cb({...});` down to the raw JSON object.
pub fn strip_jsonp(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return trimmed;
    }
    if let (Some(start), Some(end)) = (trimmed.find('('), trimmed.rfind(')')) {
        if start < end {
            return trimmed[start + 1..end].trim();
        }
    }
    trimmed
}

fn value_as_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn match_category(raw: &str) -> (&'static str, &'static str) {
    if raw.contains("1200") {
        ("1200", "UPDATE")
    } else if raw.contains("1300") {
        ("1300", "IMPORTANT")
    } else {
        ("1100", "EVENT")
    }
}

pub fn parse_news_list_json(raw: &str, page: u32) -> Result<NewsPage> {
    let json_text = strip_jsonp(raw);
    let root: Value = serde_json::from_str(json_text).context("Invalid news list JSON")?;
    let status = root
        .get("status")
        .map(value_as_string)
        .unwrap_or_default();
    if status != "1" {
        bail!("News API returned status {status:?}");
    }

    let entries: Vec<&Value> = match root.get("data") {
        Some(Value::Array(arr)) => arr.iter().take(7).collect(),
        Some(Value::Object(map)) => map.values().take(7).collect(),
        _ => Vec::new(),
    };

    let mut items = Vec::with_capacity(entries.len());
    for d in entries {
        let idx = d.get("idx").map(value_as_string).unwrap_or_default();
        let class_raw = d.get("class").map(value_as_string).unwrap_or_default();
        let (cat, tag) = match_category(&class_raw);
        let title = d.get("title").map(value_as_string).unwrap_or_default();
        let opendate = d.get("opendate").map(value_as_string).unwrap_or_default();
        let short_date = if opendate.len() >= 10 {
            opendate[5..10].to_string()
        } else {
            opendate.clone()
        };
        let fallback_content = d
            .get("content")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned);

        items.push(NewsItem {
            idx,
            category: cat.to_string(),
            tag_label: tag.to_string(),
            title,
            opendate,
            short_date,
            fallback_content,
        });
    }

    let page_max = root
        .get("pinfo")
        .and_then(|p| p.get("page_max"))
        .and_then(|v| match v {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => s.trim().parse::<u64>().ok(),
            _ => None,
        })
        .unwrap_or(1)
        .max(1) as u32;

    Ok(NewsPage {
        items,
        page,
        page_max,
    })
}

pub fn parse_news_detail_json(raw: &str, nid: &str) -> Result<NewsArticle> {
    let json_text = strip_jsonp(raw);
    let root: Value = serde_json::from_str(json_text).context("Invalid news detail JSON")?;
    let status = root
        .get("status")
        .map(value_as_string)
        .unwrap_or_default();
    if status != "1" {
        bail!("News detail API returned status {status:?}");
    }
    let data = root
        .get("data")
        .ok_or_else(|| anyhow!("News detail response missing data"))?;
    let title = data.get("title").map(value_as_string).unwrap_or_default();
    let html = data
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    Ok(NewsArticle {
        idx: nid.to_string(),
        title,
        html,
        url: post_url(nid),
    })
}

pub fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let ent = &after[..semi];
            if ent.len() <= 10 && !ent.contains(char::is_whitespace) {
                let decoded = match ent {
                    "amp" => Some("&"),
                    "lt" => Some("<"),
                    "gt" => Some(">"),
                    "quot" => Some("\""),
                    "apos" | "#39" => Some("'"),
                    "nbsp" | "ensp" | "emsp" | "thinsp" => Some(" "),
                    "zwj" | "zwnj" => Some(""),
                    // Dashes & quotes
                    "ndash" => Some("\u{2013}"),
                    "mdash" => Some("\u{2014}"),
                    "lsquo" => Some("\u{2018}"),
                    "rsquo" => Some("\u{2019}"),
                    "sbquo" => Some("\u{201a}"),
                    "ldquo" => Some("\u{201c}"),
                    "rdquo" => Some("\u{201d}"),
                    "bdquo" => Some("\u{201e}"),
                    "laquo" => Some("\u{00ab}"),
                    "raquo" => Some("\u{00bb}"),
                    "hellip" => Some("\u{2026}"),
                    // Symbols & punctuation
                    "bull" => Some("\u{2022}"),
                    "middot" => Some("\u{00b7}"),
                    "times" => Some("\u{00d7}"),
                    "divide" => Some("\u{00f7}"),
                    "plusmn" => Some("\u{00b1}"),
                    "deg" => Some("\u{00b0}"),
                    "copy" => Some("\u{00a9}"),
                    "reg" => Some("\u{00ae}"),
                    "trade" => Some("\u{2122}"),
                    "sect" => Some("\u{00a7}"),
                    "para" => Some("\u{00b6}"),
                    "dagger" => Some("\u{2020}"),
                    "Dagger" => Some("\u{2021}"),
                    "permil" => Some("\u{2030}"),
                    "euro" => Some("\u{20ac}"),
                    "pound" => Some("\u{00a3}"),
                    "yen" => Some("\u{00a5}"),
                    "cent" => Some("\u{00a2}"),
                    "rarr" => Some("\u{2192}"),
                    "larr" => Some("\u{2190}"),
                    "uarr" => Some("\u{2191}"),
                    "darr" => Some("\u{2193}"),
                    "hearts" => Some("\u{2665}"),
                    "spades" => Some("\u{2660}"),
                    "clubs" => Some("\u{2663}"),
                    "diams" => Some("\u{2666}"),
                    "tilde" => Some("\u{02dc}"),
                    "circ" => Some("\u{02c6}"),
                    _ => None,
                }
                .map(str::to_owned)
                .or_else(|| {
                    if let Some(hex) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                        u32::from_str_radix(hex, 16)
                            .ok()
                            .and_then(char::from_u32)
                            .map(|c| c.to_string())
                    } else if let Some(dec) = ent.strip_prefix('#') {
                        dec.parse::<u32>()
                            .ok()
                            .and_then(char::from_u32)
                            .map(|c| c.to_string())
                    } else {
                        None
                    }
                });
                if let Some(ch) = decoded {
                    out.push_str(&ch);
                    rest = &after[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn extract_href(attrs: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let idx = lower.find("href=")?;
    let mut val = attrs[idx + 5..].trim_start();
    let raw = if let Some(rest) = val.strip_prefix('"') {
        val = rest;
        val.split('"').next().unwrap_or("")
    } else if let Some(rest) = val.strip_prefix('\'') {
        val = rest;
        val.split('\'').next().unwrap_or("")
    } else {
        val.split_whitespace().next().unwrap_or("")
    };
    let decoded = decode_html_entities(raw.trim());
    if decoded.starts_with("https://") || decoded.starts_with("http://") {
        Some(decoded)
    } else {
        None
    }
}

fn push_text(spans: &mut Vec<TextSpan>, text: &str, bold: bool, italic: bool, link: &Option<String>) {
    if text.is_empty() {
        return;
    }
    let decoded = decode_html_entities(text);
    let mut normalized = String::with_capacity(decoded.len());
    let mut prev_ws = spans
        .last()
        .map(|s| s.text.ends_with(' ') || s.text.ends_with('\n'))
        .unwrap_or(true);
    for ch in decoded.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                normalized.push(' ');
                prev_ws = true;
            }
        } else {
            normalized.push(ch);
            prev_ws = false;
        }
    }
    if normalized.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.bold == bold && last.italic == italic && last.link == *link {
            last.text.push_str(&normalized);
            return;
        }
    }
    spans.push(TextSpan {
        text: normalized,
        bold,
        italic,
        link: link.clone(),
    });
}

fn flush_block(
    blocks: &mut Vec<ArticleBlock>,
    spans: &mut Vec<TextSpan>,
    list_item: Option<(bool, usize)>,
) {
    while let Some(last) = spans.last_mut() {
        let trimmed = last.text.trim_end().len();
        last.text.truncate(trimmed);
        if last.text.is_empty() {
            spans.pop();
        } else {
            break;
        }
    }
    if spans.is_empty() {
        return;
    }
    let taken = std::mem::take(spans);
    if let Some((ordered, index)) = list_item {
        blocks.push(ArticleBlock::ListItem {
            ordered,
            index,
            spans: taken,
        });
    } else {
        blocks.push(ArticleBlock::Paragraph(taken));
    }
}

/// Safely parses article HTML into structured native blocks.
/// Strips `<script>`, `<style>`, `<iframe>`, `<object>`, `<embed>`, and `<img>`.
pub fn parse_article_html(html: &str) -> Vec<ArticleBlock> {
    let mut blocks = Vec::new();
    let mut cur_spans: Vec<TextSpan> = Vec::new();
    let mut bold_depth = 0usize;
    let mut italic_depth = 0usize;
    let mut link_stack: Vec<Option<String>> = Vec::new();
    let mut list_stack: Vec<(bool, usize)> = Vec::new();
    let mut in_list_item: Option<(bool, usize)> = None;
    let mut skip_tag: Option<&'static str> = None;

    let mut rest = html;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            if skip_tag.is_none() {
                let link = link_stack.last().cloned().flatten();
                push_text(&mut cur_spans, rest, bold_depth > 0, italic_depth > 0, &link);
            }
            break;
        };

        if lt > 0 && skip_tag.is_none() {
            let link = link_stack.last().cloned().flatten();
            push_text(
                &mut cur_spans,
                &rest[..lt],
                bold_depth > 0,
                italic_depth > 0,
                &link,
            );
        }

        let after_lt = &rest[lt + 1..];
        let Some(gt) = after_lt.find('>') else {
            break;
        };
        let raw_tag = after_lt[..gt].trim();
        rest = &after_lt[gt + 1..];

        if raw_tag.starts_with('!') {
            continue;
        }
        let closing = raw_tag.starts_with('/');
        let inner = if closing {
            raw_tag[1..].trim()
        } else {
            raw_tag
        };
        let (name_raw, attrs) = match inner.find(char::is_whitespace) {
            Some(i) => (&inner[..i], &inner[i..]),
            None => (inner, ""),
        };
        let name = name_raw.trim_end_matches('/').to_ascii_lowercase();

        if let Some(skip) = skip_tag {
            if closing && name == skip {
                skip_tag = None;
            }
            continue;
        }

        if !closing {
            match name.as_str() {
                "script" => {
                    skip_tag = Some("script");
                    continue;
                }
                "style" => {
                    skip_tag = Some("style");
                    continue;
                }
                "iframe" | "object" | "embed" | "img" => {
                    if !raw_tag.ends_with('/') && name != "img" && name != "embed" {
                        skip_tag = match name.as_str() {
                            "iframe" => Some("iframe"),
                            "object" => Some("object"),
                            _ => None,
                        };
                    }
                    continue;
                }
                "br" => {
                    if !cur_spans.is_empty() {
                        let link = link_stack.last().cloned().flatten();
                        cur_spans.push(TextSpan {
                            text: "\n".to_string(),
                            bold: false,
                            italic: false,
                            link,
                        });
                    }
                }
                "hr" => {
                    flush_block(&mut blocks, &mut cur_spans, in_list_item.take());
                    blocks.push(ArticleBlock::HorizontalRule);
                }
                "p" | "div" => {
                    flush_block(&mut blocks, &mut cur_spans, in_list_item.take());
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush_block(&mut blocks, &mut cur_spans, in_list_item.take());
                    bold_depth += 1;
                }
                "strong" | "b" => bold_depth += 1,
                "em" | "i" => italic_depth += 1,
                "a" => link_stack.push(extract_href(attrs)),
                "ul" => {
                    flush_block(&mut blocks, &mut cur_spans, in_list_item.take());
                    list_stack.push((false, 0));
                }
                "ol" => {
                    flush_block(&mut blocks, &mut cur_spans, in_list_item.take());
                    list_stack.push((true, 0));
                }
                "li" => {
                    flush_block(&mut blocks, &mut cur_spans, in_list_item.take());
                    if let Some((ordered, count)) = list_stack.last_mut() {
                        *count += 1;
                        in_list_item = Some((*ordered, *count));
                    } else {
                        in_list_item = Some((false, 1));
                    }
                }
                _ => {}
            }
        } else {
            match name.as_str() {
                "p" | "div" => flush_block(&mut blocks, &mut cur_spans, in_list_item.take()),
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush_block(&mut blocks, &mut cur_spans, in_list_item.take());
                    bold_depth = bold_depth.saturating_sub(1);
                }
                "strong" | "b" => bold_depth = bold_depth.saturating_sub(1),
                "em" | "i" => italic_depth = italic_depth.saturating_sub(1),
                "a" => {
                    link_stack.pop();
                }
                "li" => flush_block(&mut blocks, &mut cur_spans, in_list_item.take()),
                "ul" | "ol" => {
                    flush_block(&mut blocks, &mut cur_spans, in_list_item.take());
                    list_stack.pop();
                }
                _ => {}
            }
        }
    }

    flush_block(&mut blocks, &mut cur_spans, in_list_item.take());
    blocks
}

fn news_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .build()
}

pub fn fetch_news_list(category: NewsCategory, page: u32) -> Result<NewsPage> {
    let url = format!(
        "{API_URL}?method=plus.get_news_list&app_type=1&appid=2007&class={}&page={}&page_recs=7",
        category.class_param(),
        page.max(1)
    );
    let body = news_agent()
        .get(&url)
        .call()
        .map_err(|e| anyhow!("Could not fetch news list: {e}"))?
        .into_string()
        .context("Failed to read news list response")?;
    parse_news_list_json(&body, page.max(1))
}

pub fn fetch_news_detail(nid: &str) -> Result<NewsArticle> {
    let url = format!(
        "{API_URL}?method=plus.get_news_detail&app_type=1&appid=2007&nid={}",
        nid.trim()
    );
    let body = news_agent()
        .get(&url)
        .call()
        .map_err(|e| anyhow!("Could not fetch news article: {e}"))?
        .into_string()
        .context("Failed to read news detail response")?;
    parse_news_detail_json(&body, nid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_jsonp_handles_wrapped_and_plain() {
        assert_eq!(strip_jsonp(r#"{"status":1}"#), r#"{"status":1}"#);
        assert_eq!(strip_jsonp(r#"cb123({"status":1});"#), r#"{"status":1}"#);
    }

    #[test]
    fn parse_news_list_object_and_array() {
        let obj = r#"news1({
            "status": "1",
            "data": {
                "a": {"idx": 101, "class": "1200", "title": "Patch Note", "opendate": "2026-12-17 10:00:00"},
                "b": {"idx": "102", "class": "1300", "title": "Maintenance", "opendate": "2026-12-18 08:00:00"}
            },
            "pinfo": {"page_max": "12"}
        });"#;
        let p = parse_news_list_json(obj, 1).unwrap();
        assert_eq!(p.page, 1);
        assert_eq!(p.page_max, 12);
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[0].tag_label, "UPDATE");
        assert_eq!(p.items[0].short_date, "12-17");
        assert_eq!(p.items[1].tag_label, "IMPORTANT");
    }

    #[test]
    fn parse_news_detail_ok() {
        let raw = r#"{"status":1,"data":{"title":"Hello","content":"<p>Body</p>"}}"#;
        let art = parse_news_detail_json(raw, "555").unwrap();
        assert_eq!(art.idx, "555");
        assert_eq!(art.title, "Hello");
        assert_eq!(art.html, "<p>Body</p>");
        assert_eq!(
            art.url,
            "https://www.x-legend.com/online/aurakingdom/news_in.php?nid=555"
        );
    }

    #[test]
    fn decode_entities_works() {
        assert_eq!(
            decode_html_entities("A &amp; B &lt;C&gt; &quot;D&#39; &#x2605; &#65; &nbsp;"),
            "A & B <C> \"D' ★ A  "
        );
    }

    #[test]
    fn parse_article_html_blocks_and_safety() {
        let html = r#"
            <script>alert(1)</script>
            <style>.x{color:red}</style>
            <p>Hello <strong>world</strong> &amp; <a href="https://example.com">link</a>!</p>
            <hr>
            <ul><li>First</li><li><em>Second</em></li></ul>
            <ol><li>One</li><li>Two</li></ol>
            <img src="https://example.com/x.png">
        "#;
        let blocks = parse_article_html(html);
        assert_eq!(blocks.len(), 6);

        match &blocks[0] {
            ArticleBlock::Paragraph(spans) => {
                assert!(spans.iter().any(|s| s.bold && s.text.contains("world")));
                assert!(spans
                    .iter()
                    .any(|s| s.link.as_deref() == Some("https://example.com")));
                assert!(!spans.iter().any(|s| s.text.contains("alert")));
            }
            _ => panic!("expected paragraph"),
        }
        assert_eq!(blocks[1], ArticleBlock::HorizontalRule);
        match &blocks[2] {
            ArticleBlock::ListItem { ordered, index, .. } => {
                assert!(!ordered);
                assert_eq!(*index, 1);
            }
            _ => panic!("expected ul item"),
        }
        match &blocks[5] {
            ArticleBlock::ListItem { ordered, index, .. } => {
                assert!(*ordered);
                assert_eq!(*index, 2);
            }
            _ => panic!("expected ol item 2"),
        }
    }

    #[test]
    fn decode_html_entities_named_and_numeric() {
        let raw = "00:00&ndash;23:59 &mdash; &ldquo;hi&rdquo; &rsquo;s &hellip; &bull; 2&times;3 &#39;ok&#39; &#x2192;";
        assert_eq!(
            decode_html_entities(raw),
            "00:00\u{2013}23:59 \u{2014} \u{201c}hi\u{201d} \u{2019}s \u{2026} \u{2022} 2\u{00d7}3 'ok' \u{2192}"
        );
    }
}
