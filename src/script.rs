//! Evaluates the small pieces of JavaScript that cards such as `button-card`
//! allow in their configuration, written as `[[[ return … ]]]`.
//!
//! Only a `return` with an expression is supported: text, numbers, `${…}`,
//! `entity`, `variables`, `states['…']`, comparisons, logic, arithmetic and `a ? b : c`.
//! There are no loops, functions or assignments, so a script can only read
//! states and always ends. Anything else is an error, never a guess.

use crate::store::{Entity, Store};
use serde_json::{Map, Value};
use std::cmp::Ordering;

/// Expressions inside of each other. More would only exhaust the stack.
const DEPTH: usize = 40;

/// What a script can read.
#[derive(Clone, Copy)]
pub(crate) struct Scope<'a> {
    pub store: &'a Store,
    pub entity: Option<&'a Entity>,
    /// Named values of the card, which can be scripts.
    pub variables: &'a Value,
}

#[derive(Clone, Copy)]
enum Object<'a> {
    States,
    Entity(&'a Entity),
    Attributes(&'a Map<String, Value>),
    Json(&'a Value),
    Variables(&'a Value),
    /// A part of a variable. Scripts in it are evaluated when they are read.
    Variable(&'a Value),
}

#[derive(Clone)]
enum Val<'a> {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    Object(Object<'a>),
}

/// The code of a text that is a script.
pub(crate) fn code(text: &str) -> Option<&str> {
    text.trim().strip_prefix("[[[")?.strip_suffix("]]]")
}

/// Replaces all scripts in a configuration by their results.
pub(crate) fn resolve(value: &Value, scope: Scope) -> Result<Value, String> {
    Ok(match value {
        Value::String(text) => match code(text) {
            Some(code) => run(code, scope)?,
            None => value.clone(),
        },
        Value::Array(items) => items.iter().map(|v| resolve(v, scope)).collect::<Result<_, _>>()?,
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| Ok((k.clone(), resolve(v, scope)?))).collect::<Result<_, String>>()?)
        }
        _ => value.clone(),
    })
}

/// Every quoted text in the scripts of a configuration, to find entity IDs.
pub(crate) fn quoted<'v>(value: &'v Value, found: &mut impl FnMut(&'v str)) {
    match value {
        Value::String(text) => code(text).into_iter().flat_map(|c| c.split(['\'', '"', '`'])).for_each(found),
        Value::Array(items) => items.iter().for_each(|v| quoted(v, found)),
        Value::Object(map) => map.values().for_each(|v| quoted(v, found)),
        _ => {}
    }
}

fn run(code: &str, scope: Scope) -> Result<Value, String> {
    let result = evaluate(code, scope, 0)?;
    Ok(match result {
        Val::Undefined | Val::Null => Value::Null,
        Val::Bool(b) => b.into(),
        Val::Number(_) | Val::Text(_) => result.text().into(),
        Val::Object(_) => return Err("a script has to return a text or a number".into()),
    })
}

fn evaluate<'a>(code: &str, scope: Scope<'a>, depth: usize) -> Outcome<'a> {
    let mut parser = Parser { rest: code, scope, skipping: false, depth, missing: None };
    if parser.word() != "return" {
        return Err("only scripts that start with “return” are supported".into());
    }
    let result = parser.choice()?;
    parser.take(";");
    parser.space();
    if !parser.rest.is_empty() {
        return Err(parser.unexpected());
    }
    Ok(result)
}

