//! PHP code generation from `OpenAPI` schemas

mod schema;

use self::schema::{PhpType, Place, Schemas};
use super::PhpDtoStyle;
use anyhow::Result;
use openapiv3::{
    Content, OpenAPI, Operation, Parameter, ParameterSchemaOrContent, PathItem, ReferenceOr, Response, Schema,
    StatusCode,
};
use spikard_codegen::backend::{Owner, ProjectFile};
use spikard_codegen::escape::{IdentifierKind, Language, Scope, php};
use spikard_codegen::frontend::Diagnostic;
use spikard_codegen::ir::MediaKind;
use std::collections::{BTreeMap, BTreeSet};
use std::mem::discriminant;

/// The name of the body among the arguments of a handler.
const BODY: &str = "body";

/// Which version of the method for an operation is generated.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MethodForm {
    /// A route that the user completes in place
    Route,
    /// A member of an interface
    Declaration,
    /// A route that calls the member of the interface
    Delegate,
    /// The member of the interface, which the user completes
    Stub,
}

/// The routes with the same first path segment, and the names of what is generated for them.
struct Controller {
    class: String,
    interface: String,
    handler: String,
    methods: Vec<Method>,
}

struct Method {
    path: String,
    verb: &'static str,
    name: String,
    docs: String,
    /// In the order of the signature
    arguments: Vec<Argument>,
    return_type: PhpType,
}

struct Argument {
    name: String,
    php_type: PhpType,
    /// What the documentation says besides the type
    note: String,
    required: bool,
}

/// The code of a document before it is divided into files.
struct Document {
    models: String,
    controllers: Vec<Controller>,
    unsupported: Vec<Diagnostic>,
}

/// An operation and where the document describes it.
struct Route<'a> {
    path: &'a str,
    verb: &'static str,
    item: &'a PathItem,
    operation: &'a Operation,
}

pub struct PhpGenerator {
    spec: OpenAPI,
    style: PhpDtoStyle,
}

impl PhpGenerator {
    #[must_use]
    pub const fn new(spec: OpenAPI, style: PhpDtoStyle) -> Self {
        Self { spec, style }
    }

    /// Generate complete PHP code from `OpenAPI` spec
    /// Returns the complete PHP file as a string
    ///
    /// # Errors
    ///
    /// Returns an error if the generator does not support a construct of the schema.
    pub fn generate(&self) -> Result<String> {
        match self.style {
            PhpDtoStyle::ReadonlyClass => {}
        }
        let document = self.document();
        let mut output = format!(
            "{}// Schema Models\n\n{}\n// Controller Classes\n\n",
            self.generate_header(),
            document.models
        );
        for controller in &document.controllers {
            let class = &controller.class;
            output.push_str(&format!(
                "/**\n * {class} - Generated controller for API routes\n */\nclass {class}\n{{\n{}}}\n\n",
                methods(controller, MethodForm::Route)
            ));
        }
        output.push_str(&self.generate_main());

        Ok(output)
    }

