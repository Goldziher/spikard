//! Templates that cannot write spec text without escaping it.
//!
//! [`environment`] is the only place that creates a template environment. In its templates `{{ … }}`
//! prints numbers and [`Escaped`] source, and fails for every other value: a string has to go through
//! one of the filters below, or be an [`Escaped`] that the back end prepared, such as a name from a
//! [`Scope`](crate::escape::Scope).
//!
//! | Filter | Helper |
//! | --- | --- |
//! | `text \| identifier("type")` | [`Language::identifier`], with a name from [`IdentifierKind::from_name`] |
//! | `text \| string_literal` | [`Language::string_literal`] |
//! | `text \| comment(4)` | [`Language::comment`]; the indent defaults to 0 |
//! | `text \| docstring(4)` | [`Language::docstring`]; the indent defaults to 0 |
//!
//! Text the template itself contains is code and is written as it is. Joining strings with `~` or
//! `join`, and the output of a macro or a `set` block, stays safe only if all parts are.
//!
//! [`Escaped`]: crate::escape::Escaped

use minijinja::value::ValueKind;
use minijinja::{AutoEscape, Environment, Error, ErrorKind, Output, State, UndefinedBehavior, Value};

use crate::escape::{IdentifierKind, Language};

/// Built-in filters that mark a string as safe without the escaping of the target language, or keep it
/// marked while they change what the escaping produced.
const REMOVED_FILTERS: [&str; 11] = [
    "capitalize",
    "e",
    "escape",
    "format",
    "lower",
    "replace",
    "safe",
    "title",
    "tojson",
    "trim",
    "upper",
];

/// An environment without templates, with the helpers of `language` as filters.
#[must_use]
pub fn environment(language: Language) -> Environment<'static> {
    let mut environment = Environment::new();
    for filter in REMOVED_FILTERS {
        environment.remove_filter(filter);
    }
    environment.set_undefined_behavior(UndefinedBehavior::Strict);
    // Any mode but `None` makes the engine keep track of safe and unsafe strings.
    environment.set_auto_escape_callback(move |_| AutoEscape::Custom(language.as_str().into()));
    environment.set_formatter(write_source);

    environment.add_filter("identifier", move |text: &str, kind: &str| {
        IdentifierKind::from_name(kind)
            .map(|kind| language.identifier(text, kind))
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::InvalidOperation,
                    format!("`{kind}` is not a kind of identifier"),
                )
            })
    });
    environment.add_filter("string_literal", move |text: &str| language.string_literal(text));
    environment.add_filter("comment", move |text: &str, indent: Option<usize>| {
        language.comment(text, indent.unwrap_or_default())
    });
    environment.add_filter("docstring", move |text: &str, indent: Option<usize>| {
        language.docstring(text, indent.unwrap_or_default())
    });
    environment
}

/// Print what is source code already and refuse everything else.
fn write_source(output: &mut Output, _state: &mut State, value: &Value) -> Result<(), Error> {
    // An `if` expression without `else` is undefined and prints nothing. Any other undefined value
    // was refused before this function is called.
    if value.is_undefined() {
        return Ok(());
    }
    if value.is_safe() || value.kind() == ValueKind::Number {
        return write!(output, "{value}").map_err(Error::from);
    }
    Err(Error::new(
        ErrorKind::BadEscape,
        format!(
            "a {} was written without `identifier`, `string_literal`, `comment` or `docstring`",
            value.kind()
        ),
    ))
}

#[cfg(test)]
mod tests {
    use minijinja::{ErrorKind, context};

    use super::environment;
    use crate::escape::{IdentifierKind, Language, Scope};

    fn render(source: &str) -> Result<String, minijinja::Error> {
        let mut scope = Scope::new(Language::Python);
        let context = context! {
            text => "it's \"x\"",
            names => ["class", "user-id"],
            count => 3,
            flag => true,
            ident => scope.claim("class", IdentifierKind::Variable),
        };
        environment(Language::Python).render_str(source, context)
    }

    #[test]
    fn filters_write_escaped_text() {
        for (template, expected) in [
            ("{{ text | string_literal }}", r#""it's \"x\"""#),
            ("{{ text | comment }}", "# it's \"x\""),
            ("{{ text | docstring }}", r#""""it's \"x\"""""#),
            ("{{ \"a\nb\" | comment(2) }}", "# a\n  # b"),
            ("{{ \"a\nb\" | docstring(2) }}", "\"\"\"a\n  b\n  \"\"\""),
            ("{{ names[0] | identifier(\"variable\") }}", "class_"),
            ("{{ names[1] | identifier(\"type\") }}", "UserId"),
            ("{{ ident }}", "class_"),
            ("{{ count }}", "3"),
            ("x{{ 1 if not flag }}y", "xy"),
        ] {
            assert_eq!(render(template).expect(template), expected, "{template}");
        }
    }

    #[test]
    fn escaped_strings_can_be_combined() {
        for (template, expected) in [
            ("{{ ident ~ (text | string_literal) }}", "class_\"it's \\\"x\\\"\""),
            ("{% set part %}({{ ident }}){% endset %}{{ part }}", "(class_)"),
            (
                "{% macro part(name) %}<{{ name }}>{% endmacro %}{{ part(ident) }}",
                "<class_>",
            ),
        ] {
            assert_eq!(render(template).expect(template), expected, "{template}");
        }
    }

    #[test]
    fn unescaped_strings_are_refused() {
        for template in [
            "{{ text }}",
            "{{ text ~ text }}",
            "{{ text ~ ident }}",
            "{{ ident ~ text }}",
            "{{ names }}",
            "{{ names | join(\", \") }}",
            "{{ [ident, text] | join }}",
            "{{ flag }}",
            "{{ none }}",
            "{% autoescape false %}{{ text }}{% endautoescape %}",
            "{% autoescape \"html\" %}{{ text }}{% endautoescape %}",
            "{% set part %}{{ text }}{% endset %}{{ part }}",
            "{% macro part() %}{{ text }}{% endmacro %}{{ part() }}",
            "{% if flag %}{% for name in names %}{{ name }}{% endfor %}{% endif %}",
        ] {
            let error = render(template).expect_err(template);
            assert_eq!(error.kind(), ErrorKind::BadEscape, "{template}: {error}");
        }
    }

    #[test]
    fn filters_that_undo_the_escaping_do_not_exist() {
        for filter in super::REMOVED_FILTERS {
            let error = render(&format!("{{{{ text | {filter} }}}}")).expect_err(filter);
            assert_eq!(error.kind(), ErrorKind::UnknownFilter, "{filter}");
        }
    }

    #[test]
    fn mistakes_in_a_template_are_errors() {
        for (template, kind) in [
            ("{{ missing }}", ErrorKind::UndefinedError),
            ("{{ count | string_literal }}", ErrorKind::InvalidOperation),
            ("{{ text | identifier(\"klass\") }}", ErrorKind::InvalidOperation),
        ] {
            let error = render(template).expect_err(template);
            assert_eq!(error.kind(), kind, "{template}: {error}");
        }
    }
}
