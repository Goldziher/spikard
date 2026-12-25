//! What a template reads about JSON-RPC methods.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;

use super::{Builder, Expression, OperationView, Site, TypeView, View, documentation, json, type_names};
use crate::backend::order::Order;
use crate::backend::{Part, Profile};
use crate::escape::{Escaped, IdentifierKind, Scope};
use crate::frontend::{DiagnosticKind, Diagnostics};
use crate::ir::{
    AdditionalProperties, Api, Docs, Facets, Field, Operation, OperationBinding, ParamsStructure, ResponseCondition,
    Schema, Shape, TypeDef, TypeOrigin,
};

/// The context of the templates in `templates/json_rpc`, which import macros from those of the models.
#[derive(Serialize)]
pub(in crate::backend) struct RpcView {
    title: String,
    version: String,
    style: &'static str,
    /// Always [`Part::Routes`]: the imported macros then write types as members of the models.
    part: Part,
    /// The file to write.
    file: Part,
    /// The kinds of expressions in the params and results.
    uses: BTreeSet<&'static str>,
    /// Whether the models decode a union that the validation library cannot.
    decodes: bool,
    /// Empty. The imported templates declare them.
    types: Vec<TypeView>,
    operations: Vec<OperationView>,
    methods: Vec<MethodView>,
}

#[derive(Serialize)]
struct MethodView {
    name: Escaped,
    /// The name on the wire.
    id: String,
    /// The documentation and the errors that the document declares.
    docs: Option<String>,
    /// The type of the params. `None` when there are none or the language has no models.
    params: Option<Escaped>,
    /// The names of the params, in positional order.
    names: Vec<String>,
    /// The names of the params a call has to send.
    required: Vec<String>,
    by_name: bool,
    by_position: bool,
    /// `None` when the method is only a notification or the language has no models.
    result: Option<Expression>,
    /// Whether the method has no result.
    notification: bool,
}

impl RpcView {
    /// The view without types, for a language without models.
    pub(in crate::backend) fn untyped(api: &Api, style: &'static str, mut functions: Scope) -> Self {
        let methods = calls(api)
            .map(|(operation, structure)| MethodView::new(operation, structure, &mut functions))
            .collect();
        Self {
            title: api.info.title.clone(),
            version: api.info.version.clone(),
            style,
            part: Part::Routes,
            file: Part::Routes,
            uses: BTreeSet::new(),
            decodes: false,
            types: Vec::new(),
            operations: Vec::new(),
            methods,
        }
    }

    /// Select the file that the template writes next.
    pub(in crate::backend) const fn show(&mut self, file: Part) {
        self.file = file;
    }
}

impl View {
    /// The models of `api`, which has to come from [`with_params`], and its methods.
    pub(in crate::backend) fn json_rpc(
        api: &Api,
        params: &HashMap<String, String>,
        profile: &Profile,
        functions: Scope,
        diagnostics: &mut Diagnostics,
    ) -> (Self, RpcView) {
        let models = Self::new(api, profile, diagnostics);
        let mut methods = RpcView::untyped(api, profile.style, functions);
        let (_, names) = type_names(api, profile);
        let mut builder = Builder {
            api,
            profile,
            order: Order::new(&api.types),
            names,
            uses: BTreeSet::new(),
            diagnostics,
        };
        for ((operation, _), method) in calls(api).zip(&mut methods.methods) {
            method.params = params.get(&operation.id).map(|name| builder.type_name(name));
            if method.params.is_some() {
                builder.uses.insert("named");
            }
            method.result = operation
                .responses
                .iter()
                .filter(|response| is_result(&response.condition))
                .find_map(|response| json(&response.content))
                .map(|(media_type, schema)| builder.expression(schema, Site::operation(&media_type.pointer)));
        }
        methods.uses = builder.uses;
        methods.decodes = models.decodes;
        (models, methods)
    }

    /// Whether a model has a rule that only its JSON Schema states, not its type in Rust.
    pub(in crate::backend) fn has_unchecked_rules(&self) -> bool {
        self.types.iter().any(|definition| {
            let mut expressions = definition
                .fields
                .iter()
                .map(|field| &field.ty)
                .chain(definition.variants.iter().map(|variant| &variant.ty))
                .chain(&definition.target)
                .chain(&definition.extra);
            (definition.kind == "enum" && definition.base != "string") || expressions.any(is_unchecked)
        })
    }
}

