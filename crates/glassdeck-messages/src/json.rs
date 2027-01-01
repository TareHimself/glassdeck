//! A message's value written as JSON, by someone who tests a script.

use serde_json::Value as Json;

use crate::{Shape, Value, parse_color};

/// `json` as a value of `shape`. An error names the place in it, starting with `at`, and what goes there.
pub fn from_json(shape: &Shape, json: &Json, at: &str) -> Result<Value, String> {
    let wrong = || format!("{at} must be {}, not {json}", described(shape));
    match (shape, json) {
        (Shape::Optional(_), Json::Null) => Ok(Value::Absent),
        (Shape::Optional(inner), present) => from_json(inner, present, at),
        (Shape::Number, Json::Number(n)) => n.as_f64().map(Value::Number).ok_or_else(wrong),
        (Shape::Boolean, Json::Bool(b)) => Ok(Value::Boolean(*b)),
        (Shape::String, Json::String(s)) => Ok(Value::String(s.clone())),
        (Shape::Color, Json::String(s)) => parse_color(s).map(Value::Vector).map_err(|_| wrong()),
        (Shape::Vector, Json::Array(parts)) => vector(parts).map(Value::Vector).ok_or_else(wrong),
        (Shape::List(item), Json::Array(items)) => {
            let items = items.iter().enumerate().map(|(i, json)| from_json(item, json, &format!("{at}[{}]", i + 1)));
            items.collect::<Result<_, _>>().map(Value::List)
        }
        (Shape::Record(fields), Json::Object(given)) => {
            if let Some(unknown) = given.keys().find(|name| !fields.iter().any(|(field, _)| field == *name)) {
                return Err(format!("{at} has no field {unknown}. It must be {}", described(shape)));
            }
            let field = |(name, shape): &(String, Shape)| match (given.get(name), shape) {
                (Some(json), _) => from_json(shape, json, &format!("{at}.{name}")),
                (None, Shape::Optional(_)) => Ok(Value::Absent),
                (None, _) => Err(format!("{at}.{name} is missing. It must be {}", described(shape))),
            };
            fields.iter().map(field).collect::<Result<_, _>>().map(Value::Record)
        }
        _ => Err(wrong()),
    }
}

/// The parts left out are 0.
fn vector(parts: &[Json]) -> Option<[f32; 4]> {
    if !(2..=4).contains(&parts.len()) {
        return None;
    }
    let mut vector = [0.0; 4];
    for (to, part) in vector.iter_mut().zip(parts) {
        *to = part.as_f64()? as f32;
    }
    Some(vector)
}

/// What JSON a shape takes, in words.
fn described(shape: &Shape) -> String {
    match shape {
        Shape::Number => "a number".to_owned(),
        Shape::Boolean => "true or false".to_owned(),
        Shape::String => "text".to_owned(),
        Shape::Color => "a color such as \"#ff8800\"".to_owned(),
        Shape::Vector => "a vector such as [1, 2, 3]".to_owned(),
        Shape::List(item) => format!("a list with, for each item, {}", described(item)),
        Shape::Record(fields) => format!("{{ {} }}", fields.iter().map(|(name, shape)| format!("{name}: {}", described(shape))).collect::<Vec<_>>().join(", ")),
        Shape::Optional(inner) => format!("{} or null", described(inner)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(bridge: &str, json: &Json) -> Result<Value, String> {
        let messages = crate::parse(bridge).unwrap();
        from_json(&messages.0[0].shape, json, &messages.0[0].name)
    }

    #[test]
    fn every_shape_reads_from_json() {
        let bridge = "export type all = KeyboardState<{ n: number, on: boolean, text: string?, tint: Color, at: vector, list: {number} }>";
        let given = json!({ "n": 1.5, "on": true, "tint": "#ff000080", "at": [1, 2, 3], "list": [1, 2] });
        let numbers = Value::List(vec![Value::Number(1.0), Value::Number(2.0)]);
        let expected = [Value::Number(1.5), Value::Boolean(true), Value::Absent, Value::Vector([1.0, 0.0, 0.0, 128.0 / 255.0]), Value::Vector([1.0, 2.0, 3.0, 0.0]), numbers];
        assert_eq!(read(bridge, &given), Ok(Value::Record(expected.into())));
        assert_eq!(read("export type focus = KeyboardState<string?>", &Json::Null), Ok(Value::Absent));
    }

    #[test]
    fn a_wrong_value_says_where_it_is_and_what_goes_there() {
        let track = "export type track = KeyboardState<{ title: string, tags: {string} }>";
        for (json, error) in [
            (json!({ "title": 3, "tags": [] }), "track.title must be text, not 3"),
            (json!({ "title": "a", "tags": ["b", 1] }), "track.tags[2] must be text, not 1"),
            (json!({ "tags": [] }), "track.title is missing. It must be text"),
            (json!({ "title": "a", "tags": [], "by": "b" }), "track has no field by. It must be { title: text, tags: a list with, for each item, text }"),
        ] {
            assert_eq!(read(track, &json), Err(error.to_owned()));
        }
        assert_eq!(read("export type at = KeyboardState<vector>", &json!([1])), Err("at must be a vector such as [1, 2, 3], not [1]".to_owned()));
        assert_eq!(read("export type tint = KeyboardState<Color?>", &json!("red")), Err("tint must be a color such as \"#ff8800\", not \"red\"".to_owned()));
    }
}