impl Val<'_> {
    fn truthy(&self) -> bool {
        match self {
            Val::Undefined | Val::Null => false,
            Val::Bool(b) => *b,
            Val::Number(n) => *n != 0.0 && !n.is_nan(),
            Val::Text(t) => !t.is_empty(),
            Val::Object(_) => true,
        }
    }

    fn number(&self) -> f64 {
        match self {
            Val::Undefined | Val::Object(_) => f64::NAN,
            Val::Null => 0.0,
            Val::Bool(b) => f64::from(*b),
            Val::Number(n) => *n,
            Val::Text(t) if t.trim().is_empty() => 0.0,
            // Rust also reads "inf" and "nan", which are only text here.
            Val::Text(t) if t.trim().ends_with(|c: char| c.is_ascii_digit() || c == '.') => t.trim().parse().unwrap_or(f64::NAN),
            Val::Text(_) => f64::NAN,
        }
    }

    fn text(&self) -> String {
        match self {
            Val::Undefined => "undefined".into(),
            Val::Null => "null".into(),
            Val::Bool(b) => b.to_string(),
            Val::Number(n) if n.is_infinite() => if *n > 0.0 { "Infinity" } else { "-Infinity" }.into(),
            Val::Number(n) if *n == 0.0 => "0".into(),
            Val::Number(n) => n.to_string(),
            Val::Text(t) => t.clone(),
            Val::Object(Object::Json(Value::Array(items)) | Object::Variable(Value::Array(items))) => {
                items.iter().map(|v| from_json(v).text()).collect::<Vec<_>>().join(",")
            }
            Val::Object(_) => "[object Object]".into(),
        }
    }

    fn same(&self, other: &Self, strict: bool) -> bool {
        match (self, other) {
            (Val::Text(a), Val::Text(b)) => a == b,
            (Val::Number(a), Val::Number(b)) => a == b,
            (Val::Bool(a), Val::Bool(b)) => a == b,
            (Val::Undefined, Val::Undefined) | (Val::Null, Val::Null) => true,
            _ if strict => false,
            (Val::Undefined | Val::Null, Val::Undefined | Val::Null) => true,
            (Val::Undefined | Val::Null | Val::Object(_), _) | (_, Val::Undefined | Val::Null | Val::Object(_)) => false,
            _ => self.number() == other.number(),
        }
    }

    fn order(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Val::Text(a), Val::Text(b)) => Some(a.cmp(b)),
            _ => self.number().partial_cmp(&other.number()),
        }
    }
}

fn from_json(value: &Value) -> Val<'_> {
    match value {
        Value::Null => Val::Null,
        Value::Bool(b) => Val::Bool(*b),
        Value::Number(n) => Val::Number(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(t) => Val::Text(t.clone()),
        _ => Val::Object(Object::Json(value)),
    }
}

/// Reads and evaluates in one step.
struct Parser<'a, 'c> {
    rest: &'c str,
    scope: Scope<'a>,
    /// In the part of a condition that does not apply. Its values may be missing.
    skipping: bool,
    depth: usize,
    /// The last entity that was not found, for the message.
    missing: Option<String>,
}

type Outcome<'a> = Result<Val<'a>, String>;

impl<'a, 'c> Parser<'a, 'c> {
    fn space(&mut self) {
        loop {
            self.rest = self.rest.trim_start();
            let end = if self.rest.starts_with("//") {
                self.rest.find('\n')
            } else if self.rest.starts_with("/*") {
                self.rest.find("*/").map(|e| e + 2)
            } else {
                return;
            };
            self.rest = &self.rest[end.unwrap_or(self.rest.len())..];
        }
    }

    fn take(&mut self, symbol: &str) -> bool {
        self.space();
        let Some(rest) = self.rest.strip_prefix(symbol) else { return false };
        self.rest = rest;
        true
    }

    fn need(&mut self, symbol: &str) -> Result<(), String> {
        if self.take(symbol) { Ok(()) } else { Err(self.unexpected()) }
    }

