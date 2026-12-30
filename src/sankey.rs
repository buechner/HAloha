//! A diagram of flows: bars for where something comes from and where it goes,
//! and bands between them that are as wide as what flows there.
//!
//! The order of the bars, sizes and behaviour follow the Home Assistant
//! frontend (Apache-2.0), see NOTICE.md.

use crate::canvas::{Align, Canvas, Face, text_width, turned, wrap};
use crate::grid::Rect;
use crate::zoom::Roam;
use slint::Color;
use std::cmp::Ordering;
use std::fmt::Write;

/// Thickness of a bar, and the least distance between two of them.
const BAR: f32 = 15.0;
const GAP: f32 = 6.0;
/// Around the bars, across the direction of the flow.
const MARGIN: f32 = 5.0;
const FONT: f32 = 12.0;
/// From a bar to its label.
const ASIDE: f32 = 5.0;
/// Smaller labels cannot be read.
const LEAST: f32 = 3.0;
const FAINT: f32 = 0.4;
const TOUCHED: f32 = 0.55;
/// What does not belong to the touched place.
const DIMMED: f32 = 0.1;
/// Attempts to get a better order.
const ROUNDS: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Node {
    pub id: String,
    pub label: String,
    pub value: f64,
    pub color: Color,
    /// Nodes of the same number are in the same column.
    pub index: usize,
    pub entity: Option<String>,
    /// Nodes of one group count as one for the order of what is behind them.
    pub group: Option<&'static str>,
}

/// Without a value, a link takes what is left of its nodes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Link {
    pub source: String,
    pub target: String,
    pub value: Option<f64>,
}

impl Link {
    pub fn new(source: &str, target: &str, value: Option<f64>) -> Self {
        Self { source: source.into(), target: target.into(), value }
    }
}

/// The links with what flows through them, as numbers of the nodes.
pub(crate) fn fill(nodes: &[Node], links: &[Link]) -> Vec<(usize, usize, f64)> {
    let mut used = vec![(0.0, 0.0); nodes.len()];
    let find = |id: &str| nodes.iter().position(|n| n.id == id);
    links
        .iter()
        .filter_map(|link| {
            let (source, target) = (find(&link.source)?, find(&link.target)?);
            let left = nodes[source].value - used[source].1;
            let value = link.value.unwrap_or(left).min(left).min(nodes[target].value - used[target].0);
            used[source].1 += value;
            used[target].0 += value;
            (value > 0.0).then_some((source, target, value))
        })
        .collect()
}

/// A place in a column: a node, or a link on its way to a later column.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Item {
    Node(usize),
    Pass(usize),
}

/// A bar of the diagram, from its corner. `at` and `size` are across the flow.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Bar {
    along: f32,
    at: f32,
    size: f32,
}

#[derive(Debug)]
struct Band {
    source: usize,
    target: usize,
    value: f64,
    size: f32,
    /// Places where the band starts, passes columns, and ends.
    stops: Vec<(f32, f32)>,
}

/// What is at a place that was touched.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Spot {
    Node(usize),
    Band(usize),
}

pub(crate) struct Sankey {
    pub nodes: Vec<Node>,
    bars: Vec<Bar>,
    bands: Vec<Band>,
    vertical: bool,
    /// Distance between the columns.
    step: f32,
    size: (f32, f32),
    /// 1 unless it has been enlarged.
    scale: f32,
}

/// The place of the parents of a node in the columns before it.
fn parent_place(id: &str, links: &[Link], columns: &[Vec<Node>]) -> f64 {
    let mut groups = vec![];
    let (mut sum, mut count) = (0.0, 0.0);
    for parent in links.iter().filter(|l| l.target == id).map(|l| &l.source) {
        let mut offset = 0;
        for column in columns.iter().rev() {
            let mut places: Vec<&str> = vec![];
            for node in column {
                let place = node.group.unwrap_or(&node.id);
                if !places.contains(&place) {
                    places.push(place);
                }
            }
            if let Some(node) = column.iter().find(|n| n.id == *parent) {
                if let Some(group) = node.group {
                    if groups.contains(&group) {
                        break;
                    }
                    groups.push(group);
                }
                let place = node.group.unwrap_or(&node.id);
                sum += (offset + places.iter().position(|p| *p == place).unwrap_or(0)) as f64;
                count += 1.0;
                break;
            }
            offset += places.len();
        }
    }
    // Without a parent it is at the end.
    if count > 0.0 { sum / count } else { f64::INFINITY }
}

