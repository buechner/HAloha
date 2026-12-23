//! The custom card `button-card` (https://github.com/custom-cards/button-card).
//!
//! Sizes and defaults follow its version 7 (MIT), see NOTICE.md. Scripts are
//! limited to what `script.rs` evaluates. Cards inside of the card and
//! HTML other than icons and line breaks are not supported. Templates are merged
//! before, see `button_templates.rs`.

use crate::action::toggles_by_default;
use crate::canvas::{line_space, Canvas, Face, Palette, fit_styled, styled_width};
use crate::card::{Card, GridSize};
use crate::cards::{Actions, Builder, ROW, flag, none, or};
use crate::client::is_entity_id;
use crate::color;
use crate::css::{self, length};
use crate::format;
use crate::grid::Rect;
use crate::markdown;
use crate::script::{self, Scope};
use crate::store::Entity;
use crate::{Kind, Plate};
use serde_json::{Map, Value, json};
use slint::Color;

pub(crate) struct ButtonCard;

impl Card for ButtonCard {
    fn masonry_size(&self, _ui: &Builder, card: &Value) -> f32 {
        card["card_size"].as_f64().unwrap_or(3.0) as f32
    }

    fn grid_size(&self, card: &Value) -> GridSize {
        if flag(&card["section_mode"], false) {
            GridSize { columns: Some(6), rows: Some(2), ..Default::default() }
        } else {
            GridSize::default()
        }
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        Button::new(ui, card, width).map_or(ROW, |button| button.height())
    }

    fn entities(&self, card: &Value) -> Vec<String> {
        let mut found = vec![];
        script::quoted(card, &mut |text| {
            if is_entity_id(text) {
                found.push(text.to_string());
            }
        });
        found
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        match Button::new(ui, card, area.w) {
            Ok(button) => button.draw(ui, area),
            Err(message) => ui.notice(area, &format!("button-card: {message}")),
        }
    }
}

type Styles = Map<String, Value>;

