//! The markdown card. Home Assistant evaluates the templates; this module
//! turns the text into a tree and lays it out.
//!
//! The simple HTML that people use in markdown goes into the same tree, so
//! `**bold**` and `<b>bold</b>` are the same thing afterwards.

use crate::canvas::{Canvas, Face, rgb, styled_width};
use crate::cards::{Actions, BORDER, Builder, ROW, TITLE, none, or};
use crate::css;
use crate::format;
use crate::grid::Rect;
use crate::letters;
use crate::mirror;
use crate::store::Feed;
use pulldown_cmark::{Alignment, BlockQuoteKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde_json::{Value, json};
use slint::Color;
use std::ops::Range;

/// Size and line height of normal text.
const TEXT: f32 = 14.0;
const LINE: f32 = 1.6;
const CLOSE: f32 = 16.0 / 14.0;
/// Height of Roboto above and below the baseline, as a share of its size.
const ABOVE: f32 = 0.927;
const BELOW: f32 = 0.244;
const INDENT: f32 = 40.0;

// ----- Tree -----

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Text(String),
    Node(Node),
}

#[derive(Debug, Clone, PartialEq, Default)]
struct Node {
    tag: String,
    attributes: Vec<(String, String)>,
    children: Vec<Part>,
}

impl Node {
    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }

    fn is_block(&self) -> bool {
        matches!(
            self.tag.as_str(),
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "li" | "blockquote" | "pre" | "hr" | "table"
                | "div" | "center" | "ha-alert" | "details" | "summary" | "section" | "article" | "dl" | "dt" | "dd"
        )
    }

    fn nodes<'a>(&'a self, tags: &'a [&str]) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter_map(move |p| match p {
            Part::Node(n) if tags.contains(&n.tag.as_str()) => Some(n),
            _ => None,
        })
    }
}

/// Collects nodes while tags open and close.
struct Tree {
    stack: Vec<Node>,
}

impl Tree {
    fn open(&mut self, tag: &str, attributes: Vec<(String, String)>) {
        // HTML does not need the end of rows, cells and items.
        let (closes, within): (&[&str], &[&str]) = match tag {
            "td" | "th" => (&["td", "th"], &["tr", "table"]),
            "tr" => (&["tr"], &["table"]),
            "li" => (&["li"], &["ul", "ol"]),
            _ => (&[], &[]),
        };
        let open = self.stack.iter().rev().find(|n| closes.contains(&n.tag.as_str()) || within.contains(&n.tag.as_str()));
        if let Some(tag) = open.filter(|n| closes.contains(&n.tag.as_str())).map(|n| n.tag.clone()) {
            self.close(&tag);
        }
        self.stack.push(Node { tag: tag.to_string(), attributes, children: vec![] });
        if matches!(tag, "br" | "hr" | "img" | "input" | "ha-icon") {
            self.close(tag);
        }
    }

    fn close(&mut self, tag: &str) {
        let Some(index) = self.stack.iter().skip(1).rposition(|n| n.tag == tag) else { return };
        while self.stack.len() > index + 1 {
            if let (Some(node), Some(parent)) = (self.stack.pop(), self.stack.last_mut()) {
                parent.children.push(Part::Node(node));
            }
        }
    }

    fn text(&mut self, text: &str) {
        let Some(node) = self.stack.last_mut().filter(|_| !text.is_empty()) else { return };
        match node.children.last_mut() {
            Some(Part::Text(last)) => last.push_str(text),
            _ => node.children.push(Part::Text(text.to_string())),
        }
    }

    /// Reads tags and text.
    fn html(&mut self, mut rest: &str) {
        while let Some(start) = rest.find('<') {
            self.text(&entities(&rest[..start]));
            rest = &rest[start..];
            if let Some(after) = rest.strip_prefix("<!--") {
                rest = after.find("-->").map_or("", |end| &after[end + 3..]);
                continue;
            }
            let name_at = if rest.starts_with("</") { 2 } else { 1 };
            if !rest[name_at..].starts_with(|c: char| c.is_ascii_alphabetic()) {
                self.text("<");
                rest = &rest[1..];
                continue;
            }
            let Some(end) = tag_end(rest) else { return };
            let inner = rest[name_at..end].trim_end_matches('/');
            rest = &rest[end + 1..];
            let split = inner.find(|c: char| c.is_whitespace()).unwrap_or(inner.len());
            let tag = inner[..split].to_ascii_lowercase();
            if name_at == 2 {
                self.close(&tag);
            } else {
                self.open(&tag, attributes(&inner[split..]));
            }
        }
        self.text(&entities(rest));
    }
}

/// Position of the `>` that ends a tag; quotes may contain one.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    text.char_indices().find_map(|(i, c)| match (quote, c) {
        (None, '>') => Some(i),
        (None, '"' | '\'') => {
            quote = Some(c);
            None
        }
        (Some(q), _) if q == c => {
            quote = None;
            None
        }
        _ => None,
    })
}

fn attributes(mut text: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    loop {
        text = text.trim_start();
        let end = text.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(text.len());
        if end == 0 {
            return out;
        }
        let name = text[..end].to_ascii_lowercase();
        text = text[end..].trim_start();
        let mut value = String::new();
        if let Some(rest) = text.strip_prefix('=') {
            let rest = rest.trim_start();
            let (found, after) = match rest.chars().next() {
                Some(q @ ('"' | '\'')) => rest[1..].split_once(q).unwrap_or((&rest[1..], "")),
                _ => rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len())),
            };
            value = entities(found);
            text = after;
        }
        out.push((name, value));
    }
}

pub(crate) fn entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = rest[1..].find(';').filter(|e| *e < 10).and_then(|end| {
            let name = &rest[1..=end];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "deg" => '°',
                "euro" => '€',
                "middot" => '·',
                "ndash" => '–',
                "mdash" => '—',
                "hellip" => '…',
                "copy" => '©',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end + 2))
        });
        let (c, length) = known.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[length..];
    }
    out + rest
}

fn parse(text: &str) -> Vec<Part> {
    parse_lines(text, true)
}