/// The nodes that have a value, by their column, and in the order of their parents.
fn arrange(nodes: Vec<Node>, links: &[Link]) -> (Vec<Node>, Vec<usize>) {
    let nodes: Vec<Node> = nodes.into_iter().filter(|n| n.value > 0.0).collect();
    let mut indexes: Vec<usize> = nodes.iter().map(|n| n.index).collect();
    indexes.sort_unstable();
    indexes.dedup();
    let mut columns: Vec<Vec<Node>> = indexes.iter().map(|_| vec![]).collect();
    for node in nodes {
        let column = indexes.binary_search(&node.index).unwrap_or(0);
        columns[column].push(node);
    }
    for index in 1..columns.len() {
        let mut keyed: Vec<(f64, Node)> =
            std::mem::take(&mut columns[index]).into_iter().map(|n| (parent_place(&n.id, links, &columns[..index]), n)).collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
        columns[index] = keyed.into_iter().map(|k| k.1).collect();
    }
    let depths = columns.iter().enumerate().flat_map(|(depth, column)| column.iter().map(move |_| depth)).collect();
    (columns.into_iter().flatten().collect(), depths)
}

/// Finds an order in which few bands cross each other.
struct Order<'a> {
    depths: &'a [usize],
    links: &'a [(usize, usize, f64)],
}

impl Order<'_> {
    /// What a place is connected to in a column before or behind it.
    fn neighbours(&self, item: Item, column: usize, before: bool) -> Vec<(Item, f64)> {
        let through = |index: usize| {
            let (source, target, value) = self.links[index];
            let end = if before { source } else { target };
            let depth = self.depths[end];
            let there = if depth == column {
                Item::Node(end)
            } else if (depth < column) == before {
                Item::Pass(index)
            } else {
                return None;
            };
            Some((there, value))
        };
        match item {
            Item::Pass(index) => through(index).into_iter().collect(),
            Item::Node(node) => {
                let own = |l: &(usize, usize, f64)| if before { l.1 == node } else { l.0 == node };
                self.links.iter().enumerate().filter(|(_, l)| own(l)).filter_map(|(index, _)| through(index)).collect()
            }
        }
    }

    /// Sorts a column by the middle of what each place is connected to.
    fn sorted(&self, columns: &[Vec<Item>], column: usize, other: usize) -> Vec<Item> {
        let place = |item: &Item| columns[other].iter().position(|i| i == item);
        let mut keyed: Vec<(f64, usize, Item)> = columns[column]
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let (mut sum, mut weight, mut most, mut anchor) = (0.0, 0.0, f64::NEG_INFINITY, index);
                for (neighbour, value) in self.neighbours(*item, other, other < column) {
                    let Some(at) = place(&neighbour) else { continue };
                    sum += at as f64 * value;
                    weight += value;
                    if value > most {
                        (most, anchor) = (value, at);
                    }
                }
                (if weight > 0.0 { sum / weight } else { index as f64 }, anchor, *item)
            })
            .collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        keyed.into_iter().map(|k| k.2).collect()
    }

    /// How many bands cross between a column and the next one.
    fn crossings(&self, columns: &[Vec<Item>], left: usize) -> usize {
        let place = |column: usize, item: Item| columns[column].iter().position(|i| *i == item);
        let segments: Vec<(usize, usize)> = self
            .links
            .iter()
            .enumerate()
            .filter(|(_, l)| self.depths[l.0] <= left && self.depths[l.1] > left)
            .filter_map(|(index, l)| {
                let from = if self.depths[l.0] == left { Item::Node(l.0) } else { Item::Pass(index) };
                let to = if self.depths[l.1] == left + 1 { Item::Node(l.1) } else { Item::Pass(index) };
                Some((place(left, from)?, place(left + 1, to)?))
            })
            .collect();
        let crosses = |a: &(usize, usize), b: &(usize, usize)| {
            matches!((a.0.cmp(&b.0), a.1.cmp(&b.1)), (Ordering::Less, Ordering::Greater) | (Ordering::Greater, Ordering::Less))
        };
        segments.iter().enumerate().map(|(i, a)| segments[i + 1..].iter().filter(|b| crosses(a, b)).count()).sum()
    }

    fn all_crossings(&self, columns: &[Vec<Item>]) -> usize {
        (1..columns.len()).map(|c| self.crossings(columns, c - 1)).sum()
    }

    /// Whether a node of a column gets something from more than one place.
    fn is_mixed(&self, column: &[Item], before: usize) -> bool {
        column.iter().filter(|i| matches!(i, Item::Node(_))).any(|i| {
            let mut parents: Vec<Item> = vec![];
            for (parent, _) in self.neighbours(*i, before, true) {
                if !parents.contains(&parent) {
                    parents.push(parent);
                }
            }
            parents.len() > 1
        })
    }

    fn settle(&self, mut columns: Vec<Vec<Item>>) -> Vec<Vec<Item>> {
        let count = columns.len();
        let mixed: Vec<bool> = (0..count).map(|c| c > 0 && self.is_mixed(&columns[c], c - 1)).collect();
        let mut fewest = self.all_crossings(&columns);
        let mut best = columns.clone();
        // First the columns that are fed from several places.
        for _ in 0..ROUNDS {
            let mut changed = false;
            let forward = (1..count).filter(|c| mixed[*c]).map(|c| (c, c - 1));
            let back = (1..count.saturating_sub(1)).rev().filter(|c| mixed[*c] && mixed[*c + 1]).map(|c| (c, c + 1));
            for (column, other) in forward.chain(back) {
                let sorted = self.sorted(&columns, column, other);
                if sorted == columns[column] {
                    continue;
                }
                let before = self.all_crossings(&columns);
                let old = std::mem::replace(&mut columns[column], sorted);
                let after = self.all_crossings(&columns);
                if after > before {
                    columns[column] = old;
                    continue;
                }
                changed = true;
                if after < fewest {
                    fewest = after;
                    best.clone_from(&columns);
                }
            }
            if !changed || fewest == 0 {
                break;
            }
        }
        // Then the others, so that what belongs together stays together.
        let mut last = best.clone();
        for column in (1..count).filter(|c| !mixed[*c]) {
            last[column] = self.sorted(&last, column, column - 1);
        }
        if self.all_crossings(&last) <= fewest { last } else { best }
    }
}