    /// Generate the models and routes apart from the handlers, which the user completes.
    ///
    /// Every group of routes is a controller that calls an interface. PHP refuses to load a handler
    /// class that lacks a method of its interface.
    ///
    /// # Errors
    ///
    /// Returns an error if the generator does not support a construct of the schema.
    pub fn project(&self) -> Result<Vec<ProjectFile>> {
        let file = |name, owner, code: String| ProjectFile {
            name,
            extension: "php",
            owner,
            code: format!("{}\n", code.trim_end()),
        };
        let document = self.document();
        let header = self.generate_header();
        let models = format!("{header}// Schema Models\n\n{}", document.models);
        let mut routes = format!("{header}require_once __DIR__ . '/Models.php';\n\n");
        let mut handlers = "<?php\n\ndeclare(strict_types=1);\n\nnamespace SpikardGenerated;\n\n\
                            require_once __DIR__ . '/Routes.php';\n\n"
            .to_owned();
        let mut instances = String::new();
        for controller in &document.controllers {
            let Controller {
                class,
                interface,
                handler,
                ..
            } = controller;
            routes.push_str(&format!(
                "/**\n * What the routes of {class} need\n */\ninterface {interface}\n{{\n{}}}\n\n",
                methods(controller, MethodForm::Declaration)
            ));
            routes.push_str(&format!(
                "/**\n * {class} - Generated controller for API routes\n */\nfinal class {class}\n{{\n    \
                 public function __construct(private readonly {interface} $handlers)\n    {{\n    }}\n\n{}}}\n\n",
                methods(controller, MethodForm::Delegate)
            ));
            handlers.push_str(&format!(
                "final class {handler} implements {interface}\n{{\n{}}}\n\n",
                methods(controller, MethodForm::Stub)
            ));
            instances.push_str(&format!("        new {class}(new {handler}()),\n"));
        }
        routes.push_str(&format!(
            "/**\n * One controller for every group of routes, with the handlers of Handlers.php.\n *\n \
             * The Route attributes are those of symfony/routing. Spikard does not read them.\n *\n \
             * @return list<object>\n */\nfunction createControllers(): array\n{{\n    \
             require_once __DIR__ . '/Handlers.php';\n\n    return [\n{instances}    ];\n}}\n"
        ));
        Ok(vec![
            file("Models", Owner::Generator, models),
            file("Routes", Owner::Generator, routes),
            file("Handlers", Owner::User, handlers),
        ])
    }

    /// What the document contains and the generated code does not carry.
    #[must_use]
    pub fn unsupported(&self) -> Vec<Diagnostic> {
        self.document().unsupported
    }

    fn document(&self) -> Document {
        let mut schemas = Schemas::new(&self.spec);
        let controllers = self
            .group_routes()
            .into_iter()
            .map(|(name, routes)| self.controller(&mut schemas, &name, &routes))
            .collect();
        let (models, unsupported) = schemas.finish();
        Document {
            models,
            controllers,
            unsupported,
        }
    }

    /// Generate PHP file header with strict types and namespace declaration
    fn generate_header(&self) -> String {
        let summary = php::docstring(
            &format!(
                "Generated by Spikard OpenAPI code generator\nOpenAPI Version: {}\nTitle: {}\nDO NOT EDIT - regenerate from OpenAPI schema",
                self.spec.openapi, self.spec.info.title
            ),
            0,
        );

        format!("<?php\n{summary}\n\ndeclare(strict_types=1);\n\nnamespace SpikardGenerated;\n\n")
    }

