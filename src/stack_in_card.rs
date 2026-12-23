//! The custom cards `stack-in-card` and `vertical-stack-in-card`: several
//! cards that look like one.
//!
//! Sizes follow versions 0.2.0 and 1.1.4 of the originals. Unlike there, the
//! cards in a `stack-in-card` lose their borders too, which is what it is for;
//! today's Home Assistant would show them unless a style hides them.

use crate::Kind;
use crate::card::{Card, GridSize};
use crate::cards::{BORDER, Builder, GAP, Keep, TITLE, flag};
use crate::grid::Rect;
use serde_json::{Value, json};

pub(crate) enum StackInCard {
    /// `stack-in-card`, which contains a stack of Home Assistant.
    Stack,
    /// `vertical-stack-in-card`, whose cards touch each other.
    Vertical,
}

fn divider(card: &Value) -> bool {
    card["type"] == "divider"
}

impl StackInCard {
    fn horizontal(&self, card: &Value) -> bool {
        match self {
            Self::Stack => card["mode"] == "horizontal",
            Self::Vertical => flag(&card["horizontal"], false),
        }
    }

    /// Runs `work` with the look that the cards inside have.
    fn inside<T>(&self, ui: &mut Builder, card: &Value, frame: Option<Rect>, work: impl FnOnce(&mut Builder) -> T) -> T {
        let outer = (ui.flat, ui.bare, ui.keep, ui.edge, ui.frame);
        let keep = |key: &str| flag(&card["keep"][key], false);
        (ui.flat, ui.keep) = match self {
            Self::Stack => (!keep("border_radius"), Keep { background: keep("background"), border: true, shadow: keep("box_shadow") }),
            Self::Vertical => (false, Keep { background: true, ..Default::default() }),
        };
        ui.bare = true;
        // The place for the border is outside of the card.
        ui.edge = BORDER;
        ui.frame = frame.filter(|_| ui.flat);
        let result = work(ui);
        (ui.flat, ui.bare, ui.keep, ui.edge, ui.frame) = outer;
        result
    }

    /// Places of the cards inside, and the height of the whole card.
    fn layout<'c>(&self, ui: &mut Builder, card: &'c Value, width: f32) -> (Vec<(&'c Value, Rect)>, f32) {
        let children = ui.children(card);
        let count = children.len().max(1) as f32;
        let (gap, padding) = match self {
            Self::Stack => (GAP, if flag(&card["keep"]["outer_padding"], flag(&card["keep"]["margin"], false)) { 8.0 } else { 0.0 }),
            Self::Vertical => (0.0, 0.0),
        };
        let left = BORDER / 2.0 + padding;
        let top = left + if title(card) { TITLE } else { 0.0 };
        let inner = (width - 2.0 * left).max(0.0);
        let height = |ui: &mut Builder, child: &Value, w: f32| if divider(child) { 1.0 } else { ui.measure(child, w).max(0.0) };
        let mut out = vec![];
        let end = if self.horizontal(card) {
            let weight = |child: &Value| match self {
                Self::Stack => 1.0,
                Self::Vertical => child["grid_options"]["columns"].as_f64().filter(|c| *c > 0.0).unwrap_or(1.0) as f32,
            };
            let part = (inner - gap * (count - 1.0)).max(0.0) / children.iter().map(|c| weight(c)).sum::<f32>().max(1.0);
            let mut x = left;
            for child in children {
                let w = part * weight(child);
                out.push((child, Rect { x, y: top, w, h: height(ui, child, w) }));
                x += w + gap;
            }
            let highest = out.iter().map(|(_, r)| r.h).fold(0.0, f32::max);
            out.iter_mut().for_each(|(_, r)| r.h = highest);
            top + highest
        } else {
            let mut y = top;
            for child in children {
                let h = height(ui, child, inner);
                out.push((child, Rect { x: left, y, w: inner, h }));
                y += h + gap;
            }
            if out.is_empty() { y } else { y - gap }
        };
        (out, end + left)
    }
}

fn title(card: &Value) -> bool {
    card["title"].as_str().is_some_and(|t| !t.is_empty())
}

impl Card for StackInCard {
    fn masonry_size(&self, ui: &Builder, card: &Value) -> f32 {
        let sizes = card["cards"].as_array().into_iter().flatten().map(|c| ui.card_size(c));
        match self {
            Self::Stack if self.horizontal(card) => sizes.fold(0.0, f32::max),
            _ => sizes.sum(),
        }
    }