/// How much of the value one pixel is, so that all of a column fits. The
/// smallest ones still have one pixel.
fn ratio(values: &[f64], mut room: f64, mut least: f64) -> f64 {
    let total: f64 = values.iter().sum();
    let mut small = vec![false; values.len()];
    loop {
        least = least.max(total / room.max(1.0));
        let mut missing = 0.0;
        for (value, small) in values.iter().zip(&mut small).filter(|(_, small)| !**small) {
            let size = (value / least).floor();
            if size < 1.0 {
                missing += 1.0 - size;
            }
            *small = size <= 1.0;
        }
        if missing == 0.0 {
            return least;
        }
        room -= missing;
    }
}

impl Sankey {
    /// `size` is the whole area. The flow goes to the right, or down.
    pub fn new(nodes: Vec<Node>, links: &[Link], size: (f32, f32), vertical: bool) -> Self {
        let (nodes, depths) = arrange(nodes, links);
        let links = fill(&nodes, links);
        let count = depths.last().map_or(0, |d| d + 1);
        let mut columns: Vec<Vec<Item>> = vec![vec![]; count];
        for (index, depth) in depths.iter().enumerate() {
            columns[*depth].push(Item::Node(index));
        }
        for (index, (source, target, _)) in links.iter().enumerate() {
            for column in columns.iter_mut().take(depths[*target]).skip(depths[*source] + 1) {
                column.push(Item::Pass(index));
            }
        }
        let columns = Order { depths: &depths, links: &links }.settle(columns);

        let (along, across) = if vertical { (size.1, size.0) } else { size };
        let across = across - 2.0 * GAP;
        let step = along / count.max(1) as f32;
        let value = |item: &Item| match item {
            Item::Node(node) => nodes[*node].value,
            Item::Pass(link) => links[*link].2,
        };
        let mut scale = 0.0;
        for column in &columns {
            let values: Vec<f64> = column.iter().map(value).collect();
            scale = ratio(&values, f64::from(across - (column.len() + 1) as f32 * GAP), scale);
        }
        let mut bars = vec![Bar::default(); nodes.len()];
        let mut passes: Vec<Vec<(f32, f32)>> = vec![vec![]; links.len()];
        for (depth, column) in columns.iter().enumerate() {
            let sizes: Vec<f32> = column.iter().map(|i| (value(i) / scale).floor().max(1.0) as f32).collect();
            let space = (across - sizes.iter().sum::<f32>()) / (column.len() + 1) as f32;
            let mut at = MARGIN + space;
            for (item, size) in column.iter().zip(sizes) {
                let along = depth as f32 * step;
                match item {
                    Item::Node(node) => bars[*node] = Bar { along, at, size },
                    Item::Pass(link) => passes[*link].extend([(along, at), (along + BAR, at)]),
                }
                at += size + space;
            }
        }

        let mut bands: Vec<Band> = links
            .iter()
            .zip(passes)
            .map(|(&(source, target, value), stops)| {
                let size = (value / nodes[source].value) as f32 * bars[source].size;
                Band { source, target, value, size, stops }
            })
            .collect();
        for node in 0..nodes.len() {
            // Bands leave and arrive in the order of their other ends.
            for out in [true, false] {
                let mut own: Vec<usize> = (0..bands.len()).filter(|b| if out { bands[*b].source } else { bands[*b].target } == node).collect();
                own.sort_by(|a, b| {
                    let end = |band: &Band| bars[if out { band.target } else { band.source }].at;
                    end(&bands[*a]).total_cmp(&end(&bands[*b]))
                });
                let mut at = bars[node].at;
                for band in own {
                    let band = &mut bands[band];
                    if out {
                        band.stops.insert(0, (bars[node].along + BAR, at));
                    } else {
                        band.stops.push((bars[node].along, at));
                    }
                    at += band.size;
                }
            }
        }
        Self { nodes, bars, bands, vertical, step, size, scale: 1.0 }
    }