    /// Group operations by controller name based on API path
    fn group_routes(&self) -> BTreeMap<String, Vec<Route<'_>>> {
        let mut controllers: BTreeMap<String, Vec<Route<'_>>> = BTreeMap::new();
        for (path, item) in &self.spec.paths.paths {
            let ReferenceOr::Item(item) = item else {
                continue;
            };
            let segment = path.split('/').find(|part| !part.is_empty() && !part.starts_with('{'));
            let name = php::identifier(
                &format!("{} controller", segment.unwrap_or("default")),
                IdentifierKind::Type,
            );
            let routes = controllers.entry(name.to_string()).or_default();
            for (verb, operation) in [
                ("GET", &item.get),
                ("POST", &item.post),
                ("PUT", &item.put),
                ("DELETE", &item.delete),
                ("PATCH", &item.patch),
            ] {
                if let Some(operation) = operation {
                    routes.push(Route {
                        path,
                        verb,
                        item,
                        operation,
                    });
                }
            }
        }
        controllers.retain(|_, routes| !routes.is_empty());
        controllers
    }

    fn controller<'a>(&'a self, schemas: &mut Schemas<'a>, name: &str, routes: &[Route<'a>]) -> Controller {
        let group = name.strip_suffix("Controller").unwrap_or(name);
        let mut claim = |text: &str| schemas.scope.claim(text, IdentifierKind::Type).to_string();
        let (class, interface, handler) = (
            claim(name),
            claim(&format!("{group}Handlers")),
            claim(&format!("{group}Handler")),
        );
        let mut names = Scope::new(Language::Php);
        Controller {
            class,
            interface,
            handler,
            methods: routes
                .iter()
                .map(|route| self.method(schemas, &mut names, route))
                .collect(),
        }
    }

    fn method<'a>(&'a self, schemas: &mut Schemas<'a>, names: &mut Scope, route: &Route<'a>) -> Method {
        let Route {
            path, verb, operation, ..
        } = *route;
        let id = operation
            .operation_id
            .clone()
            .unwrap_or_else(|| format!("{} {path}", verb.to_lowercase()));
        let pointer = format!("/paths/{}/{}", pointer_token(path), verb.to_lowercase());

        let mut arguments = self.arguments(schemas, route, &id, &pointer);
        arguments.extend(self.body(schemas, operation, &id, &pointer));
        // PHP needs the arguments without a default value first.
        arguments.sort_by_key(|argument| !argument.required);
        let return_type = self.return_type(schemas, operation, &id, &pointer);

        Method {
            path: path.to_owned(),
            verb,
            name: names.claim(&id, IdentifierKind::Function).to_string(),
            docs: method_docs(operation, &arguments, &return_type),
            arguments,
            return_type,
        }
    }

    /// The parameters of the operation and of its path item, path parameters first.
    fn arguments<'a>(&'a self, schemas: &mut Schemas<'a>, route: &Route<'a>, id: &str, pointer: &str) -> Vec<Argument> {
        let path_pointer = format!("/paths/{}", pointer_token(route.path));
        let mut parameters: Vec<(&Parameter, String)> = Vec::new();
        for (declared, base) in [
            (&route.item.parameters, path_pointer.as_str()),
            (&route.operation.parameters, pointer),
        ] {
            for (index, parameter) in declared.iter().enumerate() {
                let pointer = format!("{base}/parameters/{index}");
                let Some(parameter) = self.parameter(parameter) else {
                    schemas.report(
                        pointer,
                        "this reference names no parameter, so the handler does not get it",
                    );
                    continue;
                };
                // A parameter of the operation replaces the one of the path item.
                match parameters.iter_mut().find(|(known, _)| is_same(known, parameter)) {
                    Some(known) => *known = (parameter, pointer),
                    None => parameters.push((parameter, pointer)),
                }
            }
        }
        parameters.sort_by_key(|(parameter, _)| !matches!(parameter, Parameter::Path { .. }));

        let mut names = Scope::new(Language::Php);
        names.reserve(BODY);
        parameters
            .into_iter()
            .map(|(parameter, pointer)| {
                let data = parameter.parameter_data_ref();
                let (location, required) = match parameter {
                    Parameter::Path { .. } => ("path parameter", true),
                    Parameter::Query { .. } => ("query parameter", data.required),
                    Parameter::Header { .. } => ("header", data.required),
                    Parameter::Cookie { .. } => ("cookie", data.required),
                };
                let name = names.claim(&data.name, IdentifierKind::Variable).to_string();
                let place = |pointer| Place {
                    pointer,
                    name: format!("{id} {}", data.name),
                };
                let php_type = match &data.format {
                    ParameterSchemaOrContent::Schema(schema) => {
                        schemas.type_of(schema, &place(format!("{pointer}/schema")))
                    }
                    ParameterSchemaOrContent::Content(content) => {
                        if let Some((schema, path)) = json_schema(content) {
                            schemas.type_of(schema, &place(format!("{pointer}/{path}")))
                        } else {
                            schemas.report(
                                format!("{pointer}/content"),
                                "only JSON content has a type, so the parameter accepts any value",
                            );
                            PhpType::mixed()
                        }
                    }
                };
                Argument {
                    note: if matches!(parameter, Parameter::Header { .. } | Parameter::Cookie { .. }) {
                        format!(" {location} {}", doc_text(&data.name))
                    } else {
                        wire_note(location, &data.name, &name)
                    },
                    name,
                    php_type: php_type.or_null(!required),
                    required,
                }
            })
            .collect()
    }

    fn parameter<'a>(&'a self, parameter: &'a ReferenceOr<Parameter>) -> Option<&'a Parameter> {
        let components = self.spec.components.as_ref();
        resolve(parameter, "#/components/parameters/", |name| {
            components?.parameters.get(name)
        })
    }

    fn body<'a>(
        &'a self,
        schemas: &mut Schemas<'a>,
        operation: &'a Operation,
        id: &str,
        pointer: &str,
    ) -> Option<Argument> {
        let pointer = format!("{pointer}/requestBody");
        let components = self.spec.components.as_ref();
        let Some(body) = resolve(
            operation.request_body.as_ref()?,
            "#/components/requestBodies/",
            |name| components?.request_bodies.get(name),
        ) else {
            schemas.report(
                pointer,
                "this reference names no request body, so the handler does not get it",
            );
            return None;
        };
        let (schema, path) = json_schema(&body.content)?;
        let place = Place {
            pointer: format!("{pointer}/{path}"),
            name: format!("{id} RequestBody"),
        };
        Some(Argument {
            name: BODY.to_owned(),
            php_type: schemas.type_of(schema, &place).or_null(!body.required),
            note: String::new(),
            // It has no default value: a handler always gets the body, or null.
            required: true,
        })
    }

    /// The JSON body of the first successful response that has one.
    fn return_type<'a>(
        &'a self,
        schemas: &mut Schemas<'a>,
        operation: &'a Operation,
        id: &str,
        pointer: &str,
    ) -> PhpType {
        let mut responses: Vec<_> = operation
            .responses
            .responses
            .iter()
            .filter_map(|(status, response)| Some((success_rank(status)?, status, response)))
            .collect();
        responses.sort_by_key(|(rank, ..)| *rank);
        for (_, status, response) in responses {
            let pointer = format!("{pointer}/responses/{status}");
            let Some(response) = self.response(response) else {
                schemas.report(pointer, "this reference names no response, so its body has no type");
                continue;
            };
            if let Some((schema, path)) = json_schema(&response.content) {
                let place = Place {
                    pointer: format!("{pointer}/{path}"),
                    name: format!("{id} ResponseBody"),
                };
                return schemas.type_of(schema, &place);
            }
        }
        PhpType::any_array()
    }

    fn response<'a>(&'a self, response: &'a ReferenceOr<Response>) -> Option<&'a Response> {
        let components = self.spec.components.as_ref();
        resolve(response, "#/components/responses/", |name| {
            components?.responses.get(name)
        })
    }

    fn generate_main(&self) -> String {
        format!(
            r"
/**
 * The Route attributes are those of symfony/routing 6.4 and later. A Symfony application reads them
 * from the controllers that it has as services. It needs argument resolvers of your own for bodies,
 * headers, cookies and query parameters. Spikard does not read the attributes.
 */

{}
",
            php::docstring(
                &format!(
                    "Application Information:\nTitle: {}\nVersion: {}\nOpenAPI: {}",
                    self.spec.info.title, self.spec.info.version, self.spec.openapi
                ),
                0
            )
        )
    }
}