/// `breaks` starts a new line wherever the text does.
fn parse_lines(text: &str, breaks: bool) -> Vec<Part> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_GFM;
    let mut tree = Tree { stack: vec![Node::default()] };
    let mut alignments: Vec<Alignment> = vec![];
    let mut column = 0;
    let mut head = false;
    let one = |name: &str, value: &str| vec![(name.to_string(), value.to_string())];
    for event in Parser::new_ext(text, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => tree.open("p", vec![]),
                Tag::Heading { level, .. } => tree.open(heading(level), vec![]),
                Tag::BlockQuote(None) => tree.open("blockquote", vec![]),
                Tag::BlockQuote(Some(kind)) => {
                    let kind = match kind {
                        BlockQuoteKind::Note | BlockQuoteKind::Important => "info",
                        BlockQuoteKind::Tip => "success",
                        BlockQuoteKind::Warning => "warning",
                        BlockQuoteKind::Caution => "error",
                    };
                    tree.open("ha-alert", one("alert-type", kind));
                }
                Tag::CodeBlock(_) => tree.open("pre", vec![]),
                Tag::List(None) => tree.open("ul", vec![]),
                Tag::List(Some(first)) => tree.open("ol", one("start", &first.to_string())),
                Tag::Item => tree.open("li", vec![]),
                Tag::Table(list) => {
                    alignments = list;
                    tree.open("table", vec![]);
                }
                Tag::TableHead | Tag::TableRow => {
                    head = matches!(tag, Tag::TableHead);
                    column = 0;
                    tree.open("tr", vec![]);
                }
                Tag::TableCell => {
                    let align = match alignments.get(column) {
                        Some(Alignment::Center) => one("align", "center"),
                        Some(Alignment::Right) => one("align", "right"),
                        _ => vec![],
                    };
                    column += 1;
                    // Headings of a table are always at the start.
                    tree.open(if head { "th" } else { "td" }, if head { vec![] } else { align });
                }
                Tag::Emphasis => tree.open("em", vec![]),
                Tag::Strong => tree.open("strong", vec![]),
                Tag::Strikethrough => tree.open("del", vec![]),
                Tag::Link { dest_url, .. } => tree.open("a", one("href", &dest_url)),
                // The description of an image follows as text and is not shown.
                Tag::Image { dest_url, .. } => {
                    tree.open("img", one("src", &dest_url));
                    tree.open("alt", vec![]);
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => tree.close("p"),
                TagEnd::Heading(level) => tree.close(heading(level)),
                TagEnd::BlockQuote(None) => tree.close("blockquote"),
                TagEnd::BlockQuote(Some(_)) => tree.close("ha-alert"),
                TagEnd::CodeBlock => tree.close("pre"),
                TagEnd::List(ordered) => tree.close(if ordered { "ol" } else { "ul" }),
                TagEnd::Item => tree.close("li"),
                TagEnd::Table => tree.close("table"),
                TagEnd::TableHead | TagEnd::TableRow => tree.close("tr"),
                TagEnd::TableCell => tree.close(if head { "th" } else { "td" }),
                TagEnd::Emphasis => tree.close("em"),
                TagEnd::Strong => tree.close("strong"),
                TagEnd::Strikethrough => tree.close("del"),
                TagEnd::Link => tree.close("a"),
                TagEnd::Image => tree.close("alt"),
                _ => {}
            },
            Event::Text(text) => tree.text(&text),
            Event::Code(text) => {
                tree.open("code", vec![]);
                tree.text(&text);
                tree.close("code");
            }
            Event::Html(html) | Event::InlineHtml(html) => tree.html(&html),
            // The card shows every line break of the text.
            Event::SoftBreak if !breaks => tree.text(" "),
            Event::SoftBreak | Event::HardBreak => tree.open("br", vec![]),
            Event::Rule => tree.open("hr", vec![]),
            Event::TaskListMarker(done) => {
                tree.open("input", if done { one("checked", "") } else { vec![] });
            }
            _ => {}
        }
    }
    while tree.stack.len() > 1 {
        let tag = tree.stack[tree.stack.len() - 1].tag.clone();
        tree.close(&tag);
    }
    tree.stack.pop().map(|n| n.children).unwrap_or_default()
}

fn heading(level: HeadingLevel) -> &'static str {
    ["h1", "h2", "h3", "h4", "h5", "h6"][level as usize - 1]
}

// ----- Layout -----

/// How a piece of text looks.
#[derive(Debug, Clone, PartialEq)]
struct Look {
    size: f32,
    /// Line height as a share of the size.
    line: f32,
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    underline: bool,
    color: Color,
    link: Option<String>,
    /// Position of a line in its area: 0 left, 0.5 centre, 1 right.
    align: f32,
}

impl Look {
    fn face(&self) -> Face {
        match (self.code, self.bold, self.italic) {
            (true, ..) => Face::Mono,
            (_, true, true) => Face::BoldItalic,
            (_, true, false) => Face::Bold,
            (_, false, true) => Face::Italic,
            _ => Face::Regular,
        }
    }

    fn width(&self, text: &str) -> f32 {
        styled_width(text, self.size, self.face())
    }

    fn below(&self) -> f32 {
        (self.size * self.line - (ABOVE + BELOW) * self.size) / 2.0 + BELOW * self.size
    }
}

enum Piece {
    Word(String, Look),
    Space(Look),
    /// A place within a text where a line can end.
    Joint,
    Break,
    Icon(String, Look),
    Check(bool),
    Image { source: String, w: f32, h: f32, link: Option<String> },
}

/// What a card consists of, relative to its upper left corner.
#[derive(Default)]
struct Page {
    canvas: Canvas,
    links: Vec<(Rect, String)>,
    images: Vec<(Rect, String, Option<String>)>,
}

/// Where a shortened text ends.
struct End {
    y: f32,
    labels: usize,
    shapes: usize,
    more: bool,
}

struct Layout<'a, 'b> {
    builder: &'a Builder<'b>,
    page: Page,
    /// How many lines are still shown, if not all of them.
    left: Option<usize>,
    end: Option<End>,
    /// Inside something that is written from the left in all languages.
    kept: bool,
}

fn own_margin(tag: &str) -> f32 {
    match tag {
        "h1" => 0.67 * 28.0,
        "h2" => 0.83 * 20.0,
        "h3" => 1.17 * TEXT,
        "h4" => 1.33 * TEXT,
        "h5" => 1.67 * 0.83 * TEXT,
        "h6" => 2.33 * 0.67 * TEXT,
        "p" | "ul" | "ol" | "blockquote" | "pre" | "dl" => TEXT,
        "hr" => 16.0,
        "ha-alert" => 4.0,
        _ => 0.0,
    }
}

fn is_blank(part: &Part) -> bool {
    matches!(part, Part::Text(t) if t.trim().is_empty())
}