    /// Makes the drawing larger and moves its corner. Texts only get more room.
    pub fn roam(&mut self, roam: &Roam) {
        let corner = self.turn(roam.corner.0 * self.size.0, roam.corner.1 * self.size.1);
        let place = |(along, across): (f32, f32)| (corner.0 + along * roam.scale, corner.1 + across * roam.scale);
        for bar in &mut self.bars {
            (bar.along, bar.at) = place((bar.along, bar.at));
            bar.size *= roam.scale;
        }
        for band in &mut self.bands {
            band.size *= roam.scale;
            band.stops.iter_mut().for_each(|stop| *stop = place(*stop));
        }
        self.scale *= roam.scale;
    }

    /// Width of the bars, in the direction of the flow.
    fn bar(&self) -> f32 {
        BAR * self.scale
    }

    /// A place in the drawing.
    fn turn(&self, along: f32, across: f32) -> (f32, f32) {
        if self.vertical { (across, along) } else { (along, across) }
    }

    fn rect(&self, node: usize) -> Rect {
        let bar = self.bars[node];
        let ((x, y), (w, h)) = (self.turn(bar.along, bar.at), self.turn(self.bar(), bar.size));
        Rect { x, y, w, h }
    }

    fn is_last(&self, node: usize) -> bool {
        self.bars.last().is_some_and(|b| self.bars[node].along >= b.along)
    }

    fn path(&self, band: &Band) -> String {
        let mut path = String::new();
        let line = |path: &mut String, command: char, points: &[(f32, f32)]| {
            path.push(command);
            for (along, across) in points {
                let (x, y) = self.turn(*along, *across);
                let _ = write!(path, " {x:.2} {y:.2}");
            }
            path.push(' ');
        };
        let mut side = |stops: &mut dyn Iterator<Item = (f32, f32)>, first: char| {
            let mut before = stops.next().unwrap_or_default();
            line(&mut path, first, &[before]);
            for (index, stop) in stops.enumerate() {
                // Every second piece is straight, where the band passes a column.
                if index % 2 == 0 {
                    let middle = (before.0 + stop.0) / 2.0;
                    line(&mut path, 'C', &[(middle, before.1), (middle, stop.1), stop]);
                } else {
                    line(&mut path, 'L', &[stop]);
                }
                before = stop;
            }
        };
        side(&mut band.stops.iter().copied(), 'M');
        side(&mut band.stops.iter().rev().map(|s| (s.0, s.1 + band.size)), 'L');
        path.push('Z');
        path
    }

