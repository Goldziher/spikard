//! `${name}` placeholders in the strings of a JSON value.

use std::cell::Cell;

use serde_json::Value;

const OPEN: &str = "${";
const CLOSE: char = '}';

/// Why a template could not be filled in.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("unknown placeholder '{0}'")]
    Unknown(String),
    #[error("placeholder without an end in '{0}'")]
    Unterminated(String),
}

/// Fill in every string of `template`. A string that is only a placeholder takes the type of its value.
///
/// # Errors
/// If `lookup` does not know a name or a placeholder is not closed.
pub fn render(template: &Value, lookup: &dyn Fn(&str) -> Option<Value>) -> Result<Value, TemplateError> {
    match template {
        Value::String(text) => sole_placeholder(text).map_or_else(
            || render_text(text, lookup).map(Value::String),
            |name| lookup(name).ok_or_else(|| TemplateError::Unknown(name.to_string())),
        ),
        Value::Array(items) => items.iter().map(|item| render(item, lookup)).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| Ok((name.clone(), render(value, lookup)?)))
            .collect(),
        other => Ok(other.clone()),
    }
}

/// Fill in `template` as text. Values other than strings are written as JSON.
///
/// # Errors
/// If `lookup` does not know a name or a placeholder is not closed.
pub fn render_text(template: &str, lookup: &dyn Fn(&str) -> Option<Value>) -> Result<String, TemplateError> {
    let mut text = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once(OPEN) {
        let (name, tail) = after
            .split_once(CLOSE)
            .ok_or_else(|| TemplateError::Unterminated(template.to_string()))?;
        text.push_str(before);
        match lookup(name) {
            Some(Value::String(value)) => text.push_str(&value),
            Some(value) => text.push_str(&value.to_string()),
            None => return Err(TemplateError::Unknown(name.to_string())),
        }
        rest = tail;
    }
    text.push_str(rest);
    Ok(text)
}

/// Whether `template` has a placeholder.
///
/// # Errors
/// If a placeholder is not closed.
pub fn has_placeholder(template: &Value) -> Result<bool, TemplateError> {
    let found = Cell::new(false);
    render(template, &|_| {
        found.set(true);
        Some(Value::Null)
    })?;
    Ok(found.get())
}

fn sole_placeholder(text: &str) -> Option<&str> {
    text.strip_prefix(OPEN)?
        .strip_suffix(CLOSE)
        .filter(|name| !name.contains(CLOSE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lookup(name: &str) -> Option<Value> {
        match name {
            "n" => Some(json!(7)),
            "name" => Some(json!("Ada")),
            _ => None,
        }
    }

    #[test]
    fn should_keep_the_type_of_a_value_that_fills_a_whole_string() {
        let template = json!({ "id": "${n}", "list": ["${name}", "${name} ${n}"], "rest": [1.5, null, "text"] });
        assert_eq!(
            render(&template, &lookup),
            Ok(json!({ "id": 7, "list": ["Ada", "Ada 7"], "rest": [1.5, null, "text"] }))
        );
    }

    #[test]
    fn should_not_take_two_placeholders_for_one() {
        assert_eq!(render(&json!("${n}${n}"), &lookup), Ok(json!("77")));
    }

    #[test]
    fn should_reject_unknown_and_unterminated_placeholders() {
        assert_eq!(
            render(&json!(["${missing}"]), &lookup),
            Err(TemplateError::Unknown("missing".to_string()))
        );
        assert_eq!(
            render_text("a ${n", &lookup),
            Err(TemplateError::Unterminated("a ${n".to_string()))
        );
    }

    #[test]
    fn should_find_nested_placeholders() {
        assert_eq!(has_placeholder(&json!({ "a": ["x ${n}"] })), Ok(true));
        assert_eq!(has_placeholder(&json!({ "a": ["x"] })), Ok(false));
    }
}