/// Margins above and below. The margins of nested blocks fall together.
fn margins(node: &Node, own: f32) -> (f32, f32) {
    let closed = matches!(node.tag.as_str(), "pre" | "ha-alert" | "table" | "hr");
    let nested = |part: Option<&Part>| match part {
        Some(Part::Node(n)) if n.is_block() && !closed => {
            let inner = node.tag == "li" && matches!(n.tag.as_str(), "ul" | "ol");
            Some(margins(n, if inner { 0.0 } else { own_margin(&n.tag) }))
        }
        _ => None,
    };
    let first = nested(node.children.iter().find(|p| !is_blank(p)));
    let last = nested(node.children.iter().rev().find(|p| !is_blank(p)));
    (own.max(first.map_or(0.0, |m| m.0)), own.max(last.map_or(0.0, |m| m.1)))
}

impl Layout<'_, '_> {
    fn look(&self, node: &Node, look: &Look) -> Look {
        let mut look = look.clone();
        let palette = &self.builder.palette;
        match node.tag.as_str() {
            "b" | "strong" | "th" | "dt" => look.bold = true,
            "i" | "em" | "cite" => look.italic = true,
            "s" | "del" | "strike" => look.strike = true,
            "u" | "ins" => look.underline = true,
            "small" => look.size *= 0.83,
            "big" => look.size *= 1.2,
            "code" | "kbd" | "tt" => {
                look.code = true;
                look.size = 12.0;
            }
            "center" => look.align = 0.5,
            "a" => {
                look.link = node.attribute("href").map(str::to_string);
                look.color = rgb(0x009ac7);
                look.underline = true;
            }
            "font" => {
                if let Some(size) = node.attribute("size").and_then(|s| s.parse::<usize>().ok()) {
                    look.size = [10.0, 13.0, 16.0, 18.0, 24.0, 32.0, 48.0][size.clamp(1, 7) - 1];
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                look.size = match node.tag.as_str() {
                    "h1" => 28.0,
                    "h2" => 20.0,
                    "h3" => 1.17 * TEXT,
                    "h4" => TEXT,
                    "h5" => 0.83 * TEXT,
                    _ => 0.67 * TEXT,
                };
                look.bold = true;
                look.line = ABOVE + BELOW;
            }
            _ => {}
        }
        if let Some(color) = node.attribute("color").and_then(|c| css::color(c, palette)) {
            look.color = color;
        }
        match node.attribute("align") {
            Some("center" | "middle") => look.align = 0.5,
            Some("right") => look.align = 1.0,
            Some("left") => look.align = 0.0,
            _ => {}
        }
        look
    }

    /// Lays out blocks and text below each other. Returns the lower end.
    /// `outer` is set for the card itself, whose first and last margin is 0.
    fn flow(&mut self, parts: &[Part], x: f32, mut y: f32, w: f32, look: &Look, outer: bool, depth: usize) -> f32 {
        let last = parts.iter().rposition(|p| !is_blank(p)).unwrap_or(0);
        let mut below: Option<f32> = None;
        let mut index = 0;
        while index < parts.len() {
            let block = |p: &Part| matches!(p, Part::Node(n) if n.is_block());
            if !block(&parts[index]) {
                let end = parts[index..].iter().position(block).map_or(parts.len(), |n| index + n);
                let run = &parts[index..end];
                if !run.iter().all(is_blank) {
                    y += below.unwrap_or(0.0);
                    let mut pieces = vec![];
                    self.collect(run, look, w, &mut pieces);
                    y = self.lines(pieces, x, y, w, look);
                    below = Some(0.0);
                }
                index = end;
                continue;
            }
            if let Part::Node(node) = &parts[index] {
                // Lists within lists have no margin of their own.
                let nested = depth > 0 && matches!(node.tag.as_str(), "ul" | "ol");
                let own = match (self.left, node.tag.as_str()) {
                    _ if nested => 0.0,
                    (Some(_), "p") => 0.0,
                    (Some(_), _) => own_margin(&node.tag) * look.size / TEXT,
                    _ => own_margin(&node.tag),
                };
                let (above, _) = margins(node, if outer && below.is_none() { 0.0 } else { own });
                let (_, after) = margins(node, if outer && index == last { 0.0 } else { own });
                match below {
                    Some(margin) => y += margin.max(above),
                    None if outer => y += above,
                    None => {}
                }
                y = self.block(node, x, y, w, look, depth);
                below = Some(after);
                if outer && index == last {
                    y += after;
                }
            }
            index += 1;
        }
        y
    }

    fn rectangle(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
        let shape = if r > 0.0 {
            format!(
                "M {:.2} {y:.2} h {:.2} a {r} {r} 0 0 1 {r} {r} v {:.2} a {r} {r} 0 0 1 -{r} {r} h -{:.2} a {r} {r} 0 0 1 -{r} -{r} v -{:.2} a {r} {r} 0 0 1 {r} -{r} Z",
                x + r, w - 2.0 * r, h - 2.0 * r, w - 2.0 * r, h - 2.0 * r
            )
        } else {
            format!("M {x:.2} {y:.2} h {w:.2} v {h:.2} h -{w:.2} Z")
        };
        self.page.canvas.fill(shape, color);
    }

    fn block(&mut self, node: &Node, x: f32, y: f32, w: f32, look: &Look, depth: usize) -> f32 {
        let palette = self.builder.palette;
        let inner = self.look(node, look);
        match node.tag.as_str() {
            "hr" => {
                self.rectangle(x, y, w, 1.0, 0.0, palette.divider);
                y + 1.0
            }
            "ul" | "ol" => {
                let mut number = node.attribute("start").and_then(|s| s.parse().ok()).unwrap_or(1);
                let mut y = y;
                let mut below: Option<f32> = None;
                for item in node.nodes(&["li"]) {
                    let (above, after) = margins(item, 0.0);
                    y += below.map_or(0.0, |b| b.max(above));
                    below = Some(after);
                    self.marker(item, x + INDENT, y, &inner, (node.tag == "ol").then_some(number), depth);
                    number += 1;
                    let end = self.flow(&item.children, x + INDENT, y, (w - INDENT).max(20.0), &inner, false, depth + 1);
                    y = end.max(y + inner.size * inner.line);
                }
                y
            }
            "blockquote" => {
                let end = self.flow(&node.children, x + 4.0 + TEXT, y, (w - 4.0 - 2.0 * TEXT).max(20.0), &inner, false, depth);
                self.rectangle(x, y, 4.0, end - y, 0.0, palette.divider);
                end
            }
            "pre" => {
                let text: String = plain(&node.children);
                let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
                let line = TEXT * 1.2;
                let h = 32.0 + line * lines.len() as f32;
                self.rectangle(x, y, w, h, 4.0, palette.background);
                let code = Look { code: true, size: 12.0, ..inner };
                for (index, text) in lines.into_iter().enumerate() {
                    // Long lines are cut off; they do not wrap.
                    let fitting = ((w - 32.0) / code.width("0")).max(1.0) as usize;
                    let text: String = text.replace('\t', "    ").chars().take(fitting).collect();
                    if !text.trim().is_empty() {
                        self.page.canvas.styled(&text, x + 16.0, y + 16.0 + line * (index as f32 + 0.5), 12.0, code.color, Face::Mono);
                    }
                }
                y + h
            }
            "table" => self.table(node, x, y, w, &inner, depth),
            "ha-alert" => self.alert(node, x, y, w, &inner, depth),
            "summary" => {
                let mut children = vec![Part::Text("▾ ".into())];
                children.extend(node.children.iter().cloned());
                self.flow(&children, x, y, w, &inner, false, depth)
            }
            "dd" => self.flow(&node.children, x + INDENT, y, (w - INDENT).max(20.0), &inner, false, depth),
            _ => self.flow(&node.children, x, y, w, &inner, false, depth),
        }
    }

    fn marker(&mut self, item: &Node, x: f32, y: f32, look: &Look, number: Option<u64>, depth: usize) {
        let checks = |parts: &[Part]| {
            matches!(parts.iter().find(|p| !is_blank(p)), Some(Part::Node(n)) if n.tag == "input")
        };
        let loose = item.nodes(&["p"]).next().is_some_and(|p| checks(&p.children));
        if checks(&item.children) || loose {
            return;
        }
        let middle = y + look.size * look.line / 2.0;
        if let Some(number) = number {
            let text = format!("{number}.");
            let w = look.width(&text);
            self.page.canvas.styled(&text, x - 4.0 - w, middle, look.size, look.color, look.face());
            return;
        }
        let (cx, r) = (x - 13.4, 2.0);
        let circle = format!("M {:.2} {middle:.2} a {r} {r} 0 0 1 {} 0 a {r} {r} 0 0 1 -{1} 0 Z", cx - r, 2.0 * r);
        match depth {
            0 => self.page.canvas.fill(circle, look.color),
            1 => self.page.canvas.stroke(circle, look.color, 1.0),
            _ => self.rectangle(cx - r, middle - r, 2.0 * r, 2.0 * r, 0.0, look.color),
        }
    }

    fn alert(&mut self, node: &Node, x: f32, y: f32, w: f32, look: &Look, depth: usize) -> f32 {
        let (color, icon) = match node.attribute("alert-type") {
            Some("warning") => (rgb(0xffa600), "mdi:alert-outline"),
            Some("error") => (rgb(0xdb4437), "mdi:alert-circle-outline"),
            Some("success") => (rgb(0x43a047), "mdi:checkbox-marked-circle-outline"),
            _ => (rgb(0x039be5), "mdi:information-outline"),
        };
        let title = node.attribute("title").filter(|t| !t.is_empty());
        let look = Look { line: ABOVE + BELOW, ..look.clone() };
        let left = x + 40.0;
        let room = (w - 56.0).max(20.0);
        // As in the original, only the title decides about the direction.
        let kept = !self.kept && self.builder.mirrored() && !title.is_some_and(mirror::from_right);
        let before = (self.page.canvas.mark(), self.page.links.len(), self.page.images.len());
        self.kept |= kept;
        // The background is below the text, but its height is known only later.
        let slot = self.page.canvas.shapes.len();
        let start = self.page.canvas.labels.len();
        let mut end = y + 8.0;
        if let Some(title) = title {
            let bold = Look { bold: true, ..look.clone() };
            end = self.flow(&[Part::Text(title.to_string())], left, end + 2.0, room, &bold, false, depth);
        }
        end = self.flow(&node.children, left, end, room, &look, false, depth);
        let h = (end - y + 8.0).max(40.0);
        if title.is_none() && end - y + 8.0 < 40.0 {
            // One line of text is centred beside the icon.
            let shift = (40.0 - (end - y + 8.0)) / 2.0;
            // The original keeps the text at the centre of the box.
            for label in &mut self.page.canvas.labels[start..] {
                label.y += shift;
            }
        }
        self.rectangle(x, y, w, h, 4.0, color.with_alpha(0.12));
        if let Some(back) = self.page.canvas.shapes.pop() {
            self.page.canvas.shapes.insert(slot, back);
        }
        let middle = if title.is_some() { y + 20.0 } else { y + h / 2.0 };
        self.page.canvas.icon(&format::glyph(icon), x + 20.0, middle, 24.0, color);
        if kept {
            self.kept = false;
            self.page.canvas.keep(before.0, Rect { x, y, w, h });
            let turn = |place: &mut Rect| place.x = 2.0 * x + w - place.x - place.w;
            self.page.links[before.1..].iter_mut().for_each(|l| turn(&mut l.0));
            self.page.images[before.2..].iter_mut().for_each(|i| turn(&mut i.0));
        }
        y + h
    }

    fn table(&mut self, node: &Node, x: f32, y: f32, w: f32, look: &Look, depth: usize) -> f32 {
        const PAD: (f32, f32) = (7.0, 3.5);
        let mut rows: Vec<&Node> = vec![];
        for part in node.nodes(&["tr", "thead", "tbody", "tfoot"]) {
            if part.tag == "tr" { rows.push(part) } else { rows.extend(part.nodes(&["tr"])) }
        }
        let cells: Vec<Vec<&Node>> = rows.iter().map(|r| r.nodes(&["td", "th"]).collect()).collect();
        let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return y;
        }
        // Widest line and longest word of every column.
        let mut wide = vec![0.0f32; columns];
        let mut narrow = vec![0.0f32; columns];
        for row in &cells {
            for (index, cell) in row.iter().enumerate() {
                let mut pieces = vec![];
                let look = self.look(cell, look);
                self.collect(&cell.children, &look, w, &mut pieces);
                let (all, word) = extent(&pieces);
                wide[index] = wide[index].max(all + 2.0 * PAD.0 + 1.0);
                narrow[index] = narrow[index].max(word + 2.0 * PAD.0 + 1.0);
            }
        }
        let (most, least): (f32, f32) = (wide.iter().sum(), narrow.iter().sum());
        let share = if most + 1.0 <= w { 1.0 } else { ((w - 1.0 - least) / (most - least).max(1.0)).clamp(0.0, 1.0) };
        let mut widths: Vec<f32> = wide.iter().zip(&narrow).map(|(a, b)| b + (a - b) * share).collect();
        if widths.iter().sum::<f32>() + 1.0 > w {
            // Even the longest words do not fit. The widest columns give way.
            let mut sorted = widths.clone();
            sorted.sort_by(f32::total_cmp);
            let mut room = w - 1.0;
            let mut limit = room / columns as f32;
            for (index, v) in sorted.iter().enumerate() {
                limit = room / (columns - index) as f32;
                if *v > limit {
                    break;
                }
                room -= v;
            }
            widths.iter_mut().for_each(|v| *v = v.min(limit));
        }
        let palette = self.builder.palette;
        let framed = node.attribute("role") != Some("presentation") || node.attribute("border").is_some_and(|b| b != "0");
        let (left, mut y, top) = (x, y, y);
        let right = left + widths.iter().sum::<f32>();
        let mut lines = format!("M {left:.1} {:.1} H {:.1} ", y + 0.5, right + 1.0);
        for row in &cells {
            let mut ends = vec![];
            let mut at = left;
            for (cell, width) in row.iter().zip(&widths) {
                let look = self.look(cell, look);
                let marks = (self.page.canvas.labels.len(), self.page.canvas.shapes.len(), self.page.links.len(), self.page.images.len());
                let start = y + 1.0 + PAD.1;
                let room = (width - 1.0 - 2.0 * PAD.0).max(8.0);
                let end = self.flow(&cell.children, at + 1.0 + PAD.0, start, room + 0.5, &look, false, depth);
                ends.push((marks, (end - start).max(look.size * look.line)));
                at += width;
            }
            let tallest = ends.iter().map(|e| e.1).fold(look.size * look.line, f32::max);
            // Cells are centred vertically. Only text is moved, which is what differs in practice.
            for (index, (marks, h)) in ends.iter().enumerate() {
                let until = ends.get(index + 1).map_or(self.page.canvas.labels.len(), |e| e.0.0);
                for label in &mut self.page.canvas.labels[marks.0..until] {
                    label.y += (tallest - h) / 2.0;
                }
            }
            y += 1.0 + 2.0 * PAD.1 + tallest;
            lines += &format!("M {left:.1} {:.1} H {:.1} ", y + 0.5, right + 1.0);
        }
        let mut at = left;
        for width in std::iter::once(0.0).chain(widths) {
            at += width;
            lines += &format!("M {:.1} {top:.1} V {:.1} ", at + 0.5, y + 1.0);
        }
        if framed {
            self.page.canvas.stroke(lines, palette.divider, 1.0);
        }
        y + 1.0
    }

