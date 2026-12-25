//! The small graph at the bottom of sensor and entity cards.

use crate::canvas::Canvas;
use crate::cards::flag;
use crate::store::Feed;
use serde_json::Value;
use slint::Color;
use std::collections::BTreeMap;
use std::fmt::Write;

pub struct Footer {
    pub entity: String,
    pub hours: f64,
    fine: bool,
    min: Option<f64>,
    max: Option<f64>,
}

impl Footer {
    pub fn of(card: &Value) -> Option<Self> {
        let source = match card["type"].as_str() {
            Some("sensor") if card["graph"] == "line" => card,
            // At an edge of another card.
            Some("graph") => card,
            Some("entity" | "statistic") if card["footer"]["type"] == "graph" => &card["footer"],
            _ => return None,
        };
        let hours = &source["hours_to_show"];
        Some(Self {
            entity: source["entity"].as_str()?.to_string(),
            hours: hours.as_f64().or_else(|| hours.as_str()?.parse().ok()).filter(|h| *h > 0.0).unwrap_or(24.0),
            fine: source["detail"] == 2,
            min: source["limits"]["min"].as_f64(),
            max: source["limits"]["max"].as_f64(),
        })
    }

    /// The feature `trend-graph` of a tile.
    pub fn trend(entity: &str, feature: &Value) -> Self {
        Self {
            entity: entity.to_string(),
            hours: feature["hours_to_show"].as_f64().filter(|h| *h > 0.0).unwrap_or(24.0),
            fine: flag(&feature["detail"], true),
            min: None,
            max: None,
        }
    }

    pub fn feed(&self) -> Feed {
        Feed::History { entities: vec![self.entity.clone()], hours: self.hours.to_string() }
    }
}

/// Rounds down to a length that divides time evenly.
fn frame(step: f64) -> f64 {
    const DAY: f64 = 86400.0;
    const SIZES: [f64; 24] = [
        1.0, 2.0, 3.0, 5.0, 10.0, 15.0, 20.0, 30.0, 60.0, 120.0, 180.0, 300.0, 600.0, 900.0, 1200.0, 1800.0,
        3600.0, 7200.0, 10800.0, 14400.0, 21600.0, 28800.0, 43200.0, DAY,
    ];
    if step >= DAY {
        return (step / DAY).floor() * DAY;
    }
    SIZES.into_iter().rev().find(|s| *s <= step).unwrap_or(1.0)
}

/// Reduces many readings to one mean, or lowest and highest value, per frame.
fn sample(data: &[(f64, f64)], details: f64, start: f64, end: f64, mean: bool) -> Vec<(f64, f64)> {
    if data.len() as f64 <= details {
        return data.to_vec();
    }
    let step = frame(((end - start) / details.floor()).ceil());
    let mut frames: BTreeMap<i64, Vec<(f64, f64)>> = BTreeMap::new();
    for point in data {
        frames.entry((point.0 / step).floor() as i64).or_default().push(*point);
    }
    let mut out = vec![];
    for points in frames.values() {
        if mean {
            let n = points.len() as f64;
            out.push((points.iter().map(|p| p.0).sum::<f64>() / n, points.iter().map(|p| p.1).sum::<f64>() / n));
            continue;
        }
        let first = |better: fn(f64, f64) -> bool| {
            points.iter().skip(1).fold(points[0], |a, b| if better(b.1, a.1) { *b } else { a })
        };
        let (low, high) = (first(|a, b| a < b), first(|a, b| a > b));
        if low.0 > high.0 {
            out.push(high);
        }
        out.push(low);
        if low.0 < high.0 {
            out.push(high);
        }
    }
    out
}