/// The methods of a controller, or of the types that go with it.
fn methods(controller: &Controller, form: MethodForm) -> String {
    let methods: Vec<_> = controller
        .methods
        .iter()
        .map(|method| render_method(method, form))
        .collect();
    methods.join("\n")
}

fn render_method(method: &Method, form: MethodForm) -> String {
    let Method {
        path,
        verb,
        name,
        docs,
        arguments,
        return_type,
    } = method;
    let mut output = docs.clone();
    if matches!(form, MethodForm::Route | MethodForm::Delegate) {
        // The full name cannot clash with a model that is called `Route`.
        output.push_str(&format!(
            "    #[\\Symfony\\Component\\Routing\\Attribute\\Route({}, methods: ['{verb}'])]\n",
            php::string_literal(path)
        ));
    }
    let signature: Vec<_> = arguments
        .iter()
        .map(|argument| {
            let default = if argument.required { "" } else { " = null" };
            format!("{} ${}{default}", argument.php_type.hint(), argument.name)
        })
        .collect();
    output.push_str(&format!(
        "    public function {name}({}): {}",
        signature.join(", "),
        return_type.hint()
    ));
    match form {
        MethodForm::Declaration => output.push_str(";\n"),
        MethodForm::Route | MethodForm::Stub => output.push_str(
            "\n    {\n        // Implement this endpoint\n        \
             throw new \\RuntimeException('Not implemented');\n    }\n",
        ),
        MethodForm::Delegate => {
            let names: Vec<_> = arguments.iter().map(|argument| format!("${}", argument.name)).collect();
            output.push_str(&format!(
                "\n    {{\n        return $this->handlers->{name}({});\n    }}\n",
                names.join(", ")
            ));
        }
    }
    output
}