    // ----- Text within a line -----

    fn collect(&self, parts: &[Part], look: &Look, room: f32, out: &mut Vec<Piece>) {
        for part in parts {
            let node = match part {
                Part::Text(text) => {
                    for (index, word) in text.split([' ', '\n', '\t', '\r']).enumerate() {
                        if index > 0 && !matches!(out.last(), Some(Piece::Space(_)) | None) {
                            out.push(Piece::Space(look.clone()));
                        }
                        if letters::foreign(word) {
                            for (index, part) in letters::parts(word).into_iter().enumerate() {
                                out.extend((index > 0).then_some(Piece::Joint));
                                out.push(Piece::Word(part.to_string(), look.clone()));
                            }
                        } else if !word.is_empty() {
                            out.push(Piece::Word(word.to_string(), look.clone()));
                        }
                    }
                    continue;
                }
                Part::Node(node) => node,
            };
            match node.tag.as_str() {
                "br" => out.push(Piece::Break),
                "ha-icon" => out.push(Piece::Icon(node.attribute("icon").unwrap_or("").to_string(), look.clone())),
                "input" => {
                    out.push(Piece::Check(node.attribute("checked").is_some()));
                    out.push(Piece::Space(look.clone()));
                }
                "img" => {
                    let source = node.attribute("src").unwrap_or("").to_string();
                    let pixels = |name| node.attribute(name).and_then(|v| v.trim_end_matches("px").parse::<f32>().ok());
                    let percent = node.attribute("width").and_then(|v| v.strip_suffix('%')?.parse::<f32>().ok());
                    let (natural, aspect) = self.builder.image_size(&source).unwrap_or((0.0, 0.0));
                    let wanted = percent.map(|p| p / 100.0 * room).or_else(|| pixels("width"));
                    let wanted = wanted.or_else(|| pixels("height").filter(|_| aspect > 0.0).map(|h| h / aspect));
                    let w = wanted.unwrap_or(natural).min(room);
                    // An image that is still loading asks for its size first.
                    let h = pixels("height").unwrap_or(w * aspect);
                    out.push(Piece::Image { source, w, h, link: look.link.clone() });
                }
                // Nothing here runs scripts; they are only not shown.
                "script" | "style" | "alt" | "ha-qr-code" | "ha-svg-icon" | "video" | "audio" | "iframe" => {}
                _ => self.collect(&node.children, &self.look(node, look), room, out),
            }
        }
    }

