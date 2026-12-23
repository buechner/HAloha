//! Places the events of a week row below each other.
//!
//! A port of the rules of FullCalendar 7 (MIT), see NOTICE.md: events that do
//! not fit become "+2 more", and longer events may be cut around such days.

use std::collections::HashMap;

/// An event in the columns from `start` up to but not including `end`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub height: f32,
}

/// The part of an event that is shown or hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Slice {
    /// Index of the event.
    pub source: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Default, PartialEq)]
pub struct Layout {
    /// With the distance from the top.
    pub visible: Vec<(Slice, f32)>,
    pub hidden: Vec<Slice>,
}

type Range = (usize, usize);
type Levels = Vec<Vec<Slice>>;
type Coords = HashMap<Slice, f32>;

const MAX_SLICES: usize = 3;
const EXTRA_SLICE_PENALTY: f32 = 0.15;
const TOLERANCE: f32 = 0.001;

fn meets(a: Range, b: Range) -> bool {
    a.0 < b.1 && b.0 < a.1
}

/// What is left of a range without the covered ones, which are sorted.
fn subtract(range: Range, covered: &[Range]) -> Vec<Range> {
    let mut rest = vec![];
    let mut cursor = range.0;
    for &(start, end) in covered {
        if end <= cursor {
            continue;
        }
        if start >= range.1 {
            break;
        }
        if start > cursor {
            rest.push((cursor, start.min(range.1)));
        }
        cursor = cursor.max(end);
    }
    if cursor < range.1 {
        rest.push((cursor, range.1));
    }
    rest
}

/// Adds a range to sorted ones and joins those that overlap.
fn unite(ranges: &mut Vec<Range>, new: Range) {
    let mut joined = new;
    ranges.retain(|&old| {
        let apart = !meets(old, new);
        if !apart {
            joined = (joined.0.min(old.0), joined.1.max(old.1));
        }
        apart
    });
    ranges.push(joined);
    ranges.sort_unstable();
}

impl Slice {
    fn range(&self) -> Range {
        (self.start, self.end)
    }
    fn part(&self, (start, end): Range) -> Slice {
        Slice { start, end, ..*self }
    }
    fn order(&self) -> (usize, usize, std::cmp::Reverse<usize>) {
        (self.source, self.start, std::cmp::Reverse(self.end))
    }
}

fn insert(level: &mut Vec<Slice>, slice: Slice) {
    let at = level.partition_point(|s| s.start < slice.start);
    level.insert(at, slice);
}

fn occupants(level: &[Slice], range: Range) -> impl Iterator<Item = &Slice> {
    level.iter().filter(move |s| meets(s.range(), range))
}

struct Placement<'a> {
    spans: &'a [Span],
    /// Whether no event may fill a gap above an earlier one.
    strict: bool,
}

/// Lays out events, which are in the order of their importance. Without a
/// height, all of them are shown. `link` is the height of "+2 more".
pub fn place(spans: &[Span], strict: bool, height: Option<f32>, link: f32) -> Layout {
    let placement = Placement { spans, strict };
    let (levels, excluded) = placement.levels(height.map(|height| {
        let least = spans.iter().map(|s| s.height).fold(f32::INFINITY, f32::min).max(1.0);
        8.max((height / least).ceil() as usize)
    }));
    let limit = height.unwrap_or(f32::INFINITY);
    let (levels, coords, mut extra) = placement.stack(&levels, limit);
    let Some(height) = height else {
        let visible = levels.iter().flatten().map(|s| (*s, coords[s])).collect();
        return Layout { visible, hidden: vec![] };
    };
    extra.extend(excluded);
    extra.sort_by_key(Slice::order);
    let link_top = (height - link).max(0.0);
    let (levels, mut hidden) = placement.add(levels, extra, |range, levels: &Levels| {
        // A link stands below the last event, and in its place if there is no more space.
        for (index, level) in levels.iter().enumerate().rev() {
            let mut found = occupants(level, range).peekable();
            if found.peek().is_some() {
                let above = found.all(|s| coords.get(s).is_some_and(|y| y + spans[s.source].height <= link_top + TOLERANCE));
                return if above { index + 1 } else { index };
            }
        }
        0
    });
    let (_, mut coords, _) = placement.stack(&levels, f32::INFINITY);
    placement.prune(&levels, &mut hidden, &mut coords, height, link_top);
    let visible = levels.iter().flatten().filter_map(|s| Some((*s, *coords.get(s)?))).collect();
    Layout { visible, hidden }
}