    /// Where the upper edge of a band is at a distance.
    fn edge(band: &Band, along: f32) -> Option<f32> {
        let index = band.stops.windows(2).position(|s| along >= s[0].0 && along <= s[1].0)?;
        let (from, to) = (band.stops[index], band.stops[index + 1]);
        if index % 2 == 1 {
            return Some(from.1);
        }
        let part = (along - from.0) / (to.0 - from.0).max(0.01);
        let (mut low, mut high) = (0.0f32, 1.0f32);
        for _ in 0..12 {
            let t = (low + high) / 2.0;
            if 1.5 * t * (1.0 - t) + t.powi(3) < part { low = t } else { high = t }
        }
        Some(from.1 + (to.1 - from.1) * low * low * (3.0 - 2.0 * low))
    }

    /// What is at a place. The labels at the end belong to their bars.
    pub fn at(&self, (x, y): (f32, f32)) -> Option<Spot> {
        let (along, across) = self.turn(x, y);
        // Thin ones are easier to hit with some space around them.
        let near = |bar: &Bar, around: f32| across >= bar.at - around && across <= bar.at + bar.size + around;
        let node = |around: f32| {
            (0..self.bars.len()).rev().find(|n| {
                let bar = &self.bars[*n];
                let end = if self.is_last(*n) { f32::MAX } else { bar.along + self.bar() };
                along >= bar.along && along <= end && near(bar, around)
            })
        };
        let band = |around: f32| {
            (0..self.bands.len()).rev().find(|b| {
                let band = &self.bands[*b];
                Self::edge(band, along).is_some_and(|at| across >= at - around && across <= at + band.size + around)
            })
        };
        let found = |around: f32| node(around).map(Spot::Node).or_else(|| band(around).map(Spot::Band));
        found(0.0).or_else(|| found(GAP / 2.0))
    }

    /// Names of the ends of a band, and what flows through it.
    pub fn band(&self, index: usize) -> (&str, &str, f64) {
        let band = &self.bands[index];
        (&self.nodes[band.source].label, &self.nodes[band.target].label, band.value)
    }

    /// The bars of entities, to be touched.
    pub fn entities(&self) -> impl Iterator<Item = (Rect, &str)> {
        self.nodes.iter().enumerate().filter_map(|(index, node)| Some((self.rect(index), node.entity.as_deref()?)))
    }

    fn belongs(&self, spot: Option<Spot>, other: Spot) -> bool {
        let ends = |band: usize| [self.bands[band].source, self.bands[band].target];
        match (spot, other) {
            (None, _) => true,
            (Some(spot), other) if spot == other => true,
            (Some(Spot::Node(node)), Spot::Band(band)) | (Some(Spot::Band(band)), Spot::Node(node)) => ends(band).contains(&node),
            (Some(Spot::Node(a)), Spot::Node(b)) => (0..self.bands.len()).any(|band| ends(band).contains(&a) && ends(band).contains(&b)),
            _ => false,
        }
    }