    /// Breaks pieces into lines and draws them. Returns the lower end.
    fn lines(&mut self, pieces: Vec<Piece>, x: f32, mut y: f32, w: f32, base: &Look) -> f32 {
        // Words are only separated at spaces, so `**a**,` stays together.
        let mut groups: Vec<Vec<Piece>> = vec![vec![]];
        for piece in pieces {
            match piece {
                Piece::Space(_) | Piece::Break => {
                    groups.push(vec![piece]);
                    groups.push(vec![]);
                }
                Piece::Joint => groups.push(vec![]),
                Piece::Word(text, look) if look.width(&text) > w => {
                    // A word that is wider than the card is broken anywhere.
                    let mut line = String::new();
                    for letter in letters::graphemes(&text) {
                        let before = line.len();
                        line.push_str(letter);
                        if look.width(&line) > w && before > 0 {
                            line.truncate(before);
                            groups.push(vec![Piece::Word(std::mem::replace(&mut line, letter.to_string()), look.clone())]);
                        }
                    }
                    groups.push(vec![Piece::Word(line, look)]);
                }
                other => {
                    if let Some(group) = groups.last_mut() {
                        group.push(other);
                    }
                }
            }
        }
        let mut line: Vec<Piece> = vec![];
        let mut used = 0.0;
        let mut open = false;
        for group in groups {
            match group.first() {
                None => {}
                Some(Piece::Break) => {
                    y = self.line(std::mem::take(&mut line), x, y, w, base);
                    used = 0.0;
                    open = false;
                }
                Some(Piece::Space(_)) if line.is_empty() => {}
                _ => {
                    let size: f32 = group.iter().enumerate().map(|(i, p)| piece_width(p, group.get(i.wrapping_sub(1)), group.get(i + 1))).sum();
                    let space = matches!(group.first(), Some(Piece::Space(_)));
                    if !space && used + size > w + 0.8 && !line.is_empty() {
                        y = self.line(std::mem::take(&mut line), x, y, w, base);
                        used = 0.0;
                    }
                    line.extend(group);
                    used += size;
                    open = true;
                }
            }
        }
        if open && !line.is_empty() {
            y = self.line(line, x, y, w, base);
        }
        y
    }