/// A sensor that does not change sends nothing. Across such a stretch the line
/// stays level instead of turning into a trend that never happened.
fn hold(data: &[(f64, f64)], unknown_after: &[bool], sampled: Vec<(f64, f64)>, details: f64, start: f64, end: f64, mean: bool) -> Vec<(f64, f64)> {
    let Some(first) = data.first() else { return sampled };
    let width = end - first.0;
    if data.len() < 2 || width <= 0.0 {
        return sampled;
    }
    let widest = ((end - start) / details.floor().max(1.0)).ceil();
    let next_time = |i: usize| data.get(i + 1).map_or(end, |p| p.0);
    let quiet: Vec<usize> = (0..data.len())
        .filter(|&i| {
            let distance = next_time(i) - data[i].0;
            let others = (width - distance).max(0.0) / (data.len() - 1) as f64;
            let spacing = if others > 0.0 { others } else { distance / 10.0 };
            !unknown_after[i]
                && distance > 3.0 * spacing
                && ((i == 0 && first.0 <= start) || (distance > 0.1 * width && distance > widest))
        })
        .collect();
    if quiet.is_empty() {
        return sampled;
    }
    let quiet_width: f64 = quiet.iter().map(|&i| next_time(i) - data[i].0).sum();
    let spacing = (width - quiet_width) / (sampled.len().max(2) - 1) as f64;
    let mut out = vec![];
    let mut rest = sampled.into_iter().peekable();
    for index in quiet {
        let (at, value) = data[index];
        let until = next_time(index);
        let step = (if spacing > 0.0 { spacing } else { (until - at) / 10.0 }).min((until - at) / 4.0);
        while let Some(p) = rest.next_if(|p| p.0 <= at) {
            out.push(p);
        }
        if out.last() != Some(&(at, value)) {
            out.push((at, value));
        }
        let mut moved = vec![];
        while let Some(p) = rest.next_if(|p| p.0 < until) {
            moved.push((until, p.1));
        }
        out.extend([(at + step, value), (until - 2.0 * step, value), (until - step, value)]);
        out.extend(moved);
        if let Some(resumed) = data.get(index + 1).filter(|_| !mean)
            && rest.peek() != Some(resumed)
        {
            out.push(*resumed);
        }
    }
    out.extend(rest);
    out
}

/// The lowest and highest value that a graph shows, with some space around those of the line,
/// and where the area below the line ends: 1 is the lower edge and 0 the upper one.
/// The area lies between the line and zero, as far as that is visible.
pub fn limits(low: f64, high: f64) -> (f64, f64, f32) {
    let range = if high > low { high - low } else { low * 0.1 };
    let (low, high) = (low - range * 0.1, high + range * 0.1);
    let origin = if high < 0.0 {
        0.0
    } else if low < 0.0 && high > low {
        high / (high - low)
    } else {
        1.0
    };
    (low, high, origin as f32)
}

/// Points of the graph in an area whose origin is at the top left, and the height at which its area ends.
fn points(footer: &Footer, readings: &[(f64, Option<f64>)], start: f64, end: f64, (width, height): (f32, f32)) -> (Vec<(f32, f32)>, f32) {
    let mut data: Vec<(f64, f64)> = vec![];
    let mut unknown_after = vec![];
    for (at, value) in readings {
        match value {
            Some(value) => {
                data.push((at.max(start), *value));
                unknown_after.push(false);
            }
            None => {
                if let Some(last) = unknown_after.last_mut() {
                    *last = true;
                }
            }
        }
    }
    let details = if footer.fine { f64::from(width / 5.0).max(footer.hours) } else { footer.hours }.max(10.0);
    let sampled = sample(&data, details, start, end, !footer.fine);
    let line = hold(&data, &unknown_after, sampled, details, start, end, !footer.fine);
    let Some(first) = line.first() else { return (vec![], height) };
    let low = line.iter().map(|p| p.1).fold(footer.min.unwrap_or(first.1), f64::min);
    let high = line.iter().map(|p| p.1).fold(footer.max.unwrap_or(first.1), f64::max);
    let (low, high, origin) = limits(low, high);
    let scale = if high == low { 1.0 } else { high - low };
    let mut out: Vec<(f32, f32)> = line
        .iter()
        .map(|p| {
            let x = ((p.0 - start) / (end - start)) as f32 * width;
            (x, height - ((p.1 - low) / scale) as f32 * height)
        })
        .collect();
    out.push((width, out[out.len() - 1].1));
    (out, height * origin)
}

/// A curve from the middle of one stretch to the middle of the next.
pub fn curve(points: &[(f32, f32)], (left, top): (f32, f32)) -> String {
    let Some(first) = points.first() else { return String::new() };
    let mut path = format!("M {:.2} {:.2}", left + first.0, top + first.1);
    let mut last = *first;
    for (index, p) in points.iter().enumerate() {
        let (x, y) = ((last.0 + p.0) / 2.0, (last.1 + p.1) / 2.0);
        if index == 0 {
            let _ = write!(path, " L {:.2} {:.2}", left + x, top + y);
        } else {
            let _ = write!(path, " Q {:.2} {:.2} {:.2} {:.2}", left + last.0, top + last.1, left + x, top + y);
        }
        last = *p;
    }
    let _ = write!(path, " Q {0:.2} {1:.2} {0:.2} {1:.2}", left + last.0, top + last.1);
    path
}