fn method_docs(operation: &Operation, arguments: &[Argument], return_type: &PhpType) -> String {
    let mut docs = "    /**\n".to_owned();
    if let Some(summary) = &operation.summary {
        docs.push_str(&doc_lines(summary));
    }
    if let Some(description) = &operation.description {
        docs.push_str("     * \n");
        docs.push_str(&doc_lines(description));
    }
    docs.push_str("     * \n");
    for argument in arguments {
        docs.push_str(&format!(
            "     * @param {} ${}{}\n",
            argument.php_type.phpdoc(),
            argument.name,
            argument.note
        ));
    }
    docs.push_str(&format!("     * @return {}\n     */\n", return_type.phpdoc()));
    docs
}

fn is_same(left: &Parameter, right: &Parameter) -> bool {
    discriminant(left) == discriminant(right) && left.parameter_data_ref().name == right.parameter_data_ref().name
}

/// The order in which the responses of an operation are considered. `None` for the other responses.
const fn success_rank(status: &StatusCode) -> Option<u8> {
    match status {
        StatusCode::Code(200) => Some(0),
        StatusCode::Code(201) => Some(1),
        StatusCode::Code(202..=299) => Some(2),
        StatusCode::Range(2) => Some(3),
        _ => None,
    }
}

/// The schema of the JSON media type of `content` and the pointer to it from the parent of `content`.
fn json_schema(content: &Content) -> Option<(&ReferenceOr<Schema>, String)> {
    let (media_type, body) = content
        .iter()
        .filter(|(media_type, body)| MediaKind::of(media_type) == MediaKind::Json && body.schema.is_some())
        .min_by_key(|(media_type, _)| *media_type != "application/json")?;
    let pointer = format!("content/{}/schema", pointer_token(media_type));
    body.schema.as_ref().map(|schema| (schema, pointer))
}

/// What `item` is, or refers to among the components.
fn resolve<'a, T>(
    mut item: &'a ReferenceOr<T>,
    prefix: &str,
    component: impl Fn(&str) -> Option<&'a ReferenceOr<T>>,
) -> Option<&'a T> {
    let mut seen = BTreeSet::new();
    loop {
        match item {
            ReferenceOr::Item(item) => return Some(item),
            ReferenceOr::Reference { reference } => {
                if !seen.insert(reference.as_str()) {
                    return None;
                }
                item = component(reference.strip_prefix(prefix)?)?;
            }
        }
    }
}

/// `name` as one step of a JSON pointer.
fn pointer_token(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

/// The name in the document, if the PHP name is another one.
fn wire_note(what: &str, wire: &str, name: &str) -> String {
    if wire == name {
        String::new()
    } else {
        format!(" {what} {}", doc_text(wire))
    }
}

/// `text` as a part of a line in a docblock.
fn doc_text(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let comment = php::docstring(&text, 0);
    let content = comment.as_str();
    content
        .strip_prefix("/**")
        .and_then(|content| content.strip_suffix("*/"))
        .unwrap_or(content)
        .trim()
        .to_owned()
}

/// `text` as lines of a docblock that the caller opens and closes.
fn doc_lines(text: &str) -> String {
    text.lines()
        .map(|line| {
            let line = php::docstring(line, 0);
            let content = line.as_str().trim_start_matches("/**").trim_end_matches("*/").trim();
            format!("     * {content}\n")
        })
        .collect()
}