impl Placement<'_> {
    /// Fills levels without looking at heights.
    fn levels(&self, most: Option<usize>) -> (Levels, Vec<Slice>) {
        let mut levels: Levels = vec![];
        let mut excluded = vec![];
        for (source, span) in self.spans.iter().enumerate() {
            let slice = Slice { source, start: span.start, end: span.end };
            let free = |level: &Vec<Slice>| occupants(level, slice.range()).next().is_none();
            let index = if self.strict {
                levels.iter().rposition(|l| !free(l)).map_or(0, |i| i + 1)
            } else {
                levels.iter().position(free).unwrap_or(levels.len())
            };
            if most.is_some_and(|most| index >= most) {
                excluded.push(slice);
                continue;
            }
            if index == levels.len() {
                levels.push(vec![]);
            }
            insert(&mut levels[index], slice);
        }
        (levels, excluded)
    }

    /// Gives every slice its distance from the top. What is lower than the limit is left out.
    fn stack(&self, levels: &Levels, limit: f32) -> (Levels, Coords, Vec<Slice>) {
        let mut placed: Levels = vec![];
        let mut coords = Coords::new();
        let mut excluded = vec![];
        for slice in levels.iter().flatten() {
            let (mut top, mut index) = (0.0f32, 0);
            for (i, level) in placed.iter().enumerate() {
                for other in occupants(level, slice.range()) {
                    top = top.max(coords[other] + self.spans[other.source].height);
                    index = i + 1;
                }
            }
            if top + self.spans[slice.source].height > limit + TOLERANCE {
                excluded.push(*slice);
                continue;
            }
            if index == placed.len() {
                placed.push(vec![]);
            }
            insert(&mut placed[index], *slice);
            coords.insert(*slice, top);
        }
        (placed, coords, excluded)
    }

    /// Puts events that did not fit into the gaps, whole or in parts.
    fn add(&self, mut levels: Levels, extra: Vec<Slice>, link_level: impl Fn(Range, &Levels) -> usize) -> (Levels, Vec<Slice>) {
        enum Work {
            Fire(Slice),
            Link(Range),
        }
        let mut hidden = vec![];
        let mut covered: Vec<Range> = vec![];
        let mut reserved: Vec<(Range, usize)> = vec![];
        let mut work: Vec<Work> = extra.into_iter().rev().map(Work::Fire).collect();
        while let Some(item) = work.pop() {
            let mut hide = |slice: Slice, work: &mut Vec<Work>| {
                hidden.push(slice);
                work.extend(subtract(slice.range(), &covered).into_iter().rev().map(Work::Link));
                unite(&mut covered, slice.range());
            };
            match item {
                Work::Fire(slice) => {
                    let (least, most) = self.fence(slice, &levels, &reserved);
                    if let Some(index) = (least..most).find(|i| occupants(&levels[*i], slice.range()).next().is_none()) {
                        insert(&mut levels[index], slice);
                        continue;
                    }
                    let Some((index, parts)) = self.best_parts(slice, &levels, &reserved) else {
                        hide(slice, &mut work);
                        continue;
                    };
                    for part in &parts {
                        insert(&mut levels[index], slice.part(*part));
                    }
                    for rest in subtract(slice.range(), &parts) {
                        hide(slice.part(rest), &mut work);
                    }
                }
                Work::Link(range) => {
                    if levels.is_empty() {
                        continue;
                    }
                    let index = link_level(range, &levels);
                    reserved.push((range, index));
                    for level in levels.iter_mut().skip(index) {
                        let victims: Vec<Slice> = occupants(level, range).copied().collect();
                        for victim in victims {
                            level.retain(|s| *s != victim);
                            hide(victim.part((victim.start.max(range.0), victim.end.min(range.1))), &mut work);
                            let rest = subtract(victim.range(), &[range]);
                            work.extend(rest.into_iter().rev().map(|r| Work::Fire(victim.part(r))));
                        }
                    }
                }
            }
        }
        (levels, hidden)
    }

    /// The levels in which a slice may be.
    fn fence(&self, slice: Slice, levels: &Levels, reserved: &[(Range, usize)]) -> (usize, usize) {
        let links = reserved.iter().filter(|(range, _)| meets(*range, slice.range())).map(|r| r.1);
        let (mut least, mut most) = (0, links.fold(levels.len(), usize::min));
        if self.strict {
            for (index, level) in levels.iter().enumerate() {
                for other in occupants(level, slice.range()) {
                    if other.source < slice.source {
                        least = least.max(index + 1);
                    } else if other.source > slice.source {
                        most = most.min(index);
                    }
                }
            }
        }
        (least, most)
    }

    /// The level that shows most of a slice, with few cuts.
    fn best_parts(&self, slice: Slice, levels: &Levels, reserved: &[(Range, usize)]) -> Option<(usize, Vec<Range>)> {
        let mut best: Option<(f32, usize, Vec<Range>)> = None;
        let whole = slice.end - slice.start;
        for (index, level) in levels.iter().enumerate() {
            let mut blockers: Vec<Range> = occupants(level, slice.range()).map(Slice::range).collect();
            reserved.iter().filter(|r| index >= r.1).for_each(|r| unite(&mut blockers, r.0));
            let mut runs = subtract(slice.range(), &blockers);
            runs.retain(|run| {
                let (least, most) = self.fence(slice.part(*run), levels, reserved);
                (least..most).contains(&index)
            });
            runs.sort_by_key(|r| (std::cmp::Reverse(r.1 - r.0), r.0));
            let mut shown = 0;
            for count in 1..=runs.len().min(MAX_SLICES) {
                shown += runs[count - 1].1 - runs[count - 1].0;
                if shown >= whole {
                    break;
                }
                let score = shown as f32 / whole as f32 - EXTRA_SLICE_PENALTY * (count - 1) as f32;
                let better = best.as_ref().is_none_or(|(s, _, parts)| score > *s || score == *s && count < parts.len());
                if better {
                    best = Some((score, index, runs[..count].to_vec()));
                }
            }
        }
        best.map(|(_, index, mut parts)| {
            parts.sort_unstable();
            (index, parts)
        })
    }

    /// Hides what reaches below the row or into a link.
    fn prune(&self, levels: &Levels, hidden: &mut Vec<Slice>, coords: &mut Coords, height: f32, link_top: f32) {
        let mut covered: Vec<Range> = vec![];
        hidden.iter().for_each(|s| unite(&mut covered, s.range()));
        let too_low = |slice: &Slice, coords: &Coords, covered: &[Range]| {
            coords.get(slice).is_some_and(|y| {
                let bottom = y + self.spans[slice.source].height;
                bottom > height + TOLERANCE
                    || bottom > link_top + TOLERANCE && covered.iter().any(|c| meets(*c, slice.range()))
            })
        };
        let all = || levels.iter().flatten();
        let mut queue: Vec<Slice> = all().filter(|s| too_low(s, coords, &covered)).copied().collect();
        let mut next = 0;
        while let Some(slice) = queue.get(next).copied() {
            next += 1;
            if !too_low(&slice, coords, &covered) {
                continue;
            }
            coords.remove(&slice);
            hidden.push(slice);
            let fresh = subtract(slice.range(), &covered);
            unite(&mut covered, slice.range());
            let left: Levels = levels.iter().map(|l| l.iter().filter(|s| coords.contains_key(s)).copied().collect()).collect();
            coords.extend(self.stack(&left, f32::INFINITY).1);
            for range in fresh {
                queue.extend(all().filter(|s| meets(s.range(), range) && too_low(s, coords, &covered)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(spans: &[(usize, usize, f32)], strict: bool, height: f32, link: f32) -> (String, String) {
        let spans: Vec<Span> = spans.iter().map(|&(start, end, height)| Span { start, end, height }).collect();
        let layout = place(&spans, strict, Some(height), link);
        let mut visible: Vec<String> = layout.visible.iter().map(|(s, y)| format!("{}:{}-{}@{y:.1}", s.source, s.start, s.end)).collect();
        let mut hidden: Vec<String> = layout.hidden.iter().map(|s| format!("{}:{}-{}", s.source, s.start, s.end)).collect();
        visible.sort();
        hidden.sort();
        (visible.join(" "), hidden.join(" "))
    }

    /// Results of FullCalendar 7.1.5 for the same events.
    #[test]
    fn places_events_like_fullcalendar() {
        let wide = [(1, 3, 24.2), (2, 3, 24.2), (2, 3, 24.2), (2, 3, 24.2), (2, 3, 24.2), (2, 3, 24.2)];
        let (visible, hidden) = show(&wide, false, 121.6, 20.0);
        assert_eq!(visible, "0:1-3@0.0 1:2-3@24.2 2:2-3@48.4 3:2-3@72.6");
        assert_eq!(hidden, "4:2-3 5:2-3");
        // A long event is cut where only the link has space.
        let narrow = [(0, 5, 22.6), (2, 3, 22.6), (2, 3, 9.0)];
        let (visible, hidden) = show(&narrow, true, 28.7, 22.0);
        assert_eq!(visible, "0:0-2@0.0 0:3-5@0.0");
        assert_eq!(hidden, "0:2-3 1:2-3 2:2-3");
        // Without enough space, only links are left.
        assert_eq!(show(&narrow, true, 20.0, 22.0).0, "");
    }

    #[test]
    fn shows_all_events_without_a_limit() {
        let spans = [Span { start: 0, end: 2, height: 10.0 }, Span { start: 1, end: 3, height: 10.0 }, Span { start: 2, end: 3, height: 10.0 }];
        let tops = |strict| {
            let mut all = place(&spans, strict, None, 0.0).visible;
            all.sort_by_key(|(s, _)| s.source);
            all.into_iter().map(|v| v.1).collect::<Vec<_>>()
        };
        assert_eq!(tops(false), [0.0, 10.0, 0.0]);
        assert_eq!(tops(true), [0.0, 10.0, 20.0]);
    }
}