    fn line(&mut self, mut pieces: Vec<Piece>, x: f32, y: f32, w: f32, base: &Look) -> f32 {
        pieces.retain(|p| !matches!(p, Piece::Joint));
        while matches!(pieces.last(), Some(Piece::Space(_))) {
            pieces.pop();
        }
        // Space above and below the common baseline.
        let mut below = base.below();
        let mut above = base.size * base.line - below;
        for piece in &pieces {
            let (a, b) = match piece {
                Piece::Word(_, look) => (look.size * look.line - look.below(), look.below()),
                Piece::Icon(..) => (15.7, 8.3),
                Piece::Image { h, .. } => (*h, 0.0),
                _ => continue,
            };
            above = above.max(a);
            below = below.max(b);
        }
        let baseline = y + above;
        let widths: Vec<f32> = (0..pieces.len())
            .map(|i| piece_width(&pieces[i], pieces.get(i.wrapping_sub(1)), pieces.get(i + 1)))
            .collect();
        let total: f32 = widths.iter().sum();
        let mut at = x + ((w - total) * base.align).max(0.0);
        if self.builder.mirrored() {
            self.ordered(&pieces, &widths, at, baseline);
            return self.line_end(baseline + below);
        }
        let mut index = 0;
        while index < pieces.len() {
            let look = match &pieces[index] {
                Piece::Word(_, look) | Piece::Space(look) => look.clone(),
                Piece::Icon(name, look) => {
                    self.page.canvas.icon(&format::glyph(name), at + 12.0, baseline - 3.7, 24.0, look.color);
                    at += widths[index];
                    index += 1;
                    continue;
                }
                Piece::Check(done) => {
                    self.check(at, baseline - 11.5, *done);
                    at += widths[index];
                    index += 1;
                    continue;
                }
                Piece::Image { source, w, h, link } => {
                    self.page.images.push((Rect { x: at, y: baseline - h, w: *w, h: *h }, source.clone(), link.clone()));
                    at += widths[index];
                    index += 1;
                    continue;
                }
                Piece::Break | Piece::Joint => {
                    index += 1;
                    continue;
                }
            };
            // Neighbours with the same look become one text, which takes less memory.
            let mut text = String::new();
            let mut width = 0.0;
            while let Some(Piece::Word(_, l) | Piece::Space(l)) = pieces.get(index) {
                if *l != look {
                    break;
                }
                match &pieces[index] {
                    Piece::Word(word, _) => text += word,
                    _ => text.push(' '),
                }
                width += widths[index];
                index += 1;
            }
            self.run(&text, at, baseline, width, &look);
            at += width;
        }
        self.line_end(baseline + below)
    }

    /// The parts of a line on a page that will be turned around, where texts can have both directions.
    fn ordered(&mut self, pieces: &[Piece], widths: &[f32], mut at: f32, baseline: f32) {
        let texts: Vec<Option<&str>> = pieces
            .iter()
            .map(|p| match p {
                Piece::Word(text, _) => Some(text.as_str()),
                Piece::Space(_) => Some(" "),
                _ => None,
            })
            .collect();
        let mut parts = mirror::order(&texts, !self.kept);
        // The first place is the right one, because all of this will be turned around.
        if !self.kept {
            parts.reverse();
        }
        let look_of = |index: usize| match &pieces[index] {
            Piece::Word(_, look) | Piece::Space(look) => Some(look),
            _ => None,
        };
        let mut next = 0;
        while let Some((index, _, back)) = parts.get(next).cloned() {
            let Some(look) = look_of(index) else {
                match &pieces[index] {
                    Piece::Icon(name, look) => self.page.canvas.icon(&format::glyph(name), at + 12.0, baseline - 3.7, 24.0, look.color),
                    Piece::Check(done) => self.check(at, baseline - 11.5, *done),
                    Piece::Image { source, w, h, link } => self.page.images.push((Rect { x: at, y: baseline - h, w: *w, h: *h }, source.clone(), link.clone())),
                    _ => {}
                }
                at += widths[index];
                next += 1;
                continue;
            };
            // Neighbours with the same look and direction become one text.
            let same = |p: &&(usize, Range<usize>, bool)| p.2 == back && look_of(p.0) == Some(look);
            let count = parts[next..].iter().take_while(same).count();
            let run = &parts[next..next + count];
            let width_of = |(index, range, _): &(usize, Range<usize>, bool)| {
                let whole = texts[*index].unwrap_or_default();
                if range.len() == whole.len() { widths[*index] } else { look.width(&whole[range.clone()]) }
            };
            // Spaces at the ends would be left out of the place of the text.
            let blank = |p: &&(usize, Range<usize>, bool)| texts[p.0].unwrap_or_default()[p.1.clone()].trim().is_empty();
            let before = run.iter().take_while(blank).count();
            let after = run[before..].iter().rev().take_while(blank).count();
            for part in &run[..before] {
                at += width_of(part);
            }
            let mut words = run[before..count - after].to_vec();
            let width: f32 = words.iter().map(width_of).sum();
            words.sort_by_key(|(index, range, _)| (*index, range.start));
            let text: String = words.iter().map(|(index, range, _)| &texts[*index].unwrap_or_default()[range.clone()]).collect();
            if !text.is_empty() {
                self.run(&if back { text } else { self.builder.context.store.locale.isolated(text) }, at, baseline, width, look);
            }
            at += width + run[count - after..].iter().map(width_of).sum::<f32>();
            next += count;
        }
    }