/// Draws the graph with its lower left corner at the given place. `radius` is
/// that of the corners below.
pub fn draw(canvas: &mut Canvas, footer: &Footer, readings: &[(f64, Option<f64>)], now: f64, left: f32, bottom: f32, size: (f32, f32), radius: f32, color: Color) -> bool {
    let end = (now / 60.0).floor() * 60.0;
    let end = readings.last().map_or(end, |r| end.max(r.0.min(now)));
    let (points, origin) = points(footer, readings, end - footer.hours * 3600.0, end, size);
    let Some(first) = points.first() else { return false };
    let top = bottom - size.1;
    let path = curve(&points, (left, top));
    let last = points[points.len() - 1];
    // Where the area ends above the lower edge, less of the corners is left.
    let radius = (radius - (size.1 - origin)).max(0.0);
    let bottom = top + origin;
    // The area follows the round corners of the card.
    let right = left + last.0;
    let corner = |y: f32| (top + y).max(bottom - radius);
    // With readings from later on, the area rises from the corner to the first one.
    let end = if first.0 > radius {
        String::new()
    } else {
        format!("Q {left:.2} {bottom:.2} {left:.2} {:.2} ", corner(first.1))
    };
    let area = format!(
        "{path} L {right:.2} {:.2} Q {right:.2} {bottom:.2} {:.2} {bottom:.2} L {:.2} {bottom:.2} {end}Z",
        corner(last.1), right - radius, left + radius
    );
    canvas.fill(area, color.with_alpha(0.1));
    canvas.stroke(path, color.with_alpha(0.8), 2.0);
    true
}

/// Whether the icon is coloured. Sensors are not, unlike lights.
pub fn colored(card: &Value, light: bool) -> bool {
    card["color"].is_string() || flag(&card["state_color"], light && card["type"] != "sensor")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn footer(more: Value) -> Footer {
        let mut card = json!({"type": "sensor", "entity": "sensor.a", "graph": "line", "hours_to_show": 24});
        card.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        Footer::of(&card).unwrap()
    }

    #[test]
    fn only_cards_with_a_graph_have_a_footer() {
        assert!(Footer::of(&json!({"type": "sensor", "entity": "sensor.a"})).is_none());
        assert!(Footer::of(&json!({"type": "sensor", "entity": "sensor.a", "graph": "none"})).is_none());
        let footer = Footer::of(&json!({"type": "entity", "entity": "light.a", "footer": {"type": "graph", "entity": "sensor.b"}}));
        assert_eq!(footer.unwrap().entity, "sensor.b");
    }

    #[test]
    fn points_cover_the_width_and_stay_inside() {
        let day = 86400.0;
        let readings: Vec<_> = (0..500).map(|i| (f64::from(i) * day / 500.0, Some(f64::from(i % 50)))).collect();
        for more in [json!({}), json!({"detail": 2}), json!({"limits": {"min": -10, "max": 90}})] {
            let points = points(&footer(more), &readings, 0.0, day, (200.0, 40.0)).0;
            assert!(points.iter().all(|p| (-0.1..=200.1).contains(&p.0) && (-0.1..=40.1).contains(&p.1)), "{points:?}");
            assert_eq!(points.last().unwrap().0, 200.0);
            assert!(points.len() < 100, "{}", points.len());
        }
    }

    #[test]
    fn the_area_ends_at_zero() {
        assert_eq!(limits(10.0, 20.0), (9.0, 21.0, 1.0));
        assert_eq!(limits(-20.0, -10.0), (-21.0, -9.0, 0.0));
        assert_eq!(limits(-5.0, 5.0), (-6.0, 6.0, 0.5));
    }

    #[test]
    fn a_quiet_sensor_is_drawn_level() {
        // Changes in the first hours, then nothing until just before the end.
        let mut readings: Vec<_> = (0..12).map(|i| (f64::from(i) * 600.0, Some(10.0 + f64::from(i % 2)))).collect();
        readings.push((80000.0, Some(20.0)));
        let line = points(&footer(json!({})), &readings, 0.0, 86400.0, (240.0, 48.0)).0;
        // One stretch without a slope covers most of the graph.
        let level = line.windows(2).find(|w| w[1].0 - w[0].0 > 150.0).unwrap();
        assert_eq!(level[0].1, level[1].1);
        assert!(points(&footer(json!({})), &[(0.0, None)], 0.0, 10.0, (100.0, 20.0)).0.is_empty());
    }
}
