//! What is behind the cards of a view: a colour, gradients and a picture.

use crate::canvas::Palette;
use crate::cards::Builder;
use crate::css;
use crate::pictures::{Fit, Request, Size};
use crate::{Backdrop, Gradient, Tint};
use serde_json::Value;
use slint::Color;

/// Media sources of `image` entities, whose pictures change.
pub const IMAGE_SOURCE: &str = "media-source://image/";

/// The dashboard has one for the views without their own.
pub fn of(dashboard: &Value, view: usize) -> &Value {
    // As in the browser, an empty one does not count.
    let own = &dashboard["views"][view]["background"];
    if own.is_null() || *own == "" { &dashboard["background"] } else { own }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Background {
    color: Color,
    under: Gradient,
    over: Gradient,
    opacity: f32,
    /// Whether it stays when the page moves.
    pub fixed: bool,
    pub height: f32,
    pub picture: Option<Request>,
}

impl Background {
    /// Everything but the picture.
    pub fn backdrop(&self) -> Backdrop {
        Backdrop {
            shown: true,
            color: self.color,
            under: self.under.clone(),
            over: self.over.clone(),
            opacity: self.opacity,
            fixed: self.fixed,
            height: self.height,
            ..Default::default()
        }
    }
}

impl Builder<'_> {
    /// `window` and `page` are the sizes that a fixed and a moving background have.
    pub fn background(&self, config: &Value, window: (f32, f32), page: (f32, f32)) -> Option<Background> {
        let (text, source, opacity) = match config {
            Value::String(text) => (text.clone(), None, 1.0),
            Value::Object(_) => {
                let image = &config["image"];
                let source = image.as_str().or_else(|| image["media_content_id"].as_str()).filter(|s| !s.is_empty())?;
                let word = |key: &str, usual: &str| config[key].as_str().unwrap_or(usual).to_string();
                let place = format!("{} / {} {}", word("alignment", "center"), word("size", "cover"), word("repeat", "no-repeat"));
                let opacity = config["opacity"].as_f64().filter(|o| *o != 0.0).map_or(1.0, |o| (o / 100.0).clamp(0.0, 1.0) as f32);
                (place, Some(source.to_string()), opacity)
            }
            _ => return None,
        };
        let fixed = config["attachment"] == "fixed" || (config.is_string() && text.split(' ').any(|w| w == "fixed"));
        let area = if fixed { window } else { page };
        let mut out = Background { opacity, fixed, height: area.1, ..Default::default() };
        // The first layer is on top.
        for layer in css::split(&text, |c| c == ',') {
            let layer = Layer::new(layer, area, &self.palette);
            out.color = layer.color.unwrap_or(out.color);
            if let Some(gradient) = layer.gradient {
                let to = if out.picture.is_none() && out.over.kind == 0 { &mut out.over } else { &mut out.under };
                *to = gradient;
            }
            let Some(source) = source.clone().or(layer.source).filter(|_| out.picture.is_none()) else { continue };
            let (key, source) = match source.strip_prefix(IMAGE_SOURCE).filter(|id| id.starts_with("image.")) {
                Some(id) => match self.entity_image(id) {
                    Some(image) => image,
                    None => continue,
                },
                None => (source.clone(), source),
            };
            let pixels = window.0 * window.1 * self.scale * self.scale;
            let fit = Fit { area, size: layer.size, at: layer.at, repeat: layer.repeat, scale: self.scale, most: 2.0 * pixels };
            // Cards can show the same picture in another size.
            out.picture = Some(Request { key: format!("background:{key}"), source, width: 1, every: 0, colors: false, fit: Some(fit) });
        }
        let empty = out.picture.is_none() && out.over.kind == 0 && out.color.alpha() == 0;
        (!empty).then_some(out)
    }
}

/// One layer of the CSS property `background`.
struct Layer {
    color: Option<Color>,
    gradient: Option<Gradient>,
    source: Option<String>,
    size: Size,
    at: [(f32, f32); 2],
    repeat: [bool; 2],
}