fn text(styles: &Styles, key: &str) -> Option<String> {
    match styles.get(key)? {
        Value::String(text) => Some(text.trim().trim_end_matches("!important").trim().to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// Look of a text, which its icons share.
#[derive(Clone, Copy)]
struct Look {
    color: Color,
    size: f32,
    face: Face,
}

impl Look {
    fn with(self, styles: &Styles, palette: &Palette) -> Self {
        Self {
            color: text(styles, "color").and_then(|t| css::color(&t, palette)).unwrap_or(self.color),
            size: text(styles, "font-size").and_then(|t| length(&t, self.size, self.size)).unwrap_or(self.size),
            face: match text(styles, "font-weight").as_deref() {
                Some("500") => Face::Medium,
                Some("bold" | "bolder" | "600" | "700" | "800" | "900") => Face::Bold,
                Some(_) => Face::Regular,
                None => self.face,
            },
        }
    }
}

/// Top, right, bottom and left of `padding` or `margin`.
fn edges(styles: &Styles, name: &str, default: [f32; 4], whole: f32, font: f32) -> [f32; 4] {
    let mut out = default;
    if let Some(value) = text(styles, name) {
        let parts: Vec<f32> = value.split_whitespace().map(|p| length(p, whole, font).unwrap_or(0.0)).collect();
        let part = |list: [usize; 4]| list.iter().find_map(|i| parts.get(*i)).copied().unwrap_or(0.0);
        out = [part([0; 4]), part([1, 0, 0, 0]), part([2, 0, 0, 0]), part([3, 1, 0, 0])];
    }
    for (side, value) in ["top", "right", "bottom", "left"].iter().zip(&mut out) {
        if let Some(own) = text(styles, &format!("{name}-{side}")).and_then(|t| length(&t, whole, font)) {
            *value = own;
        }
    }
    out
}

/// Size of a column or row.
#[derive(Clone, Copy)]
enum Track {
    Fraction(f32),
    Fixed(f32),
    Content,
    /// As high as its content, but takes a share of what is left.
    Auto,
}

/// `whole` is what 100 % means, if that is known.
fn tracks(value: &str, whole: Option<f32>, font: f32) -> Vec<Track> {
    let mut out = vec![];
    for part in css::split(value, char::is_whitespace) {
        if let Some((count, inner)) = part.strip_prefix("repeat(").and_then(|p| p.strip_suffix(')')?.split_once(',')) {
            let inner = tracks(inner, whole, font);
            for _ in 0..count.trim().parse::<usize>().unwrap_or(1).min(24) {
                out.extend(&inner);
            }
            continue;
        }
        out.push(match part.strip_suffix("fr").and_then(|n| n.parse().ok()) {
            Some(share) => Track::Fraction(share),
            None if matches!(part, "min-content" | "max-content") => Track::Content,
            None if part.ends_with('%') && whole.is_none() => Track::Auto,
            None => length(part, whole.unwrap_or(0.0), font).map_or(Track::Auto, Track::Fixed),
        });
    }
    out
}

/// Sizes of tracks with the given content, which fill `total` if it is known.
fn sizes(tracks: &[Track], content: &[f32], total: Option<f32>, gap: f32) -> Vec<f32> {
    let shares: f32 = tracks.iter().map(|t| if let Track::Fraction(f) = t { *f } else { 0.0 }).sum();
    let mut out: Vec<f32> = tracks
        .iter()
        .zip(content)
        .map(|(track, content)| match track {
            Track::Fraction(_) => 0.0,
            Track::Fixed(size) => *size,
            _ => *content,
        })
        .collect();
    let rest = total.map(|t| (t - out.iter().sum::<f32>() - gap * tracks.len().saturating_sub(1) as f32).max(0.0));
    if shares > 0.0 {
        let needed = tracks.iter().zip(content).map(|(t, c)| if let Track::Fraction(f) = t && *f > 0.0 { c / f } else { 0.0 });
        let unit = rest.map_or_else(|| needed.fold(0.0, f32::max), |r| r / shares);
        for (size, track) in out.iter_mut().zip(tracks) {
            if let Track::Fraction(share) = track {
                *size = unit * share;
            }
        }
    } else if let Some(rest) = rest {
        let count = tracks.iter().filter(|t| matches!(t, Track::Auto)).count() as f32;
        for (size, _) in out.iter_mut().zip(tracks).filter(|(_, t)| matches!(t, Track::Auto)) {
            *size += rest / count;
        }
    }
    out
}

/// Names of the areas, row by row, from `"a b" "c c"`.
fn areas(value: &str) -> Vec<Vec<String>> {
    value
        .split(['"', '\''])
        .skip(1)
        .step_by(2)
        .map(|row| row.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        .filter(|row| !row.is_empty())
        .collect()
}

enum Piece {
    Text(String),
    /// Glyph, size, colour, and the space at its left and right.
    Icon(String, f32, Color, f32, f32),
}

impl Piece {
    fn width(&self, look: Look) -> f32 {
        match self {
            Piece::Text(text) => styled_width(text, look.size, look.face),
            Piece::Icon(_, size, _, left, right) => size + left + right,
        }
    }
}

/// Lines of a text that may contain `<ha-icon>` and `<br>`.
fn lines(html: &str, look: Look, palette: &Palette) -> Vec<Vec<Piece>> {
    let mut out: Vec<Vec<Piece>> = vec![vec![]];
    let mut rest = html;
    while !rest.is_empty() {
        let tag = rest.starts_with('<').then(|| rest.find('>')).flatten();
        let Some(end) = tag else {
            let end = rest.char_indices().skip(1).find(|(_, c)| *c == '<').map_or(rest.len(), |(at, _)| at);
            let part = &rest[..end];
            rest = &rest[end..];
            // Any number of spaces counts as one.
            let words: Vec<&str> = part.split_ascii_whitespace().collect();
            let space = |at: Option<char>| if at.is_some_and(|c| c.is_ascii_whitespace()) { " " } else { "" };
            let text = match words.is_empty() {
                true => " ".to_string(),
                false => format!("{}{}{}", space(part.chars().next()), words.join(" "), space(part.chars().last())),
            };
            out.last_mut().expect("a line").push(Piece::Text(markdown::entities(&text)));
            continue;
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let attribute = |name: &str| {
            let from = tag.find(&format!(" {name}="))? + name.len() + 2;
            let quote = tag[from..].chars().next().filter(|c| matches!(c, '"' | '\''))?;
            tag[from + 1..].split(quote).next()
        };
        match tag.split(|c: char| c.is_whitespace() || c == '/').next() {
            Some("br") => out.push(vec![]),
            Some("ha-icon") => {
                let styles: Styles = attribute("style")
                    .unwrap_or("")
                    .split(';')
                    .filter_map(|s| s.split_once(':'))
                    .map(|(k, v)| (k.trim().to_string(), v.trim().into()))
                    .collect();
                let size = ["width", "--mdc-icon-size", "height"]
                    .iter()
                    .find_map(|key| length(&text(&styles, key)?, 24.0, look.size))
                    .unwrap_or(24.0);
                let margin = edges(&styles, "margin", [0.0; 4], 0.0, look.size);
                let glyph = format::glyph(attribute("icon").unwrap_or(""));
                let color = look.with(&styles, palette).color;
                out.last_mut().expect("a line").push(Piece::Icon(glyph, size, color, margin[3], margin[1]));
            }
            _ => {}
        }
    }
    for line in &mut out {
        if let Some(Piece::Text(text)) = line.first_mut() {
            *text = text.trim_start_matches(' ').to_string();
        }
        if let Some(Piece::Text(text)) = line.last_mut() {
            *text = text.trim_end_matches(' ').to_string();
        }
    }
    out
}

/// Position inside of a cell: 0 is the start, 1 the end.
fn position(value: Option<String>) -> Option<f32> {
    match value?.as_str() {
        "start" | "flex-start" | "self-start" | "left" => Some(0.0),
        "center" => Some(0.5),
        "end" | "flex-end" | "self-end" | "right" => Some(1.0),
        _ => None,
    }
}

/// Something in the grid: a text, or the main icon.
struct Part {
    area: String,
    lines: Vec<Vec<Piece>>,
    look: Look,
    /// Width of the main icon, which depends on that of its cell.
    icon: Option<String>,
    space: [f32; 4],
    across: f32,
    down: f32,
}

impl Part {
    fn line_height(&self, line: &[Piece]) -> f32 {
        let icons = line.iter().map(|p| if let Piece::Icon(_, size, ..) = p { *size } else { 0.0 });
        let (above, below) = line_space(self.look.size);
        icons.fold(above + below, f32::max)
    }

    fn glyph_size(&self, cell: f32) -> f32 {
        self.icon.as_deref().and_then(|size| length(size, cell, self.look.size)).unwrap_or(0.4 * cell)
    }

    fn width(&self) -> f32 {
        let widest = self.lines.iter().map(|l| l.iter().map(|p| p.width(self.look)).sum()).fold(0.0, f32::max);
        widest + self.space[1] + self.space[3]
    }

    fn height(&self, cell: f32) -> f32 {
        let content = match self.icon {
            Some(_) => self.glyph_size(cell - self.space[1] - self.space[3]),
            None => self.lines.iter().map(|l| self.line_height(l)).sum(),
        };
        content + self.space[0] + self.space[2]
    }
}

struct Button {
    parts: Vec<Part>,
    areas: Vec<Vec<String>>,
    columns: Vec<f32>,
    rows: Vec<Track>,
    gap: (f32, f32),
    padding: [f32; 4],
    plate: Plate,
    /// Height that the configuration sets.
    fixed: Option<f32>,
    /// Whether the card fills the height it gets.
    fills: bool,
    actions: Actions,
}

/// The entry of `state` that applies, which overrides the rest.
fn matching<'c>(config: &'c Value, entity: Option<&Entity>) -> Result<Option<&'c Value>, String> {
    let mut default = None;
    for rule in config["state"].as_array().into_iter().flatten() {
        let value = &rule["value"];
        let operator = rule["operator"].as_str().unwrap_or("==");
        let order = entity.and_then(|e| match value.as_f64() {
            Some(number) => e.state.parse::<f64>().ok()?.partial_cmp(&number),
            None => Some(e.state.as_str().cmp(value.as_str()?)),
        });
        let found = match operator {
            "default" => {
                default = Some(rule);
                false
            }
            "template" => !matches!(value, Value::Null | Value::Bool(false)) && value != "",
            "==" => order.is_some_and(|o| o.is_eq()),
            "!=" => entity.is_some() && !order.is_some_and(|o| o.is_eq()),
            "<" => order.is_some_and(|o| o.is_lt()),
            "<=" => order.is_some_and(|o| o.is_le()),
            ">" => order.is_some_and(|o| o.is_gt()),
            ">=" => order.is_some_and(|o| o.is_ge()),
            other => return Err(format!("the operator “{other}” is not supported yet")),
        };
        if found {
            return Ok(Some(rule));
        }
    }
    Ok(default)
}

impl Button {
    fn new(ui: &Builder, card: &Value, width: f32) -> Result<Self, String> {
        let store = ui.context.store;
        let palette = &ui.palette;
        if let Some(name) = card["template"].as_str() {
            return Err(format!("the template “{name}” is missing"));
        }
        let fields = [&card["custom_fields"]].into_iter().chain(card["state"].as_array().into_iter().flatten().map(|r| &r["custom_fields"]));
        if fields.filter_map(Value::as_object).flat_map(Map::values).any(Value::is_object) {
            return Err("cards inside of it are not supported yet".into());
        }
        let variables = &card["variables"];
        let id = script::resolve(&card["entity"], Scope { store, entity: None, variables })?;
        let entity = ui.entity(&id);
        if let (Some(id), None) = (id.as_str(), entity) {
            return Err(format!("{}: {id}", format::text(store, "not_found")));
        }
        let mut config = card.clone();
        if let Some(map) = config.as_object_mut() {
            // Only those that are used count, so they are evaluated there.
            map.remove("variables");
        }
        let config = script::resolve(&config, Scope { store, entity, variables })?;
        let rule = matching(&config, entity)?.unwrap_or(&Value::Null);
        let styles = |of: &dyn Fn(&Value) -> Value| {
            let mut out = Styles::new();
            for source in [&config, rule] {
                match of(&source["styles"]) {
                    Value::Array(list) => list.into_iter().for_each(|entry| out.extend(entry.as_object().cloned().unwrap_or_default())),
                    Value::Object(map) => out.extend(map),
                    _ => {}
                }
            }
            out
        };
        let styles_of = |key: &str| styles(&|all| all[key].clone());
        let setting = |key: &str| if rule[key].is_null() { &config[key] } else { &rule[key] };

        let outer = styles_of("card");
        let look = Look { color: palette.text, size: 16.8, face: Face::Regular }.with(&outer, palette);
        let plate = plate(&outer, ui, look.size, width);
        let border = plate.line_width;
        let space = 0.04 * width;
        let padding = edges(&outer, "padding", [space, 0.0, space, 0.0], width, look.size).map(|p| p + border);
        let inner = (width - padding[1] - padding[3]).max(0.0);

        // ----- Content -----
        let show = |key: &str, default: bool| flag(&config[key], default);
        let written = |value: &Value| match value {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        }
        .filter(|t| !t.is_empty());
        let mut name = show("show_name", true)
            .then(|| written(setting("name")).or_else(|| entity.map(|e| format::name(e, &Value::Null))))
            .flatten();
        let mut state = show("show_state", false)
            .then(|| written(setting("state_display")).or_else(|| entity.map(|e| format::state(store, e))))
            .flatten();
        let label = show("show_label", false).then(|| written(setting("label"))).flatten();
        let layout = config["layout"].as_str().unwrap_or("vertical");
        if matches!(layout, "icon_name_state" | "name_state") {
            name = match (name, state.take()) {
                (Some(name), Some(state)) => Some(format!("{name}: {state}")),
                (name, state) => name.or(state),
            };
        }
        let icon = match written(setting("icon")) {
            _ if !show("show_icon", true) => None,
            Some(icon) => Some(format::glyph(&icon)),
            None => entity.map(|e| format::icon(store, e, &Value::Null)),
        };

        // ----- Grid -----
        let has = |key: &str| match key {
            "i" => icon.is_some(),
            "n" => name.is_some(),
            "s" => state.is_some(),
            _ => label.is_some(),
        };
        let default = Template::new(layout, has);
        let grid = styles_of("grid");
        let mut areas = text(&grid, "grid-template-areas").map(|t| areas(&t)).filter(|a| !a.is_empty()).unwrap_or(default.areas);
        let gaps = text(&grid, "gap").or_else(|| text(&grid, "grid-gap"));
        let gap = |key: &str, index: usize| {
            let shared = || gaps.as_ref().and_then(|g| g.split_whitespace().nth(index).or(g.split_whitespace().next()).map(str::to_string));
            text(&grid, key).or_else(shared).and_then(|g| length(&g, inner, look.size)).unwrap_or(0.0)
        };
        let gap = (gap("column-gap", 1), gap("row-gap", 0));

        let mut parts = vec![];
        if let Some(glyph) = &icon {
            let own = styles_of("icon");
            let color = icon_color(&config, rule, entity, ui);
            let size = text(&own, "width").or_else(|| written(&config["size"])).unwrap_or_else(|| "40%".into());
            let cell = styles_of("img_cell");
            parts.push(Part {
                area: "i".into(),
                lines: vec![vec![Piece::Text(glyph.clone())]],
                look: Look { color, ..look }.with(&own, palette),
                icon: Some(size),
                space: edges(&own, "padding", [0.0; 4], inner, look.size),
                across: position(text(&cell, "justify-content").or_else(|| text(&cell, "justify-self"))).unwrap_or(0.5),
                down: position(text(&cell, "align-items").or_else(|| text(&cell, "align-self"))).unwrap_or(0.5),
            });
        }
        let mut add = |area: &str, content: &str, own: Styles, across: f32, down: f32| {
            let look = look.with(&own, palette);
            let margin = edges(&own, "margin", [0.0; 4], inner, look.size);
            let padding = edges(&own, "padding", [0.0; 4], inner, look.size);
            parts.push(Part {
                area: area.into(),
                lines: lines(content, look, palette),
                look,
                icon: None,
                space: std::array::from_fn(|i| margin[i] + padding[i]),
                across: position(text(&own, "justify-self")).unwrap_or(across),
                down: position(text(&own, "align-self")).unwrap_or(down),
            });
        };
        for (area, key, content) in [("n", "name", &name), ("s", "state", &state), ("l", "label", &label)] {
            if let Some(content) = content {
                add(area, content, styles_of(key), 0.5, default.down[area_index(area)]);
            }
        }
        let mut fields = Styles::new();
        for source in [&config, rule] {
            fields.extend(source["custom_fields"].as_object().cloned().unwrap_or_default());
        }
        let across = position(text(&grid, "justify-items"));
        let down = position(text(&grid, "align-items")).unwrap_or(0.5);
        for (key, content) in &fields {
            let Some(content) = written(content) else { continue };
            let own = styles(&|all| all["custom_fields"][key].clone());
            // They are as wide as their cell, so the text is aligned inside.
            let across = across.or(position(text(&own, "text-align"))).unwrap_or(0.5);
            add(key, &content, own, across, down);
        }

        // What has no place gets a row of its own.
        let count = areas.iter().map(Vec::len).max().unwrap_or(1);
        for part in &parts {
            if !areas.iter().flatten().any(|a| *a == part.area) {
                areas.push(vec![part.area.clone(); count]);
            }
        }
        let mut columns = match text(&grid, "grid-template-columns") {
            Some(value) => tracks(&value, Some(inner), look.size),
            None => default.columns.iter().map(|t| if let Track::Fixed(share) = t { Track::Fixed(share * inner) } else { *t }).collect(),
        };
        columns.resize(count, Track::Auto);
        let mut widths = vec![0.0f32; count];
        for part in &parts {
            let (_, across) = span(&areas, &part.area);
            if across.1 == across.0 {
                widths[across.0] = widths[across.0].max(part.width());
            }
        }
        let fixed = text(&outer, "height").filter(|h| h != "100%").and_then(|h| length(&h, 0.0, look.size)).or_else(|| {
            let ratio = Value::from(config["aspect_ratio"].as_str()?.replace('/', ":"));
            css::aspect_ratio(&ratio).map(|ratio| width * ratio)
        });
        let mut rows = match text(&grid, "grid-template-rows") {
            Some(value) => tracks(&value, fixed.map(|h| h - padding[0] - padding[2]), look.size),
            None => default.rows,
        };
        rows.resize(areas.len(), Track::Auto);

        let toggles = id.as_str().is_some_and(toggles_by_default);
        let tap = match id.as_str() {
            None => "none",
            Some(_) if toggles => "toggle",
            Some(id) if id.starts_with("input_button.") => "toggle",
            Some(_) => "more-info",
        };
        Ok(Self {
            columns: sizes(&columns, &widths, Some(inner), gap.0),
            fills: show("section_mode", false) || text(&outer, "height").as_deref() == Some("100%"),
            parts,
            areas,
            rows,
            gap,
            padding,
            plate,
            fixed,
            actions: Actions {
                entity: id.as_str().map(str::to_string),
                tap: or(&config["tap_action"], json!({"action": tap})),
                hold: or(&config["hold_action"], none()),
                double: config["double_tap_action"].clone(),
                icon_tap: none(),
                icon_hold: none(),
                ..Default::default()
            },
        })
    }

    /// Height of the rows, which fill `total` if it is known.
    fn row_heights(&self, total: Option<f32>) -> Vec<f32> {
        let mut content = vec![0.0f32; self.areas.len()];
        let height = |part: &Part, across: (usize, usize)| part.height(extent(&self.columns, across, self.gap.0).1);
        for part in &self.parts {
            let (down, across) = span(&self.areas, &part.area);
            // An icon shrinks if there is not enough space, a text does not.
            if down.0 == down.1 {
                content[down.0] = content[down.0].max(height(part, across));
            }
        }
        for part in &self.parts {
            let (down, across) = span(&self.areas, &part.area);
            let missing = height(part, across) - extent(&content, down, self.gap.1).1;
            if down.0 != down.1 && missing > 0.0 {
                let share = missing / (down.1 - down.0 + 1) as f32;
                content[down.0..=down.1].iter_mut().for_each(|c| *c += share);
            }
        }
        sizes(&self.rows, &content, total, self.gap.1)
    }

    fn height(&self) -> f32 {
        self.fixed.unwrap_or_else(|| {
            let rows = self.row_heights(None);
            rows.iter().sum::<f32>() + self.gap.1 * rows.len().saturating_sub(1) as f32 + self.padding[0] + self.padding[2]
        })
    }

    fn draw(self, ui: &mut Builder, area: Rect) {
        let area = Rect { h: if self.fills { area.h } else { self.height() }, ..area };
        let rows = self.row_heights(Some((area.h - self.padding[0] - self.padding[2]).max(0.0)));
        let mut canvas = Canvas::default();
        for part in &self.parts {
            let (down, across) = span(&self.areas, &part.area);
            let (x, w) = extent(&self.columns, across, self.gap.0);
            let (y, h) = extent(&rows, down, self.gap.1);
            let x = self.padding[3] + x + part.space[3];
            let y = self.padding[0] + y + part.space[0];
            let w = (w - part.space[1] - part.space[3]).max(0.0);
            let h = (h - part.space[0] - part.space[2]).max(0.0);
            if part.icon.is_some() {
                let size = part.glyph_size(w).min(h);
                if let Some(Piece::Text(glyph)) = part.lines[0].first() {
                    let at = (x + size / 2.0 + (w - size) * part.across, y + size / 2.0 + (h - size) * part.down);
                    canvas.icon(glyph, at.0, at.1, size, part.look.color);
                }
                continue;
            }
            let total: f32 = part.lines.iter().map(|l| part.line_height(l)).sum();
            let mut top = y + (h - total) * part.down;
            for line in &part.lines {
                let height = part.line_height(line);
                let width: f32 = line.iter().map(|p| p.width(part.look)).sum();
                let mut left = x + (w - width).max(0.0) * part.across;
                // The middle of an icon is at half the height of a small letter.
                let mixed = line.iter().any(|p| matches!(p, Piece::Icon(..)));
                let (above, below) = line_space(part.look.size);
                let lift = if mixed { (above - below) / 2.0 - 0.264 * part.look.size } else { 0.0 };
                for piece in line {
                    let room = x + w - left;
                    let look = part.look;
                    match piece {
                        Piece::Text(text) => {
                            let text = fit_styled(text, look.size, look.face, room + 0.5);
                            canvas.styled(&text, left, top + height / 2.0 - lift, look.size, look.color, look.face);
                        }
                        Piece::Icon(glyph, size, color, before, _) => {
                            canvas.icon(glyph, left + before + size / 2.0, top + height / 2.0, *size, *color);
                        }
                    }
                    left += piece.width(look);
                    if left >= x + w {
                        break;
                    }
                }
                top += height;
            }
        }
        let radius = self.plate.radius;
        ui.passive(Kind::Plate, area, |item| item.plate = self.plate);
        ui.canvas(area, canvas, false, 0.0, self.actions);
        ui.last_radius(radius);
    }
}

fn area_index(area: &str) -> usize {
    match area {
        "n" => 0,
        "s" => 1,
        _ => 2,
    }
}

/// First and last row and column of an area.
fn span(areas: &[Vec<String>], name: &str) -> ((usize, usize), (usize, usize)) {
    let mut out: Option<((usize, usize), (usize, usize))> = None;
    for (r, row) in areas.iter().enumerate() {
        for (c, _) in row.iter().enumerate().filter(|(_, n)| *n == name) {
            let (rows, columns) = out.unwrap_or(((r, r), (c, c)));
            out = Some(((rows.0, r), (columns.0.min(c), columns.1.max(c))));
        }
    }
    out.unwrap_or_default()
}

/// Start and size of some tracks.
fn extent(sizes: &[f32], (first, last): (usize, usize), gap: f32) -> (f32, f32) {
    let start = sizes[..first].iter().sum::<f32>() + gap * first as f32;
    (start, sizes[first..=last].iter().sum::<f32>() + gap * (last - first) as f32)
}

/// Grid of a `layout`, and where name, state and label are in their rows.
struct Template {
    areas: Vec<Vec<String>>,
    /// Fixed columns are shares of the width.
    columns: Vec<Track>,
    rows: Vec<Track>,
    down: [f32; 3],
}

impl Template {
    fn new(layout: &str, has: impl Fn(&str) -> bool) -> Self {
        let mut down = [0.5; 3];
        // Rows of texts that stay together in the middle.
        let mut group = |names: Vec<&str>| {
            let mut rows = vec![Track::Fraction(1.0); names.len()];
            for (i, name) in names.iter().enumerate() {
                down[area_index(name)] = match (names.len(), i) {
                    (1, _) | (3, 1) => 0.5,
                    (_, 0) => 1.0,
                    _ => 0.0,
                };
            }
            if rows.len() == 3 {
                rows[1] = Track::Content;
            }
            rows
        };
        let beside = [Track::Fixed(0.4), Track::Fraction(1.0)];
        let (areas, columns, rows): (Vec<Vec<&str>>, _, Vec<Track>) = match layout {
            "icon_name_state2nd" | "icon_state_name2nd" => {
                let order = if layout == "icon_name_state2nd" { ["n", "s", "l"] } else { ["s", "n", "l"] };
                let mut names: Vec<&str> = order.into_iter().filter(|n| has(n)).collect();
                if names.is_empty() {
                    names.push("n");
                }
                (names.iter().map(|n| vec!["i", n]).collect(), beside.to_vec(), group(names))
            }
            "icon_name_state" | "icon_name" | "icon_state" | "icon_label" => {
                let (first, others) = match layout {
                    "icon_state" => ("s", ["n", "l"]),
                    "icon_label" => ("l", ["n", "s"]),
                    _ => ("n", ["s", "l"]),
                };
                let below = others.into_iter().filter(|n| has(n));
                let areas: Vec<_> = [vec!["i", first]].into_iter().chain(below.map(|n| vec![n, n])).collect();
                let mut rows = vec![Track::Content; areas.len()];
                rows[0] = Track::Fraction(1.0);
                (areas, beside.to_vec(), rows)
            }
            _ => {
                let mut names: Vec<&str> = ["n", "s", "l"].into_iter().filter(|n| has(n)).collect();
                let rows = if has("i") {
                    names.insert(0, "i");
                    let mut rows = vec![Track::Content; names.len()];
                    rows[0] = Track::Fraction(1.0);
                    rows
                } else {
                    group(names.clone())
                };
                (names.into_iter().map(|n| vec![n]).collect(), vec![Track::Fraction(1.0)], rows)
            }
        };
        let areas = areas.into_iter().map(|row| row.into_iter().map(str::to_string).collect()).collect();
        Self { areas, columns, rows, down }
    }
}

fn icon_color(config: &Value, rule: &Value, entity: Option<&Entity>, ui: &Builder) -> Color {
    let palette = &ui.palette;
    let own = |value: &Value| value.as_str().filter(|c| !c.starts_with("auto")).and_then(|c| css::color(c, palette));
    let by_state = entity.and_then(|e| color::state_color(e, ui.disabled)).map_or(palette.text, crate::canvas::rgb);
    let auto = |value: &Value| value.as_str().is_some_and(|c| c.starts_with("auto"));
    if let Some(color) = own(&rule["color"]) {
        return color;
    }
    if let Some(entity) = entity.filter(|e| e.domain() == "light")
        && (auto(&rule["color"]) || auto(&config["color"]))
    {
        return crate::canvas::rgb(color::icon_color(entity, None, ui.disabled));
    }
    match own(&config["color"]) {
        Some(color) if entity.is_none_or(color::is_active) => color,
        _ => by_state,
    }
}

/// Background, border and shadow.
fn plate(styles: &Styles, ui: &Builder, font: f32, width: f32) -> Plate {
    let palette = &ui.palette;
    let color = |t: &str| css::color(t, palette);
    let mut plate = Plate {
        paint: palette.card,
        line: palette.divider,
        line_width: if ui.flat || ui.bare { 0.0 } else { 1.0 },
        radius: if ui.flat { 0.0 } else { 12.0 },
        ..Plate::default()
    };
    for value in ["background", "background-color"].iter().filter_map(|key| text(styles, key)) {
        if let Some(color) = color(&value) {
            (plate.paint, plate.gradient) = (color, false);
        } else if let Some((angle, stops)) = css::gradient(&value, palette) {
            let last = stops.len() - 1;
            (plate.gradient, plate.angle) = (true, angle);
            (plate.paint, plate.paint_at) = stops[0];
            // Of more than three colours, only the one in the middle is kept.
            (plate.middle, plate.middle_at) = stops[last.div_ceil(2)];
            (plate.end, plate.end_at) = stops[last];
        }
    }
    if let Some(border) = text(styles, "border") {
        // Without a style there is no border.
        let words = css::split(&border, char::is_whitespace);
        let drawn = words.iter().any(|w| matches!(*w, "solid" | "dashed" | "dotted" | "double"));
        plate.line_width = if drawn { words.iter().find_map(|w| length(w, 0.0, font)).unwrap_or(3.0) } else { 0.0 };
        plate.line = words.iter().find_map(|w| color(w)).unwrap_or(palette.text);
    }
    if let Some(size) = text(styles, "border-width").and_then(|t| length(&t, 0.0, font)) {
        plate.line_width = size;
    }
    if text(styles, "border-style").as_deref() == Some("none") {
        plate.line_width = 0.0;
    }
    if let Some(line) = text(styles, "border-color").and_then(|t| color(&t)) {
        plate.line = line;
    }
    if let Some(radius) = text(styles, "border-radius").and_then(|t| length(t.split_whitespace().next()?, width, font)) {
        plate.radius = radius.max(0.0);
    }
    let shadow = text(styles, "box-shadow").unwrap_or_default();
    let words = css::split(css::split(&shadow, |c| c == ',').first().unwrap_or(&""), char::is_whitespace);
    let sizes: Vec<f32> = words.iter().filter_map(|w| length(w, 0.0, font)).collect();
    if let ([x, y, ..], false) = (&sizes[..], words.contains(&"inset")) {
        plate.shadow = words.iter().find_map(|w| color(w)).unwrap_or(palette.text);
        (plate.shadow_x, plate.shadow_y) = (*x, *y);
        plate.blur = sizes.get(2).copied().unwrap_or(0.0).max(0.0);
    }
    if ui.bare {
        // The card around it decides, see `stack_in_card.rs`.
        if !ui.keep.shadow {
            plate.shadow = Color::default();
        }
        if !ui.keep.border {
            plate.line_width = 0.0;
        }
        if ui.flat {
            plate.radius = 0.0;
        }
        if !ui.keep.background && text(styles, "--keep-background").is_none_or(|t| t != "true") {
            (plate.paint, plate.gradient) = (Color::default(), false);
        }
    }
    plate
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Item;
    use crate::client::entity_ids;
    use crate::store::Store;
    use slint::Model;

    fn store() -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "switch.a": {"s": "on", "a": {"friendly_name": "Lamp"}, "lc": 1.0},
            "sensor.b": {"s": "21.4", "a": {}, "lc": 1.0},
        }}));
        store
    }

    /// The items of a card that is 246 pixels wide.
    fn items(mut card: Value) -> Vec<Item> {
        card["type"] = "custom:button-card".into();
        let store = store();
        Builder::new(&store, 262.0, true, 0.0).view(&json!({"sections": [{"cards": [card]}]})).items
    }

    /// Texts with their centre, icons as "*".
    fn labels(item: &Item) -> Vec<(String, i32, i32)> {
        let place = |l: crate::Label| {
            let face = if l.bold { Face::Bold } else { Face::Regular };
            let width = if l.icon { l.size } else { styled_width(&l.text, l.size, face) };
            (if l.icon { "*".into() } else { l.text.trim().to_string() }, (l.x + width / 2.0).round() as i32, l.y.round() as i32)
        };
        item.labels.iter().map(place).collect()
    }

    // The positions are those of the original in a browser.
    #[test]
    fn places_its_content_like_the_original() {
        let found = items(json!({
            "entity": "switch.a", "icon": "mdi:gift", "name": "Left window", "show_state": true,
            "styles": {"card": [{"padding": "14px"}, {"border": "2px solid red"}], "icon": [{"width": "42px"}], "name": [{"font-weight": 600}]},
        }));
        assert_eq!((found[0].kind, found[0].h, found[0].plate.line_width), (Kind::Plate, 114.0, 2.0));
        assert_eq!(labels(&found[1]), [("*".into(), 123, 37), ("Left window".into(), 123, 68), ("On".into(), 123, 88)]);

        let found = items(json!({"entity": "switch.a", "layout": "icon_name_state2nd", "show_state": true, "show_label": true, "label": "Kitchen"}));
        assert_eq!(labels(&found[1]), [("*".into(), 50, 41), ("Lamp".into(), 172, 21), ("On".into(), 172, 41), ("Kitchen".into(), 172, 61)]);

        let found = items(json!({"entity": "switch.a", "layout": "icon_name", "show_state": true}));
        assert_eq!(labels(&found[1]), [("*".into(), 50, 30), ("Lamp".into(), 172, 30), ("On".into(), 123, 60)]);

        let found = items(json!({"name": "A", "show_label": true, "label": "B"}));
        assert_eq!(labels(&found[1]), [("A".into(), 123, 21), ("B".into(), 123, 41)]);
    }

    #[test]
    fn custom_fields_fill_a_grid() {
        let field = "[[[ return `<ha-icon icon=\"mdi:thermometer\" style=\"margin-right:4px;width:30px\"></ha-icon>\n  ${states['sensor.b'].state} °C` ]]]";
        let card = json!({
            "type": "custom:button-card", "show_name": false,
            "styles": {"card": [{"font-size": "14px"}], "grid": [{"grid-template-areas": "\"a b\""}, {"grid-template-columns": "repeat(2, 1fr)"}]},
            "custom_fields": {"a": field, "b": "x<br>y", "lost": "z"},
        });
        assert!(entity_ids(&json!({"views": [{"cards": [card]}]})).contains("sensor.b"));
        let found = items(card);
        let labels = labels(&found[1]);
        assert_eq!((&labels[0].0, &labels[1].0), (&"*".into(), &"21.4 °C".into()));
        assert_eq!(labels[0].2, labels[1].2 + 1);
        assert_eq!((labels[2].1, labels[3].1, labels[4].1), (184, 184, 123));
    }

    #[test]
    fn looks_follow_the_state() {
        let on = |yes: &str, no: &str| format!("[[[ return entity.state === 'on' ? '{yes}' : '{no}'; ]]]");
        let plate = items(json!({"entity": "switch.a", "styles": {"card": [
            {"background": on("linear-gradient(160deg, #3b2a12, #8a5a1d)", "red")},
            {"box-shadow": on("0 0 24px rgba(242,182,50,0.5)", "none")}, {"border-radius": "18px"}, {"border": "none"},
        ]}}))[0].plate.clone();
        assert!(plate.gradient && plate.angle == 160.0 && plate.paint_at == 0.0 && plate.end_at == 1.0);
        assert_eq!((plate.paint, plate.end), (Color::from_rgb_u8(0x3b, 0x2a, 0x12), Color::from_rgb_u8(0x8a, 0x5a, 0x1d)));
        assert_eq!((plate.shadow, plate.blur), (Color::from_argb_u8(128, 242, 182, 50), 24.0));
        assert_eq!((plate.radius, plate.line_width), (18.0, 0.0));

        let rules = json!([{"operator": ">", "value": 21, "name": "warm", "color": "red"}, {"operator": "default", "name": "cold"}]);
        let warm = items(json!({"entity": "sensor.b", "state": rules}));
        assert_eq!(labels(&warm[1])[1].0, "warm");
        assert_eq!(warm[1].labels.row_data(0).unwrap().color, Color::from_rgb_u8(255, 0, 0));
        let other = items(json!({"entity": "switch.a", "state": rules}));
        assert_eq!(labels(&other[1])[1].0, "cold");
    }

    #[test]
    fn what_is_not_supported_is_said() {
        for (card, message) in [
            (json!({"template": "x"}), "“x” is missing"),
            (json!({"custom_fields": {"a": {"card": {"type": "tile"}}}}), "cards inside"),
            (json!({"name": "[[[ return Math.max(1, 2) ]]]"}), "not supported in a script: Math"),
            (json!({"entity": "switch.gone"}), "switch.gone"),
            (json!({"name": "[[[ return states['sensor.gone'].state ]]]"}), "sensor.gone not found"),
        ] {
            let found = items(card);
            assert!(found.len() == 1 && found[0].kind == Kind::Notice && found[0].primary.contains(message), "{message}: {}", found[0].primary);
        }
    }

    #[test]
    fn strange_settings_do_no_harm() {
        for grid in ["", "\"\"", "\"i n\" \"s\"", "\". .\" \"n n n\"", "x"] {
            for (columns, rows) in [("", ""), ("0fr", "0fr"), ("1fr 1fr 1fr 1fr", "50% auto"), ("-5px", "repeat(99, 1fr)"), ("a b", "repeat(")] {
                for html in ["<", "<ha-icon", "<ha-icon icon=", "<ha-icon icon='x' style=':;;a'>", "&#99999999;", "<br><br>", "ä<ö>ü"] {
                    for padding in ["", "-10px", "500px", "50%"] {
                        items(json!({
                            "entity": "switch.a", "show_state": true, "name": html, "custom_fields": {"q": html}, "size": "x",
                            "styles": {
                                "card": [{"padding": padding, "background": "linear-gradient()", "box-shadow": "0", "border": ""}],
                                "grid": [{"grid-template-areas": grid, "grid-template-columns": columns, "grid-template-rows": rows}],
                            },
                        }));
                    }
                }
            }
        }
    }
}
