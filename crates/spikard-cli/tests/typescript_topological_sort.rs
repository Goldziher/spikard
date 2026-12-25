//! The order of TypeScript schemas, and the names and comments of the code around them.
//!
//! A schema that refers to another one has to follow it, or the module fails when it is loaded.
//! `openapi_backends` in `spikard-codegen` compares complete files with snapshots.

use spikard_cli::codegen::{DtoConfig, TargetLanguage, generate_from_openapi};
use std::path::Path;

fn generate_typescript(schema: &Path) -> String {
    generate_from_openapi(schema, TargetLanguage::TypeScript, &DtoConfig::default())
        .expect("Failed to generate TypeScript")
        .code
}

fn generate(document: &serde_json::Value) -> String {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("openapi.json");
    std::fs::write(&path, document.to_string()).expect("write the document");
    generate_typescript(&path)
}

fn generate_schemas(schemas: &serde_json::Value) -> String {
    generate(&serde_json::json!({
        "openapi": "3.0.0",
        "info": { "title": "Test */ API", "version": "1.0.0" },
        "paths": {},
        "components": { "schemas": schemas }
    }))
}

fn generate_paths(paths: &serde_json::Value) -> String {
    generate(&serde_json::json!({
        "openapi": "3.0.0",
        "info": { "title": "Test API", "version": "1.0.0" },
        "paths": paths
    }))
}

fn position(output: &str, text: &str) -> usize {
    output.find(text).unwrap_or_else(|| panic!("no `{text}` in:\n{output}"))
}

#[test]
fn schemas_of_a_cycle_are_declared_and_evaluated_on_first_use() {
    let reference = |name: &str| serde_json::json!({ "$ref": format!("#/components/schemas/{name}") });
    let output = generate_schemas(&serde_json::json!({
        "Tree": { "type": "object", "properties": {
            "children": { "type": "array", "items": reference("Tree") }
        } },
        "Author": { "type": "object", "properties": { "book": reference("Book") } },
        "Book": { "type": "object", "properties": { "author": reference("Author") } },
        "Shelf": { "type": "object", "properties": { "book": reference("Book") } }
    }));

    position(&output, "export const TreeSchema: z.ZodType<Tree> = z.object({");
    position(&output, "children: z.array(z.lazy(() => TreeSchema)).optional(),");
    let author = position(&output, "export const AuthorSchema: z.ZodType<Author> = z.object({");
    position(&output, "book: z.lazy(() => BookSchema).optional(),");
    let book = position(&output, "export const BookSchema: z.ZodType<Book> = z.object({");
    position(&output, "author: AuthorSchema.optional(),");
    let shelf = position(&output, "export const ShelfSchema = z.object({");
    assert!(author < book && book < shelf, "{output}");
}

#[test]
fn a_component_that_is_not_an_object_keeps_its_type_and_follows_its_variants() {
    let output = generate_schemas(&serde_json::json!({
        "Animal": { "oneOf": [
            { "$ref": "#/components/schemas/Zebra" },
            { "$ref": "#/components/schemas/Yak" }
        ] },
        "Switch": { "type": "object", "required": ["status"], "properties": {
            "status": { "$ref": "#/components/schemas/Status" }
        } },
        "Yak": { "type": "object", "properties": { "id": { "type": "string" } } },
        "Zebra": { "type": "object", "properties": { "id": { "type": "string" } } },
        "Status": { "type": "string", "enum": ["on", "off"], "nullable": true }
    }));

    position(&output, "export const StatusSchema = z.enum([\"on\", \"off\"]);");
    // Every reference to a nullable component is nullable.
    position(&output, "status: StatusSchema.nullable(),");
    let animal = position(
        &output,
        "export const AnimalSchema = z.union([ZebraSchema, YakSchema]);",
    );
    assert!(position(&output, "export const YakSchema") < animal, "{output}");
    assert!(position(&output, "export const ZebraSchema") < animal, "{output}");
}

#[test]
fn a_description_stays_inside_its_comment() {
    let output = generate_schemas(&serde_json::json!({
        "File": { "type": "object", "description": "Any /files/*/meta\nor none", "properties": {
            "name": { "type": "string" }
        } }
    }));
    position(&output, "// Test */ API 1.0.0\n");
    position(&output, "/**\n * Any /files/*\\/meta\n * or none\n */\n");
}

#[test]
fn a_summary_and_a_wildcard_path_stay_inside_the_comment_of_their_handler() {
    let output = generate_paths(&serde_json::json!({
        "/files/*/meta": { "get": { "summary": "All */ of\nit", "responses": {} } }
    }));
    position(
        &output,
        "/**\n * All *\\/ of\n * it\n */\nexport async function getFilesMeta(",
    );
    position(&output, "  app.get(\n    \"/files/*/meta\",\n");
}

#[test]
fn handler_names_and_inline_property_names_are_valid() {
    let output = generate_paths(&serde_json::json!({
        "/user-profiles": {
            "get": { "responses": { "200": { "description": "ok", "content": { "application/json": { "schema": {
                "type": "object",
                "required": ["user-id"],
                "properties": { "name": { "type": "string" }, "user-id": { "type": "string" } }
            } } } } } },
            "delete": { "operationId": "delete", "responses": { "200": { "description": "ok" } } }
        }
    }));
    position(&output, "export async function getUserProfiles(");
    position(&output, "  name: z.string().optional(),\n");
    position(&output, "  \"user-id\": z.string(),\n");
    position(&output, "export async function delete_(");
    position(&output, "    delete_,\n");
}