    fn grid_size(&self, _card: &Value) -> GridSize {
        match self {
            Self::Stack => GridSize::default(),
            Self::Vertical => GridSize { min_columns: 3, ..Default::default() },
        }
    }

    fn height(&self, ui: &mut Builder, card: &Value, width: f32) -> f32 {
        self.inside(ui, card, None, |ui| self.layout(ui, card, width).1)
    }

    fn draw(&self, ui: &mut Builder, card: &Value, area: Rect) {
        if !card["cards"].is_array() {
            return ui.notice(area, "This card has no cards");
        }
        let (mut places, height) = self.inside(ui, card, None, |ui| self.layout(ui, card, area.w));
        // Only cards beside each other fill a higher area.
        let spare = match self {
            Self::Vertical if self.horizontal(card) => (area.h - height).max(0.0),
            _ => 0.0,
        };
        places.iter_mut().for_each(|(_, place)| place.h += spare);
        let frame = Rect { h: height + spare, ..area };
        ui.passive(Kind::Surface, frame, |_| {});
        if title(card) {
            let head = Rect { x: area.x + 1.0, y: area.y + 1.0, w: area.w - BORDER, h: TITLE };
            ui.title(&json!({"title": card["title"]}), head, 20.0);
        }
        self.inside(ui, card, Some(frame), |ui| {
            for (child, place) in places {
                let place = Rect { x: area.x + place.x, y: area.y + place.y, ..place };
                if divider(child) {
                    ui.passive(Kind::Divider, place, |_| {});
                } else {
                    ui.place(child, place);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Item;
    use crate::cards::View;
    use crate::client::feeds_of;
    use crate::store::Store;

    fn store() -> Store {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "sensor.a": {"s": "1", "a": {}, "lc": 1.0}, "light.a": {"s": "on", "a": {}, "lc": 1.0},
        }}));
        store
    }

    fn view(card: Value) -> View {
        let store = store();
        Builder::new(&store, 416.0, true, 0.0).view(&json!({"sections": [{"cards": [card]}]}))
    }

    fn graph() -> Value {
        json!({"type": "custom:mini-graph-card", "entities": ["sensor.a"]})
    }

    fn button() -> Value {
        json!({"type": "custom:button-card", "entity": "light.a", "styles": {"card": [{"height": "50px"}, {"background": "red"}]}})
    }

    /// Place of an item in the card, as whole pixels.
    fn place(view: &View, index: usize) -> [i32; 4] {
        let (card, i) = (&view.items[0], &view.items[index]);
        [i.x - card.x, i.y - card.y, i.w, i.h].map(|v| v.round() as i32)
    }

    // The places are those of the originals in a browser. The graph alone is
    // 194 pixels high, and in a card it lacks the border around it.
    #[test]
    fn places_cards_like_the_originals() {
        let stack = view(json!({"type": "custom:stack-in-card", "cards": [graph(), graph()]}));
        assert_eq!((place(&stack, 0), stack.items.len()), ([0, 0, 400, 394], 3));
        assert_eq!((place(&stack, 1), place(&stack, 2)), ([0, 0, 400, 194], [0, 200, 400, 194]));

        let touching = view(json!({"type": "custom:vertical-stack-in-card", "cards": [graph(), {"type": "divider"}, graph()]}));
        assert_eq!(place(&touching, 0), [0, 0, 400, 387]);
        assert_eq!((place(&touching, 2), place(&touching, 3)), ([1, 193, 398, 1], [0, 193, 400, 194]));

        let padded = view(json!({"type": "custom:stack-in-card", "title": "A", "keep": {"margin": true}, "cards": [graph()]}));
        assert_eq!(padded.items[1].kind, Kind::Title);
        assert_eq!(place(&padded, 2), [8, 81, 384, 191]);

        let beside = view(json!({"type": "custom:vertical-stack-in-card", "horizontal": true, "cards": [
            {"type": "custom:mini-graph-card", "entities": ["sensor.a"], "grid_options": {"columns": 2}}, graph(), graph(),
        ]}));
        assert_eq!([1, 2, 3].map(|i| place(&beside, i)[0]), [0, 199, 299]);
        assert_eq!([1, 2, 3].map(|i| place(&beside, i)[2]), [201, 102, 102]);
        assert!((1..4).all(|i| beside.items[i].h == beside.items[0].h));
        let beside = view(json!({"type": "custom:stack-in-card", "mode": "horizontal", "cards": [graph(), graph(), graph()]}));
        assert_eq!([1, 2, 3].map(|i| place(&beside, i)[0]), [0, 135, 271]);
    }

    #[test]
    fn cards_inside_look_like_one() {
        let look = |item: &Item| (item.bare, item.flat);
        for (kind, flat) in [("custom:stack-in-card", true), ("custom:vertical-stack-in-card", false)] {
            let row = json!({"type": "horizontal-stack", "cards": [graph(), {"type": "conditional", "conditions": [], "card": graph()}]});
            let found = view(json!({"type": "vertical-stack", "cards": [{"type": kind, "cards": [row, graph()]}, graph()]}));
            assert_eq!(found.items.iter().map(look).collect::<Vec<_>>(), [(false, false), (true, flat), (true, flat), (true, flat), (false, false)]);
        }
        // A filter passes its place on to the card that it shows.
        let filter = json!({"type": "entity-filter", "entities": ["sensor.a"], "state_filter": ["1"], "card": {"type": "glance"}});
        let direct = json!({"type": "glance", "entities": ["sensor.a"]});
        let [filtered, direct] = [filter, direct].map(|c| view(json!({"type": "custom:stack-in-card", "cards": [c]})));
        assert_eq!((place(&filtered, 0), place(&filtered, 1)), (place(&direct, 0), place(&direct, 1)));

        let kept = view(json!({"type": "custom:stack-in-card", "keep": {"border_radius": true}, "cards": [graph()]}));
        assert_eq!((look(&kept.items[1]), place(&kept, 1)), ((true, false), [0, 0, 400, 194]));

        // Only `stack-in-card` removes a background, unless the card objects.
        let paint = |card: Value| view(card).items[1].plate.clone();
        let mut own = button();
        assert_eq!(paint(json!({"type": "custom:stack-in-card", "cards": [own]})).paint.alpha(), 0);
        assert_eq!(paint(json!({"type": "custom:vertical-stack-in-card", "cards": [own]})).paint.alpha(), 255);
        own["styles"]["card"].as_array_mut().unwrap().push(json!({"--keep-background": "true"}));
        let kept = paint(json!({"type": "custom:stack-in-card", "cards": [own]}));
        assert_eq!((kept.paint.alpha(), kept.line_width), (255, 0.0));

        // Each of them can be kept alone.
        let own = json!({"type": "custom:button-card", "entity": "light.a", "styles": {"card": [
            {"background": "red"}, {"border": "2px solid blue"}, {"border-radius": "9px"}, {"box-shadow": "0 0 5px red"},
        ]}});
        for (key, expected) in [
            ("none", (0, 0.0, 0)), ("background", (255, 0.0, 0)), ("border_radius", (0, 9.0, 0)), ("box_shadow", (0, 0.0, 255)),
        ] {
            let plate = paint(json!({"type": "custom:stack-in-card", "keep": {key: true}, "cards": [own]}));
            assert_eq!((plate.paint.alpha(), plate.radius, plate.shadow.alpha()), expected, "{key}");
            assert_eq!(plate.line_width, 2.0);
        }
    }

    #[test]
    fn everything_inside_is_loaded_and_strange_settings_do_no_harm() {
        assert_eq!(feeds_of(&json!({"type": "custom:stack-in-card", "cards": [graph()]})).len(), 1);
        for kind in ["custom:stack-in-card", "custom:vertical-stack-in-card"] {
            let nested = json!({"type": kind, "cards": [{"type": kind, "cards": [{"type": "nothing"}, button()]}]});
            assert_eq!(view(nested).items.len(), 5);
            assert_eq!(view(json!({"type": kind})).items[0].kind, Kind::Notice);
            for cards in [json!([]), json!([7, null, {}]), json!([{"type": "picture", "image": "/local/a.png"}])] {
                for horizontal in [true, false] {
                    view(json!({"type": kind, "cards": cards, "horizontal": horizontal, "mode": if horizontal { "horizontal" } else { "" }, "title": 5, "keep": "x"}));
                }
            }
        }
    }
}