    /// Whether something is left out below this line.
    fn line_end(&mut self, y: f32) -> f32 {
        match (&mut self.end, &mut self.left) {
            (Some(end), _) => end.more = true,
            (None, Some(left)) => {
                *left = left.saturating_sub(1);
                if *left == 0 {
                    let canvas = &self.page.canvas;
                    self.end = Some(End { y, labels: canvas.labels.len(), shapes: canvas.shapes.len(), more: false });
                }
            }
            _ => {}
        }
        y
    }

    fn run(&mut self, text: &str, x: f32, baseline: f32, w: f32, look: &Look) {
        let size = look.size;
        let mut left = x;
        if look.code {
            let h = size * (ABOVE + BELOW) + 0.4 * size;
            self.rectangle(x, baseline - ABOVE * size - 0.2 * size, w, h, 4.0, self.builder.palette.background);
            left += 0.4 * size;
        }
        if !text.trim().is_empty() {
            let middle = baseline - (ABOVE - BELOW) / 2.0 * size;
            self.page.canvas.styled(text, left, middle, size, look.color, look.face());
        }
        let stroke = (size / 14.0).max(1.0);
        if look.underline {
            self.rectangle(x, baseline + 1.5, w, stroke, 0.0, look.color);
        }
        if look.strike {
            self.rectangle(x, baseline - 0.29 * size, w, stroke, 0.0, look.color);
        }
        if let Some(link) = &look.link {
            self.page.links.push((Rect { x, y: baseline - size - 6.0, w, h: size + 14.0 }, link.clone()));
        }
    }

    fn check(&mut self, x: f32, y: f32, done: bool) {
        let palette = self.builder.palette;
        self.rectangle(x, y, 13.0, 13.0, 2.0, if done { rgb(0x767676) } else { palette.disabled });
        if done {
            self.page.canvas.stroke(format!("M {:.1} {:.1} l 3 3 l 5 -6", x + 2.5, y + 6.5), palette.card, 2.0);
        }
    }
}

/// Width with the space around code, which is only at its two ends.
fn piece_width(piece: &Piece, before: Option<&Piece>, after: Option<&Piece>) -> f32 {
    let code = |p: Option<&Piece>| matches!(p, Some(Piece::Word(_, l) | Piece::Space(l)) if l.code);
    let (width, look) = match piece {
        Piece::Word(text, look) => (look.width(text), look),
        Piece::Space(look) => (look.width(" "), look),
        Piece::Break | Piece::Joint => return 0.0,
        Piece::Icon(..) => return 24.0,
        Piece::Check(_) => return 16.0,
        Piece::Image { w, .. } => return *w,
    };
    let ends = u8::from(!code(before)) + u8::from(!code(after));
    width + if look.code { 0.4 * look.size * f32::from(ends) } else { 0.0 }
}

/// Width of the longest line, and of the longest word.
fn extent(pieces: &[Piece]) -> (f32, f32) {
    let (mut line, mut word, mut most, mut longest) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for (index, piece) in pieces.iter().enumerate() {
        let w = piece_width(piece, pieces.get(index.wrapping_sub(1)), pieces.get(index + 1));
        match piece {
            Piece::Break => (line, word) = (0.0, 0.0),
            Piece::Joint => word = 0.0,
            Piece::Space(_) => {
                line += w;
                word = 0.0;
            }
            _ => {
                line += w;
                word += w;
            }
        }
        most = most.max(line);
        longest = longest.max(word);
    }
    (most.ceil(), longest.ceil())
}

fn plain(parts: &[Part]) -> String {
    parts
        .iter()
        .map(|p| match p {
            Part::Text(text) => text.clone(),
            Part::Node(node) => plain(&node.children),
        })
        .collect()
}

// ----- Card -----

fn has_template(content: &str) -> bool {
    ["{{", "{%", "{#"].iter().any(|m| content.contains(m))
}

/// Set for texts from elsewhere, which are not templates.
pub(crate) const AS_WRITTEN: &str = "as written";

/// The subscription that a card needs. Text without a template needs none.
pub fn feed(card: &Value) -> Option<Feed> {
    if card[AS_WRITTEN] == true {
        return None;
    }
    has_template(card["content"].as_str()?).then(|| Feed::Template { card: card.to_string() })
}