impl MethodView {
    fn new(operation: &Operation, structure: ParamsStructure, functions: &mut Scope) -> Self {
        let names = |required: bool| {
            operation
                .parameters
                .iter()
                .filter(|parameter| parameter.required || !required)
                .map(|parameter| parameter.name.clone())
                .collect()
        };
        Self {
            name: functions.claim(&operation.id, IdentifierKind::Function),
            id: operation.id.clone(),
            docs: method_documentation(operation),
            params: None,
            names: names(false),
            required: names(true),
            by_name: structure != ParamsStructure::ByPosition,
            by_position: structure != ParamsStructure::ByName,
            result: None,
            notification: !operation
                .responses
                .iter()
                .any(|response| is_result(&response.condition)),
        }
    }
}

/// Add a struct for the params of every method, so that the models declare and check them. Also
/// returns the name of the struct for the name of each method that has params.
pub(in crate::backend) fn with_params(mut api: Api) -> (Api, HashMap<String, String>) {
    let mut names = HashMap::new();
    for operation in &api.operations {
        if operation.parameters.is_empty() || !matches!(operation.binding, OperationBinding::JsonRpc { .. }) {
            continue;
        }
        let mut name = format!("{} params", operation.id);
        while api.types.contains_key(&name) {
            name.push_str(" params");
        }
        let fields = operation
            .parameters
            .iter()
            .map(|parameter| {
                let mut facets = Facets {
                    docs: parameter.docs.clone(),
                    ..Facets::default()
                };
                // Nothing conflicts, because the parameter itself has no constraints.
                let _ = facets.absorb(parameter.schema.facets.clone());
                Field {
                    name: parameter.name.clone(),
                    required: parameter.required,
                    schema: Schema {
                        ty: parameter.schema.ty.clone(),
                        facets,
                    },
                }
            })
            .collect();
        let definition = TypeDef {
            name: name.clone(),
            origin: TypeOrigin::Inline,
            pointer: operation.pointer.clone(),
            shape: Shape::Struct {
                fields,
                additional_properties: AdditionalProperties::Unspecified,
                parents: Vec::new(),
            },
            facets: Facets {
                docs: Docs {
                    summary: Some(format!("The params of `{}`.", operation.id)),
                    ..Docs::default()
                },
                ..Facets::default()
            },
        };
        api.types.insert(name.clone(), definition);
        names.insert(operation.id.clone(), name);
    }
    (api, names)
}

/// The JSON-RPC methods of `api`, in document order.
fn calls(api: &Api) -> impl Iterator<Item = (&Operation, ParamsStructure)> {
    api.operations.iter().filter_map(|operation| match &operation.binding {
        OperationBinding::JsonRpc { params, .. } => Some((operation, *params)),
        OperationBinding::Http { .. } => None,
    })
}

/// Report the operations that are not JSON-RPC methods.
pub(in crate::backend) fn report_others(api: &Api, diagnostics: &mut Diagnostics) {
    for operation in &api.operations {
        if let OperationBinding::Http { .. } = operation.binding {
            diagnostics.push(
                DiagnosticKind::Unsupported,
                operation.pointer.clone(),
                "no JSON-RPC method is generated for an HTTP operation",
            );
        }
    }
}

const fn is_result(condition: &ResponseCondition) -> bool {
    matches!(condition, ResponseCondition::RpcResult { .. })
}

fn is_unchecked(expression: &Expression) -> bool {
    expression.kind == "literal"
        || !expression.limits.is_empty()
        || expression.item.as_deref().is_some_and(is_unchecked)
}

/// The documentation of a method, with its errors as a list.
fn method_documentation(operation: &Operation) -> Option<String> {
    let errors: Vec<_> = operation
        .responses
        .iter()
        .filter_map(|response| match &response.condition {
            ResponseCondition::RpcError { code, message } => {
                let description = response
                    .description
                    .as_ref()
                    .map_or_else(String::new, |text| format!(". {text}"));
                Some(format!("- `{code}`: {message}{description}"))
            }
            _ => None,
        })
        .collect();
    let mut paragraphs: Vec<_> = documentation(&operation.docs, None).into_iter().collect();
    if !errors.is_empty() {
        paragraphs.push(format!("Errors:\n\n{}", errors.join("\n")));
    }
    (!paragraphs.is_empty()).then(|| paragraphs.join("\n\n"))
}
