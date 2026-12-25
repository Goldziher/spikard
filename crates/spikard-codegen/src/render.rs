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
//! The environment starts empty instead of with the built-ins of minijinja, several of which cut or
//! reorder an escaped string and keep it marked as safe (`split`, `lines`, `reverse`, `last`). Only the
//! built-in filters that `add_builtins` lists exist. They select and order values and never change a
//! string. Before adding one, check in the source of minijinja what it does to a safe string.
//!
//! [`Escaped`]: crate::escape::Escaped

use minijinja::value::ValueKind;
use minijinja::{
    AutoEscape, Environment, Error, ErrorKind, Output, State, UndefinedBehavior, Value, filters, functions,
    tests as checks,
};

use crate::escape::{IdentifierKind, Language};

/// An environment without templates, with the helpers of `language` as filters.
#[must_use]
pub fn environment(language: Language) -> Environment<'static> {
    let mut environment = Environment::empty();
    add_builtins(&mut environment);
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

/// Add the built-ins templates may use. Tests only return booleans, so none of them can write a string.
fn add_builtins(environment: &mut Environment<'static>) {
    environment.add_filter("default", filters::default);
    environment.add_filter("dictsort", filters::dictsort);
    environment.add_filter("items", filters::items);
    environment.add_filter("join", filters::join);
    environment.add_filter("length", filters::length);
    environment.add_filter("map", filters::map);
    environment.add_filter("reject", filters::reject);
    environment.add_filter("rejectattr", filters::rejectattr);
    environment.add_filter("select", filters::select);
    environment.add_filter("selectattr", filters::selectattr);
    environment.add_filter("sort", filters::sort);
    environment.add_filter("unique", filters::unique);

    environment.add_test("defined", checks::is_defined);
    environment.add_test("undefined", checks::is_undefined);
    environment.add_test("none", checks::is_none);
    environment.add_test("true", checks::is_true);
    environment.add_test("false", checks::is_false);
    environment.add_test("number", checks::is_number);
    environment.add_test("string", checks::is_string);
    environment.add_test("sequence", checks::is_sequence);
    environment.add_test("mapping", checks::is_mapping);
    environment.add_test("eq", checks::is_eq);
    environment.add_test("ne", checks::is_ne);
    environment.add_test("in", checks::is_in);

    environment.add_function("range", functions::range);
    environment.add_function("dict", functions::dict);
    environment.add_function("namespace", functions::namespace);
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

    /// Built-ins of minijinja that mark a string as safe, or keep it marked while they change it.
    #[test]
    fn filters_that_undo_the_escaping_do_not_exist() {
        for filter in [
            "capitalize",
            "e",
            "escape",
            "first",
            "format",
            "indent",
            "last",
            "lines",
            "lower",
            "replace",
            "reverse",
            "safe",
            "split",
            "string",
            "title",
            "tojson",
            "trim",
            "upper",
        ] {
            let error = render(&format!("{{{{ text | {filter} }}}}")).expect_err(filter);
            assert_eq!(error.kind(), ErrorKind::UnknownFilter, "{filter}");
        }
    }

    #[test]
    fn an_escaped_string_cannot_be_taken_apart() {
        for (template, kind) in [
            ("{{ text | comment | split(\"# \") | last }}", ErrorKind::UnknownFilter),
            (
                "{{ (text | string_literal) | split('\"') | last }}",
                ErrorKind::UnknownFilter,
            ),
            ("{{ [ident] | map(\"reverse\") | join }}", ErrorKind::UnknownFilter),
            (
                "{% filter reverse %}{{ text | comment }}{% endfilter %}",
                ErrorKind::UnknownFilter,
            ),
            ("{{ (text | comment)[2:] }}", ErrorKind::BadEscape),
        ] {
            let error = render(template).expect_err(template);
            assert_eq!(error.kind(), kind, "{template}: {error}");
        }
    }

    #[test]
    fn values_can_be_selected_and_ordered() {
        for (template, expected) in [
            ("{{ names | length }}", "2"),
            (
                "{{ names | sort | map(\"identifier\", \"type\") | join }}",
                "ClassUserId",
            ),
            (
                "{% for name in names | select(\"ne\", \"class\") %}{{ name | string_literal }}{% endfor %}",
                "\"user-id\"",
            ),
            ("{% for index in range(2) %}{{ index }}{% endfor %}", "01"),
            (
                "{% if flag is defined and flag is not none %}{{ count }}{% endif %}",
                "3",
            ),
        ] {
            assert_eq!(render(template).expect(template), expected, "{template}");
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