impl Builder<'_> {
    /// The text to show, or nothing while Home Assistant evaluates it.
    fn markdown_text<'c>(&'c self, card: &'c Value) -> Option<&'c str> {
        match feed(card) {
            Some(Feed::Template { card }) => self.context.store.templates.get(&card).map(String::as_str),
            _ => card["content"].as_str(),
        }
    }

    /// A card can be hidden while its text is empty.
    pub(crate) fn markdown_hidden(&self, card: &Value) -> bool {
        card["show_empty"] == false && self.markdown_text(card).is_some_and(str::is_empty)
    }

    fn markdown_page(&self, card: &Value, w: f32) -> (Page, f32) {
        let text_only = card["text_only"] == true;
        let (side, above, below) = if text_only {
            (4.0, 2.0, 2.0)
        } else if card["title"].is_string() {
            (17.0, 1.0 + TITLE, 17.0)
        } else {
            (17.0, 17.0, 17.0)
        };
        let look = Look {
            size: TEXT,
            // Outside of a card, lines are closer.
            line: if card[AS_WRITTEN] == true { CLOSE } else { LINE },
            bold: false,
            italic: false,
            code: false,
            strike: false,
            underline: false,
            color: self.palette.text,
            link: None,
            align: self.align,
        };
        let mut layout = Layout { builder: self, page: Page::default(), left: None, end: None, kept: false };
        let mut parts = parse(self.markdown_text(card).unwrap_or(""));
        let end = layout.flow(&parts, side, above, w - 2.0 * side, &look, true, 0);
        // The page can be large, and the tree is no longer needed.
        parts.clear();
        (layout.page, end + below)
    }

    /// The first `lines` of a text at `area`, and their height.
    pub(crate) fn brief_text(&self, text: &str, area: Rect, size: f32, lines: usize, color: Color) -> (Canvas, f32) {
        let look = Look {
            size,
            line: LINE,
            bold: false,
            italic: false,
            code: false,
            strike: false,
            underline: false,
            color,
            link: None,
            align: 0.0,
        };
        let mut layout = Layout { builder: self, page: Page::default(), left: Some(lines), end: None, kept: false };
        let mut y = layout.flow(&parse_lines(text, false), area.x, area.y, area.w, &look, true, 0);
        let mut canvas = layout.page.canvas;
        if let Some(end) = layout.end.filter(|end| end.more) {
            canvas.labels.truncate(end.labels);
            canvas.shapes.truncate(end.shapes);
            y = end.y;
            if let Some(last) = canvas.labels.last_mut() {
                let room = area.x + area.w - last.x - styled_width("…", size, Face::Regular);
                let mut short = last.text.to_string();
                while styled_width(&short, last.size, Face::Regular) > room && letters::shorten(&mut short) {}
                last.text = format!("{}…", short.trim_end()).into();
            }
        }
        (canvas, y - area.y)
    }

    pub(crate) fn markdown_height(&self, card: &Value, w: f32) -> f32 {
        self.markdown_page(card, w).1.max(if card["text_only"] == true { 4.0 } else { 32.0 + BORDER })
    }

    pub(crate) fn markdown(&mut self, card: &Value, area: Rect) {
        if !card["content"].is_string() {
            return self.notice(Rect { h: area.h.min(ROW), ..area }, "This card has no content");
        }
        let text_only = card["text_only"] == true;
        let (page, _) = self.markdown_page(card, area.w);
        let actions = Actions {
            entity: card["entity"].as_str().map(str::to_string),
            tap: or(&card["tap_action"], none()),
            hold: or(&card["hold_action"], none()),
            double: card["double_tap_action"].clone(),
            icon_tap: none(),
            icon_hold: none(),
            ..Default::default()
        };
        self.canvas(area, page.canvas, !text_only, 0.0, actions);
        if !text_only && card["title"].is_string() {
            self.title(card, Rect { h: TITLE, ..area }, 20.0);
        }
        let outer = self.clip;
        self.clip = Some(outer.unwrap_or(area));
        let link = |target: String| {
            let action = if target.starts_with('/') {
                json!({"action": "navigate", "navigation_path": target})
            } else {
                json!({"action": "url", "url_path": target})
            };
            Actions { tap: action, hold: none(), icon_tap: none(), icon_hold: none(), ..Default::default() }
        };
        for (place, source, target) in page.images {
            let place = Rect { x: area.x + place.x, y: area.y + place.y, ..place };
            let actions = target.map_or_else(|| link("#".into()), &link);
            let actions = if actions.tap["url_path"] == "#" { Actions { tap: none(), ..actions } } else { actions };
            self.inline_image(&source, place, actions);
        }
        for (place, target) in page.links {
            // Links to a place within the text lead nowhere here.
            if !target.starts_with('#') {
                let place = Rect { x: area.x + place.x, y: area.y + place.y, ..place };
                self.canvas(place, Canvas::default(), false, 0.0, link(target));
            }
        }
        self.clip = outer;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::View;
    use crate::store::Store;
    use crate::{Item, Kind};

    fn build(store: &Store, card: Value, width: f32) -> View {
        let mut card = card;
        card["type"] = "markdown".into();
        Builder::new(store, width, true, 0.0).view(&json!({"cards": [card]}))
    }

    fn labels(item: &Item) -> Vec<crate::Label> {
        use slint::Model;
        item.labels.iter().collect()
    }

    fn texts(content: &str) -> Vec<String> {
        let view = build(&Store::new("en"), json!({"content": content}), 400.0);
        labels(&view.items[0]).into_iter().map(|l| l.text.to_string()).collect()
    }

    #[test]
    fn markdown_and_html_are_the_same() {
        assert_eq!(parse("a **b**"), parse("a <strong>b</strong>"));
        assert_eq!(texts("a **b**, c"), ["a ", "b", ", c"]);
        // Unknown, broken and dangerous HTML does no harm.
        assert_eq!(texts("x <script>alert(1)</script><style>p{}</style> y"), ["x y"]);
        assert_eq!(texts("1 < 2 &amp; 3 &#176; <!-- no --> <foo bar='>'>z</foo>"), ["1 < 2 & 3 ° z"]);
        for broken in ["<", "<b", "</", "</b>", "<table><td>x", "<li>", "**", "| a |\n|--|", "<a href='", "&#xffffffff;"] {
            texts(broken);
        }
    }

    #[test]
    fn long_text_wraps_inside_of_the_card() {
        let long = "word ".repeat(80) + &"x".repeat(300);
        for width in [60.0, 200.0, 500.0] {
            for content in [long.clone(), format!("- {long}"), format!("| a | b |\n|--|--|\n| {long} | c |"), format!("> {long}"), format!("`{long}`")] {
                let view = build(&Store::new("en"), json!({"content": content}), width);
                let card = &view.items[0];
                let right = card.w - 8.0;
                for label in labels(card) {
                    let face = if label.mono { Face::Mono } else { Face::Regular };
                    let end = label.x + styled_width(label.text.trim_end(), label.size, face);
                    assert!(width < 100.0 || end <= right, "{end} is beyond {right}: {}", label.text);
                    assert!(label.y < card.h, "text below the card");
                }
            }
        }
    }

    #[test]
    fn templates_come_from_home_assistant() {
        let mut store = Store::new("en");
        let card = json!({"content": "{{ x }}", "show_empty": false, "type": "markdown"});
        assert_eq!(feed(&json!({"content": "plain"})), None);
        let feed = feed(&card).unwrap();
        // Empty until the answer arrives, then the result, also if it is a number.
        assert!(labels(&build(&store, card.clone(), 400.0).items[0]).is_empty());
        store.apply_feed(feed.clone(), &json!({"result": 42}), 0.0);
        assert_eq!(labels(&build(&store, card.clone(), 400.0).items[0])[0].text, "42");
        store.apply_feed(feed.clone(), &json!({"result": ""}), 0.0);
        assert!(build(&store, card.clone(), 400.0).items.is_empty());
        // Without the right to use templates the text is shown as it is.
        store.apply_feed(feed, &Value::Null, 0.0);
        assert_eq!(labels(&build(&store, card, 400.0).items[0])[0].text, "{{ x }}");
    }

    #[test]
    fn links_open_views() {
        let view = build(&Store::new("en"), json!({"content": "[a](/wall/two) [b](https://example.org) [c](#top)"}), 400.0);
        let taps: Vec<_> = view.actions[1..].iter().map(|a| a.tap["action"].as_str().unwrap()).collect();
        assert_eq!(taps, ["navigate", "url"]);
        assert!(view.items[1].tappable && !view.items[0].tappable);
        assert_eq!(view.items[0].kind, Kind::Canvas);
    }
}