    /// Draws all. Only what belongs to a touched place stays bright.
    pub fn draw(&self, canvas: &mut Canvas, value: impl Fn(f64) -> Option<String>, text: Color, back: Color, spot: Option<Spot>) {
        for (index, band) in self.bands.iter().enumerate() {
            let faint = match spot {
                Some(Spot::Band(touched)) if touched == index => TOUCHED,
                _ if self.belongs(spot, Spot::Band(index)) => FAINT,
                _ => FAINT * DIMMED,
            };
            let (from, to) = (self.nodes[band.source].color, self.nodes[band.target].color);
            let colors = [0.0, 0.25, 0.5, 0.75, 1.0].map(|part| to.mix(&from, part).with_alpha(faint));
            let ends = (band.stops[0].0, band.stops.last().map_or(0.0, |s| s.0));
            if self.vertical {
                canvas.shade(self.path(band), 0.0, ends, colors);
            } else {
                canvas.shade_across(self.path(band), ends, colors);
            }
        }
        for (index, node) in self.nodes.iter().enumerate() {
            let Rect { x, y, w, h } = self.rect(index);
            let bright = self.belongs(spot, Spot::Node(index));
            canvas.fill(format!("M {x:.2} {y:.2} h {w:.2} v {h:.2} h -{w:.2} Z"), if bright { node.color } else { node.color.with_alpha(DIMMED) });
            let amount = value(node.value);
            let texts: Vec<&str> = std::iter::once(node.label.as_str()).chain(amount.as_deref()).collect();
            let bar = self.bars[index];
            let (size, lines) = if self.vertical {
                label(&texts, bar.size + 6.0 * self.scale - 5.0, bar.size + 6.0 * self.scale - 3.0, f32::MAX)
            } else {
                label(&texts, self.step - 36.0, self.step - 36.0, bar.size + 8.0 * self.scale)
            };
            if size < LEAST {
                continue;
            }
            let top = if self.vertical { y + self.bar() + ASIDE - 2.0 } else { y + (h - size * lines.len() as f32) / 2.0 };
            for (number, line) in lines.iter().enumerate() {
                let middle = top + size * (number as f32 + 0.5);
                if self.vertical && middle > self.size.1 {
                    break;
                }
                let width = text_width(line, size, false);
                let left = if self.vertical { x + (w - width) / 2.0 } else { x + self.bar() + ASIDE };
                // An outline keeps the text apart from the bands behind it.
                if bright && !self.is_last(index) {
                    canvas.stroke(turned(line, left + width / 2.0, middle, size, Face::Regular, 0.0), back, 2.0);
                }
                canvas.text(line, left, middle, size, if bright { text } else { text.with_alpha(DIMMED) }, false, Align::Left);
            }
        }
    }
}