impl Layer {
    fn new(text: &str, area: (f32, f32), palette: &Palette) -> Self {
        let mut out = Layer { color: None, gradient: None, source: None, size: Size::Set(None, None), at: [(0.0, 0.0); 2], repeat: [true; 2] };
        let mut parts = css::split(text, |c| c == '/').into_iter();
        let mut places = Vec::new();
        let mut sizes = Vec::new();
        for (after, part) in parts.by_ref().enumerate() {
            for word in css::split(part, char::is_whitespace) {
                let side = matches!(word, "left" | "right" | "top" | "bottom" | "center");
                if let Some(source) = word.strip_prefix("url(").and_then(|w| w.strip_suffix(')')) {
                    out.source = Some(source.trim().trim_matches(['"', '\'']).to_string());
                } else if word.contains("gradient(") {
                    out.gradient = gradient(word, palette);
                } else if after == 1 && sizes.len() < 2 && (matches!(word, "cover" | "contain" | "auto") || css::length(word, 0.0, 16.0).is_some()) {
                    sizes.push(word);
                } else if side || css::length(word, 0.0, 16.0).is_some() {
                    places.push(word);
                } else {
                    match word {
                        "no-repeat" => out.repeat = [false; 2],
                        "repeat-x" => out.repeat = [true, false],
                        "repeat-y" => out.repeat = [false, true],
                        "repeat" | "round" | "space" | "fixed" | "scroll" | "local" | "none" => {}
                        _ => out.color = css::color(word, palette).or(out.color),
                    }
                }
            }
        }
        out.size = match sizes.first() {
            Some(&"cover") => Size::Cover,
            Some(&"contain") => Size::Contain,
            _ => Size::Set(
                sizes.first().and_then(|s| css::length(s, area.0, 16.0)),
                sizes.get(1).and_then(|s| css::length(s, area.1, 16.0)),
            ),
        };
        out.at = position(&places);
        // Small gradients that are repeated are not supported.
        out.gradient = out.gradient.filter(|_| sizes.is_empty());
        out
    }
}

/// A share of the free space and pixels, for both directions.
fn position(words: &[&str]) -> [(f32, f32); 2] {
    if words.is_empty() {
        return [(0.0, 0.0); 2];
    }
    let mut out = [None; 2];
    for word in words {
        match *word {
            "left" => out[0] = Some((0.0, 0.0)),
            "right" => out[0] = Some((1.0, 0.0)),
            "top" => out[1] = Some((0.0, 0.0)),
            "bottom" => out[1] = Some((1.0, 0.0)),
            _ => {}
        }
    }
    for word in words.iter().filter(|w| !matches!(**w, "left" | "right" | "top" | "bottom" | "center")) {
        let place = match word.strip_suffix('%').and_then(|p| p.parse::<f32>().ok()) {
            Some(percent) => (percent / 100.0, 0.0),
            None => (0.0, css::length(word, 0.0, 16.0).unwrap_or(0.0)),
        };
        // `center 20%` means the height, `20% center` the width.
        let second = out[0].is_some() || words.first() == Some(&"center");
        out[usize::from(second)] = Some(place);
    }
    out.map(|place| place.unwrap_or((0.5, 0.0)))
}

