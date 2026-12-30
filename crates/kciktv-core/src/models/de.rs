//! Lenient decoders: Kick mixes numbers and numeric strings, sends `null` for lists, `[]` for objects (PHP)
//! and JSON inside strings, and one odd field must not sink a whole page.
//! Use with `#[serde(default, deserialize_with = "de::...")]`.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

fn number(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_u64().map(|u| u as i64)).or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => {
            let s = s.trim();
            s.parse::<i64>().ok().or_else(|| s.parse::<f64>().ok().filter(|f| f.is_finite()).map(|f| f as i64))
        }
        _ => None,
    }
}

/// A number, a numeric string, or nothing (`null`, `""`, anything else).
pub fn opt_i64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Ok(number(&Value::deserialize(d)?))
}

/// Like [`opt_i64`], 0 when absent.
pub fn i64<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(opt_i64(d)?.unwrap_or(0))
}

pub fn opt_f64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    })
}

/// A string; numbers and booleans are written out, `null` is none.
pub fn opt_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => Some(s),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    })
}

/// Like [`opt_string`], empty when absent.
pub fn string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(opt_string(d)?.unwrap_or_default())
}

/// `true`/`false`, 0/1, or `"true"`/`"1"`.
pub fn opt_bool<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Bool(b) => Some(b),
        Value::Number(n) => n.as_f64().map(|f| f != 0.0),
        Value::String(s) => match s.trim() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    })
}

/// Like [`opt_bool`], false when absent.
pub fn bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(opt_bool(d)?.unwrap_or(false))
}

/// An object, or none for `null`, `[]` or anything that doesn't decode as `T`.
pub fn opt<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Null => None,
        Value::Array(a) if a.is_empty() => None,
        v => match serde_json::from_value(v) {
            Ok(t) => Some(t),
            Err(e) => {
                log::debug!("dropping undecodable {}: {e}", std::any::type_name::<T>());
                None
            }
        },
    })
}

/// A list; `null` is empty and elements that don't decode are skipped (logged).
pub fn vec<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(items) => items
            .into_iter()
            .filter_map(|v| match serde_json::from_value(v) {
                Ok(t) => Some(t),
                Err(e) => {
                    log::debug!("skipping undecodable {}: {e}", std::any::type_name::<T>());
                    None
                }
            })
            .collect(),
        _ => Vec::new(),
    })
}

/// A list of strings; non-string elements are written out or skipped.
pub fn strings<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(items) => items
            .into_iter()
            .filter_map(|v| match v {
                Value::String(s) => Some(s),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    })
}

/// An object inline or as a JSON string (history `metadata`); `""`, `null` and undecodable values are none.
pub fn json_or_string<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    let value = match Value::deserialize(d)? {
        Value::String(s) if s.trim().is_empty() => return Ok(None),
        Value::String(s) => match serde_json::from_str::<Value>(&s) {
            Ok(v) => v,
            Err(_) => return Ok(None),
        },
        v => v,
    };
    Ok(match value {
        Value::Object(_) => serde_json::from_value(value).ok(),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize, Default, Debug)]
    #[serde(default)]
    struct T {
        #[serde(deserialize_with = "opt_i64")]
        n: Option<i64>,
        #[serde(deserialize_with = "i64")]
        m: i64,
        #[serde(deserialize_with = "opt_string")]
        s: Option<String>,
        #[serde(deserialize_with = "bool")]
        b: bool,
        #[serde(deserialize_with = "vec")]
        v: Vec<u8>,
        #[serde(deserialize_with = "opt")]
        o: Option<Inner>,
        #[serde(deserialize_with = "json_or_string")]
        j: Option<Inner>,
    }
    #[derive(Deserialize, Default, Debug, PartialEq)]
    struct Inner {
        x: i64,
    }

    #[test]
    fn tolerates_kick_shapes() {
        let t: T = serde_json::from_str(
            r#"{"n":"2074395","m":"12.0","s":42,"b":1,"v":[1,"x",3],"o":[],"j":"{\"x\":5}"}"#,
        )
        .unwrap();
        assert_eq!(t.n, Some(2074395));
        assert_eq!(t.m, 12);
        assert_eq!(t.s.as_deref(), Some("42"));
        assert!(t.b);
        assert_eq!(t.v, [1, 3]);
        assert_eq!(t.o, None);
        assert_eq!(t.j, Some(Inner { x: 5 }));

        let t: T = serde_json::from_str(r#"{"n":null,"s":null,"v":null,"o":{"x":1},"j":{"x":2}}"#).unwrap();
        assert_eq!((t.n, t.m, t.s, t.v.len()), (None, 0, None, 0));
        assert_eq!(t.o, Some(Inner { x: 1 }));
        assert_eq!(t.j, Some(Inner { x: 2 }));
        let t: T = serde_json::from_str(r#"{"n":"","j":""}"#).unwrap();
        assert_eq!((t.n, t.j), (None, None));
    }
}