    fn word(&mut self) -> &'c str {
        self.space();
        let end = self.rest.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$'))).unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        word
    }

    fn unexpected(&self) -> String {
        let near: String = self.rest.trim().chars().take(20).collect();
        if near.is_empty() { "the script ends too early".into() } else { format!("not supported in a script: {near}") }
    }

    /// Evaluates a part that counts only if `applies`.
    fn part(&mut self, applies: bool, read: impl FnOnce(&mut Self) -> Outcome<'a>) -> Outcome<'a> {
        let outer = self.skipping;
        self.skipping |= !applies;
        let result = read(self);
        self.skipping = outer;
        result
    }

    /// A whole expression.
    fn choice(&mut self) -> Outcome<'a> {
        self.depth += 1;
        if self.depth > DEPTH {
            return Err("the script is too deep".into());
        }
        let mut value = self.either()?;
        if self.take("?") {
            let yes = value.truthy();
            let first = self.part(yes, Self::choice)?;
            self.need(":")?;
            let second = self.part(!yes, Self::choice)?;
            value = if yes { first } else { second };
        }
        self.depth -= 1;
        Ok(value)
    }

    fn either(&mut self) -> Outcome<'a> {
        let mut value = self.both()?;
        while self.take("||") {
            let done = value.truthy();
            let other = self.part(!done, Self::both)?;
            value = if done { value } else { other };
        }
        Ok(value)
    }

    fn both(&mut self) -> Outcome<'a> {
        let mut value = self.equal()?;
        while self.take("&&") {
            let go = value.truthy();
            let other = self.part(go, Self::equal)?;
            value = if go { other } else { value };
        }
        Ok(value)
    }

    fn equal(&mut self) -> Outcome<'a> {
        let mut value = self.compare()?;
        loop {
            // The longer symbols come first.
            let Some(symbol) = ["===", "!==", "==", "!="].into_iter().find(|s| self.take(s)) else { return Ok(value) };
            let same = value.same(&self.compare()?, symbol.len() == 3);
            value = Val::Bool(same != symbol.starts_with('!'));
        }
    }

    fn compare(&mut self) -> Outcome<'a> {
        let mut value = self.sum()?;
        loop {
            let Some(symbol) = ["<=", ">=", "<", ">"].into_iter().find(|s| self.take(s)) else { return Ok(value) };
            let order = value.order(&self.sum()?);
            value = Val::Bool(match symbol {
                "<=" => matches!(order, Some(Ordering::Less | Ordering::Equal)),
                ">=" => matches!(order, Some(Ordering::Greater | Ordering::Equal)),
                "<" => order == Some(Ordering::Less),
                _ => order == Some(Ordering::Greater),
            });
        }
    }

    fn sum(&mut self) -> Outcome<'a> {
        let mut value = self.product()?;
        loop {
            value = if self.take("+") {
                let other = self.product()?;
                if matches!(value, Val::Text(_) | Val::Object(_)) || matches!(other, Val::Text(_) | Val::Object(_)) {
                    Val::Text(value.text() + &other.text())
                } else {
                    Val::Number(value.number() + other.number())
                }
            } else if self.take("-") {
                Val::Number(value.number() - self.product()?.number())
            } else {
                return Ok(value);
            };
        }
    }

    fn product(&mut self) -> Outcome<'a> {
        let mut value = self.unary()?;
        loop {
            let Some(symbol) = ["*", "/", "%"].into_iter().find(|s| self.take(s)) else { return Ok(value) };
            let (a, b) = (value.number(), self.unary()?.number());
            value = Val::Number(match symbol {
                "*" => a * b,
                "/" => a / b,
                _ => a % b,
            });
        }
    }

    fn unary(&mut self) -> Outcome<'a> {
        // Counted instead of nested, so that a long row of signs is harmless.
        let mut signs = vec![];
        while let Some(sign) = ["!", "-", "+"].into_iter().find(|s| self.take(s)) {
            signs.push(sign);
        }
        let mut value = self.member()?;
        for sign in signs.into_iter().rev() {
            value = match sign {
                "!" => Val::Bool(!value.truthy()),
                "-" => Val::Number(-value.number()),
                _ => Val::Number(value.number()),
            };
        }
        Ok(value)
    }

    fn member(&mut self) -> Outcome<'a> {
        let mut value = self.primary()?;
        loop {
            let key = if self.take(".") {
                match self.word() {
                    "" => return Err(self.unexpected()),
                    word => word.to_string(),
                }
            } else if self.take("[") {
                let key = self.choice()?.text();
                self.need("]")?;
                key
            } else {
                return Ok(value);
            };
            value = self.property(value, &key)?;
        }
    }

    fn property(&mut self, value: Val<'a>, key: &str) -> Outcome<'a> {
        if self.skipping {
            return Ok(Val::Undefined);
        }
        let Val::Object(object) = value else {
            return Err(match value {
                // As in a browser, where this stops the script.
                Val::Undefined | Val::Null => match self.missing.take() {
                    Some(id) => format!("{id} not found"),
                    None => format!("nothing there to read “{key}” from"),
                },
                _ => format!("not supported in a script: .{key}"),
            });
        };
        let json = |value: Option<&'a Value>| value.map_or(Val::Undefined, from_json);
        Ok(match object {
            Object::States => match self.scope.store.get(key) {
                Some(entity) => Val::Object(Object::Entity(entity)),
                None => {
                    self.missing = Some(key.to_string());
                    Val::Undefined
                }
            },
            Object::Entity(entity) => match key {
                "state" => Val::Text(entity.state.clone()),
                "entity_id" => Val::Text(entity.id.clone()),
                "attributes" => Val::Object(Object::Attributes(&entity.attributes)),
                _ => return Err(format!("not supported in a script: .{key}")),
            },
            Object::Attributes(map) => json(map.get(key)),
            Object::Json(list @ Value::Array(items)) => match key {
                "length" => Val::Number(items.len() as f64),
                _ => json(key.parse::<usize>().ok().and_then(|i| list.get(i))),
            },
            Object::Json(map) => json(map.get(key)),
            Object::Variables(map) => match map.get(key) {
                // The long form is an object with a `value`.
                Some(value) => self.variable(value.get("value").unwrap_or(value))?,
                None => Val::Undefined,
            },
            Object::Variable(Value::Array(items)) if key == "length" => Val::Number(items.len() as f64),
            Object::Variable(list @ Value::Array(_)) => match key.parse::<usize>().ok().and_then(|i| list.get(i)) {
                Some(value) => self.variable(value)?,
                None => Val::Undefined,
            },
            Object::Variable(map) => match map.get(key) {
                Some(value) => self.variable(value)?,
                None => Val::Undefined,
            },
        })
    }

    fn variable(&self, value: &'a Value) -> Outcome<'a> {
        Ok(match value {
            // Variables that use each other in a circle end as too deep.
            Value::String(text) if let Some(code) = code(text) => evaluate(code, self.scope, self.depth)?,
            Value::Array(_) | Value::Object(_) => Val::Object(Object::Variable(value)),
            _ => from_json(value),
        })
    }

    fn primary(&mut self) -> Outcome<'a> {
        self.space();
        match self.rest.chars().next() {
            Some('(') => {
                self.need("(")?;
                let value = self.choice()?;
                self.need(")")?;
                Ok(value)
            }
            Some(quote @ ('\'' | '"' | '`')) => {
                self.rest = &self.rest[1..];
                self.string(quote)
            }
            Some(c) if c.is_ascii_digit() || c == '.' => {
                let end = self.rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(self.rest.len());
                let number = self.rest[..end].parse().map_err(|_| self.unexpected())?;
                self.rest = &self.rest[end..];
                Ok(Val::Number(number))
            }
            _ => {
                let before = self.rest;
                Ok(match self.word() {
                    "true" => Val::Bool(true),
                    "false" => Val::Bool(false),
                    "null" => Val::Null,
                    "undefined" => Val::Undefined,
                    "states" => Val::Object(Object::States),
                    "variables" => Val::Object(Object::Variables(self.scope.variables)),
                    "entity" => self.scope.entity.map_or(Val::Undefined, |e| Val::Object(Object::Entity(e))),
                    _ => {
                        self.rest = before;
                        return Err(self.unexpected());
                    }
                })
            }
        }
    }

    /// The rest of a text after its opening quote.
    fn string(&mut self, quote: char) -> Outcome<'a> {
        let mut out = String::new();
        loop {
            let mut chars = self.rest.chars();
            let Some(c) = chars.next() else { return Err(self.unexpected()) };
            self.rest = chars.as_str();
            if c == quote {
                return Ok(Val::Text(out));
            } else if c == '\\' {
                let Some(escaped) = chars.next() else { return Err(self.unexpected()) };
                self.rest = chars.as_str();
                match escaped {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'u' | 'x' => return Err(format!("not supported in a script: \\{escaped}")),
                    '\n' => {}
                    other => out.push(other),
                }
            } else if c == '$' && quote == '`' && self.rest.starts_with('{') {
                self.need("{")?;
                out += &self.choice()?.text();
                // Not `take`, because spaces after it belong to the text.
                self.need("}")?;
            } else {
                out.push(c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn result(code: &str) -> Result<Value, String> {
        let mut store = Store::new("en");
        store.apply_states(&json!({"a": {
            "sensor.a": {"s": "21.4", "a": {"unit": "°C", "list": [1, "x"], "deep": {"x": 5}}, "lc": 1.0},
            "switch.b": {"s": "on", "a": {}, "lc": 1.0},
        }}));
        let variables = json!({
            "n": 5, "text": "7", "sum": "[[[ return variables.n + 1 ]]]", "id": "sensor.a", "long": {"value": "[[[ return entity.state ]]]"},
            "deep": {"list": ["x", "[[[ return variables.sum * 2 ]]]"]}, "circle": "[[[ return variables.circle ]]]",
            "object": "[[[ return states['sensor.a'] ]]]", "broken": "[[[ return foo() ]]]",
        });
        let scope = Scope { store: &store, entity: store.get("switch.b"), variables: &variables };
        resolve(&format!("[[[ {code} ]]]").into(), scope)
    }

    #[test]
    fn evaluates_like_a_browser() {
        for (code, expected) in [
            ("return entity.state === 'on' ? 'yes' : 'no';", json!("yes")),
            ("return `a ${states['sensor.a'].state} ${states[\"sensor.a\"].attributes.unit}  b`", json!("a 21.4 °C  b")),
            ("return `${entity.state === 'on' ? `in ${1 + 1}` : ''}`", json!("in 2")),
            ("return states['sensor.a'].state > 20 && states['sensor.a'].state <= 21.4", json!(true)),
            ("return states['sensor.a'].state * 2 + 1", json!("43.8")),
            ("return states['sensor.a'].state + 1", json!("21.41")),
            ("return 1 + 2 * 3 - 4 / 2 % 3", json!("5")),
            ("return (1 + 2) * -3", json!("-9")),
            ("return 0.1 + 0.2", json!("0.30000000000000004")),
            ("return '10' < '9'", json!(true)),
            ("return '10' < 9", json!(false)),
            ("return 1 == '1' && 1 !== '1' && null == undefined && null !== undefined", json!(true)),
            ("return !entity.attributes.missing && !!'x'", json!(true)),
            ("return entity.attributes.missing || 'other'", json!("other")),
            ("return entity.attributes.missing", json!(null)),
            ("return 'abc' * 1 + 'x'", json!("NaNx")),
            ("return 1 / 0", json!("Infinity")),
            ("return states['sensor.a'].attributes.list[1] + states['sensor.a'].attributes.list.length", json!("x2")),
            ("return states['sensor.a'].attributes['deep'].x", json!("5")),
            ("return states['sensor.gone'] ? 'there' : 'gone'", json!("gone")),
            // What does not apply may be missing.
            ("return true ? 'a' : states['sensor.gone'].state", json!("a")),
            ("return false && states['sensor.gone'].state", json!(false)),
            ("return true || states['sensor.gone'].state", json!(true)),
            ("// first\n return /* why */ 'it\\'s' ;", json!("it's")),
            ("return 'a' ? false ? 1 : 2 : 3", json!("2")),
            // Variables keep their type and can use each other.
            ("return variables.sum + 1", json!("7")),
            ("return variables.text + 1", json!("71")),
            ("return variables['long'] + variables.deep.list[1] + variables.deep.list.length", json!("on122")),
            ("return states[variables.id].state + variables.object.state", json!("21.421.4")),
            ("return variables.gone ? 1 : variables.gone === undefined", json!(true)),
            ("return true || variables.broken", json!(true)),
        ] {
            assert_eq!(result(code), Ok(expected), "{code}");
        }
    }

    #[test]
    fn everything_else_is_an_error() {
        let deep = format!("return {}1{}", "(".repeat(5000), ")".repeat(5000));
        let nested = format!("return {}", "`${".repeat(5000));
        let signs = format!("return {}1", "!".repeat(5000));
        for code in [
            "", "return", "entity.state", "const a = 1; return a", "return entity.state.toUpperCase()", "return Math.round(1)",
            "return new Date()", "return 'open", "return `${1", "return 1 2", "return (1", "return a = 1", "return [1]",
            "return entity", "return states['sensor.gone'].state", "return entity.attributes.a.b", "return variables.circle", "return variables.broken", "return variables.deep", "return 1.2.3", "return 'ä' ß",
            &deep, &nested,
        ] {
            assert!(result(code).is_err(), "{code}");
        }
        assert_eq!(result("return states['sensor.gone'].state").unwrap_err(), "sensor.gone not found");
        assert_eq!(result(&signs), Ok(json!(true)));
    }

    #[test]
    fn finds_entities_in_scripts_only() {
        let config = json!({"a": ["[[[ return states['sensor.a'].state + `${states[\"sensor.b\"].state}` ]]]"], "b": "'sensor.c'"});
        let mut found = vec![];
        quoted(&config, &mut |text| found.push(text));
        assert!(found.contains(&"sensor.a") && found.contains(&"sensor.b") && !found.contains(&"sensor.c"));
    }
}