/// The drawing has places for five colours.
fn gradient(text: &str, palette: &Palette) -> Option<Gradient> {
    let (kind, (angle, stops)) = match text.strip_prefix("radial-gradient(") {
        Some(rest) => {
            let shape = rest.split(',').next().unwrap_or("").trim();
            let plain = matches!(shape, "circle" | "ellipse" | "circle at center" | "ellipse at center");
            let rest = if plain { rest.split_once(',')?.1 } else { rest };
            (2, css::gradient(&format!("linear-gradient(0deg, {rest}"), palette)?)
        }
        None => (1, css::gradient(text, palette)?),
    };
    let at = |share: f32| {
        let next = stops.iter().position(|s| s.1 >= share).unwrap_or(stops.len() - 1);
        let (from, to) = (stops[next.saturating_sub(1)], stops[next]);
        let part = if to.1 > from.1 { ((share - from.1) / (to.1 - from.1)).clamp(0.0, 1.0) } else { 1.0 };
        Tint { color: to.0.mix(&from.0, part), at: share }
    };
    let tint = |i: usize| match stops.get(i) {
        _ if stops.len() > 5 => at(i as f32 / 4.0),
        Some((color, at)) => Tint { color: *color, at: *at },
        None => stops.last().map(|(color, at)| Tint { color: *color, at: *at }).unwrap_or_default(),
    };
    Some(Gradient { kind, angle, a: tint(0), b: tint(1), c: tint(2), d: tint(3), e: tint(4) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use serde_json::json;

    fn show(config: Value) -> Option<Background> {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {"image.a": {"s": "now", "a": {"access_token": "t"}}}}));
        Builder::new(&store, 800.0, true, 0.0).background(&config, (800.0, 480.0), (800.0, 1000.0))
    }

    fn fit(config: Value) -> Fit {
        show(config).unwrap().picture.unwrap().fit.unwrap()
    }

    #[test]
    fn pictures_fill_the_page_unless_configured() {
        let usual = show(json!({"image": "/local/a.jpg", "opacity": 0})).unwrap();
        assert_eq!((usual.opacity, usual.fixed, usual.height), (1.0, false, 1000.0));
        let request = usual.picture.unwrap();
        assert_eq!((request.key.as_str(), request.source.as_str()), ("background:/local/a.jpg", "/local/a.jpg"));
        let place = request.fit.unwrap();
        assert_eq!((place.size, place.at, place.repeat), (Size::Cover, [(0.5, 0.0); 2], [false; 2]));
        let own = json!({"image": {"media_content_id": "/a"}, "opacity": 40, "size": "auto", "alignment": "bottom left", "repeat": "repeat", "attachment": "fixed"});
        assert_eq!(show(own.clone()).unwrap().opacity, 0.4);
        let place = fit(own);
        assert_eq!((place.area, place.size), ((800.0, 480.0), Size::Set(None, None)));
        assert_eq!((place.at, place.repeat), ([(0.0, 0.0), (1.0, 0.0)], [true; 2]));
        assert_eq!(show(json!({"image": "media-source://image/image.a"})).unwrap().picture.unwrap().source, "/api/image_proxy/image.a?token=t&state=now");
        for nothing in [json!(null), json!({}), json!({"image": "media-source://image/image.gone"}), json!("media-source://x"), json!("none")] {
            assert!(show(nothing.clone()).is_none(), "{nothing}");
        }
    }

    #[test]
    fn css_texts_have_layers() {
        let plain = show(json!("#246")).unwrap();
        assert_eq!((plain.color, plain.picture), (Color::from_rgb_u8(0x22, 0x44, 0x66), None));
        let place = fit(json!("center / cover no-repeat url('/local/a b.png') fixed"));
        assert_eq!((place.size, place.at, place.area.1), (Size::Cover, [(0.5, 0.0); 2], 480.0));
        let layers = show(json!("linear-gradient(red, blue), url(/a.png) 20% 80%/50% auto repeat-x #234, linear-gradient(red, blue)")).unwrap();
        assert_eq!((layers.over.kind, layers.under.kind, layers.color), (1, 1, Color::from_rgb_u8(0x22, 0x33, 0x44)));
        let place = layers.picture.unwrap().fit.unwrap();
        assert_eq!((place.size, place.at, place.repeat), (Size::Set(Some(400.0), None), [(0.2, 0.0), (0.8, 0.0)], [true, false]));
        assert_eq!(position(&["center", "20%"]), [(0.5, 0.0), (0.2, 0.0)]);
        assert_eq!(position(&["top"]), [(0.5, 0.0), (0.0, 0.0)]);
        assert_eq!(position(&["right", "10px"]), [(1.0, 0.0), (0.0, 10.0)]);
    }

    #[test]
    fn gradients_have_up_to_five_colours() {
        let of = |text: &str| show(json!(text)).unwrap().over;
        let four = of("linear-gradient(135deg, #000 0%, #111 30%, #222 60%, #333 100%)");
        assert_eq!((four.kind, four.angle, four.b.at, four.e), (1, 135.0, 0.3, four.d));
        let many = of("linear-gradient(#000, #000, #000, #000, #fff, #fff, #fff)");
        assert_eq!((many.a.color.red(), many.c.color.red(), many.c.at, many.d.color.red()), (0, 0, 0.5, 255));
        let round = of("radial-gradient(circle, red, blue)");
        assert_eq!((round.kind, round.a.color, round.b.at), (2, Color::from_rgb_u8(255, 0, 0), 1.0));
    }

    #[test]
    fn the_entity_of_a_picture_is_known() {
        let ids = crate::client::entity_ids(&json!({"background": {"image": {"media_content_id": "media-source://image/image.a"}}}));
        assert!(ids.contains("image.a"));
    }

    #[test]
    fn views_can_share_a_background() {
        let dashboard = json!({"background": "red", "views": [{}, {"background": "blue"}, {"background": ""}]});
        assert_eq!([0, 1, 2].map(|i| of(&dashboard, i).as_str().unwrap()), ["red", "blue", "red"]);
    }
}