/// The largest size in which each word fits into `width`, and the lines with up to `room`.
fn label(texts: &[&str], width: f32, room: f32, height: f32) -> (f32, Vec<String>) {
    let widest = texts.iter().flat_map(|t| t.split_whitespace()).map(|w| text_width(w, FONT, false)).fold(1.0, f32::max);
    let mut size = FONT.min(FONT * width / widest);
    loop {
        let lines: Vec<String> = texts.iter().flat_map(|t| wrap(t, size, room + 0.01)).collect();
        if size < LEAST || lines.len() as f32 * size <= height {
            return (size, lines);
        }
        size -= 0.25;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, value: f64, index: usize) -> Node {
        Node { id: id.into(), label: id.into(), value, color: Color::default(), index, entity: None, group: None }
    }

    fn sample(vertical: bool) -> Sankey {
        let nodes = vec![node("grid", 4.0, 0), node("sun", 6.0, 0), node("home", 8.0, 1), node("sold", 2.0, 1), node("room", 3.0, 2), node("rest", 5.0, 3), node("lamp", 3.0, 3), node("none", 0.0, 3)];
        let links = [
            Link::new("grid", "home", Some(4.0)),
            Link::new("sun", "home", Some(4.0)),
            Link::new("sun", "sold", Some(9.0)),
            Link::new("home", "room", None),
            Link::new("room", "lamp", Some(3.0)),
            Link::new("home", "rest", Some(5.0)),
            Link::new("home", "none", Some(1.0)),
        ];
        Sankey::new(nodes, &links, if vertical { (300.0, 400.0) } else { (400.0, 300.0) }, vertical)
    }

    #[test]
    fn links_take_what_is_left() {
        let sankey = sample(false);
        assert_eq!(sankey.nodes.len(), 7);
        let bands: Vec<_> = sankey.bands.iter().map(|b| (sankey.nodes[b.source].id.as_str(), sankey.nodes[b.target].id.as_str(), b.value)).collect();
        assert_eq!(bands, [("grid", "home", 4.0), ("sun", "home", 4.0), ("sun", "sold", 2.0), ("home", "room", 3.0), ("room", "lamp", 3.0), ("home", "rest", 5.0)]);
    }

    #[test]
    fn an_enlarged_one_is_touched_where_it_is_drawn() {
        for vertical in [false, true] {
            let (plain, mut large) = (sample(vertical), sample(vertical));
            let roam = Roam { scale: 2.0, corner: (-0.5, -0.25), above: true };
            large.roam(&roam);
            let place = |(x, y): (f32, f32)| (x * 2.0 - 0.5 * plain.size.0, y * 2.0 - 0.25 * plain.size.1);
            for node in 0..plain.nodes.len() {
                let Rect { x, y, w, h } = plain.rect(node);
                let middle = (x + w / 2.0, y + h / 2.0);
                assert_eq!((plain.at(middle), large.at(place(middle))), (Some(Spot::Node(node)), Some(Spot::Node(node))));
                assert_eq!((large.rect(node).w, large.rect(node).h), (2.0 * w, 2.0 * h));
            }
            let (x, y) = plain.turn(60.0, plain.bands[0].stops[0].1 + 2.0);
            assert!(matches!(plain.at((x, y)), Some(Spot::Band(_))) && plain.at((x, y)) == large.at(place((x, y))));
        }
    }

    #[test]
    fn bars_fill_their_columns() {
        for vertical in [false, true] {
            let sankey = sample(vertical);
            let at = |id: &str| sankey.bars[sankey.nodes.iter().position(|n| n.id == id).unwrap()];
            assert_eq!([at("grid"), at("home"), at("room"), at("lamp")].map(|b| b.along), [0.0, 100.0, 200.0, 300.0]);
            // The lamp is behind its room, and above what passes that column.
            assert!(at("lamp").at < at("rest").at);
            assert!(sankey.bars.iter().all(|b| b.at >= MARGIN + GAP - 0.01 && b.at + b.size <= 300.0 - MARGIN));
            assert!((at("sun").size / at("grid").size - 1.5).abs() < 0.03);
            // The band to the rest passes one column.
            assert_eq!(sankey.bands[5].stops.len(), 4);
        }
    }

    #[test]
    fn small_values_keep_a_pixel() {
        assert_eq!(ratio(&[50.0, 50.0], 100.0, 0.0), 1.0);
        let scale = ratio(&[1000.0, 0.1, 0.1], 100.0, 0.0);
        assert!((1000.2 / scale - 98.0).abs() < 0.01);
        assert_eq!(ratio(&[10.0], 100.0, 2.0), 2.0);
        assert!(ratio(&[10.0, 1.0], -5.0, 0.0).is_finite());
    }

    #[test]
    fn a_touch_finds_bars_and_bands() {
        let sankey = sample(false);
        let grid = sankey.rect(0);
        assert_eq!(sankey.at((grid.x + 3.0, grid.y + 3.0)), Some(Spot::Node(0)));
        assert_eq!(sankey.at((60.0, grid.y + 20.0)), Some(Spot::Band(0)));
        let lamp = sankey.nodes.iter().position(|n| n.id == "lamp").unwrap();
        assert_eq!(sankey.at((380.0, sankey.rect(lamp).y + 5.0)), Some(Spot::Node(lamp)));
        assert_eq!(sankey.at((160.0, 0.0)), None);
        assert_eq!(sankey.band(2), ("sun", "sold", 2.0));
        assert!(sankey.belongs(Some(Spot::Node(0)), Spot::Band(0)) && !sankey.belongs(Some(Spot::Node(0)), Spot::Band(4)));
    }

    #[test]
    fn labels_get_smaller_to_fit() {
        assert_eq!(label(&["Short"], 100.0, 100.0, 20.0), (12.0, vec!["Short".to_string()]));
        let (size, lines) = label(&["Untracked consumption", "1.45 kWh"], 60.0, 60.0, 200.0);
        assert!(size < 12.0 && lines == ["Untracked", "consumption", "1.45 kWh"]);
        assert!(label(&["Two words"], 40.0, 40.0, 14.0).0 < 9.0);
        assert!(label(&["Unreadable"], 2.0, 2.0, 14.0).0 < LEAST);
    }
}
