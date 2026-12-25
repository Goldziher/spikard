//! Test TypeScript code generation with complex nested schemas
//! Verifies that schemas are generated in topologically sorted order
//! to avoid "variable used before declaration" errors

use spikard_cli::codegen::{DtoConfig, TargetLanguage, generate_from_openapi};
use std::path::Path;

fn generate_typescript(schema: &Path) -> String {
    generate_from_openapi(schema, TargetLanguage::TypeScript, &DtoConfig::default())
        .expect("Failed to generate TypeScript")
        .code
}

#[test]
fn typescript_schema_generation_handles_complex_nested_with_correct_ordering() {
    let schema_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testing_data/openapi_schemas/complex_nested.json"
    );
    let output = generate_typescript(Path::new(schema_path));

    println!("Generated TypeScript code:\n{output}");

    assert!(
        output.contains("export const SubtaskSchema"),
        "Should generate Subtask schema"
    );
    assert!(
        output.contains("export const MemberSchema"),
        "Should generate Member schema"
    );
    assert!(
        output.contains("export const TaskSchema"),
        "Should generate Task schema"
    );
    assert!(
        output.contains("export const OrganizationSchema"),
        "Should generate Organization schema"
    );
    assert!(
        output.contains("export const ProjectSchema"),
        "Should generate Project schema"
    );

    let member_pos = output
        .find("export const MemberSchema")
        .expect("Member schema not found");
    let organization_pos = output
        .find("export const OrganizationSchema")
        .expect("Organization schema not found");
    let task_pos = output.find("export const TaskSchema").expect("Task schema not found");
    let project_pos = output
        .find("export const ProjectSchema")
        .expect("Project schema not found");

    assert!(
        member_pos < organization_pos,
        "Member should be defined before Organization (Member is referenced by Organization)"
    );
    assert!(
        member_pos < task_pos,
        "Member should be defined before Task (Member is referenced by Task)"
    );
    assert!(
        member_pos < project_pos,
        "Member should be defined before Project (Member is referenced by Project)"
    );

    let task_timeline_pos = output
        .find("export const TaskTimelineSchema")
        .expect("TaskTimeline schema not found");
    let task_schema_def_pos = output
        .find("export const TaskSchema")
        .expect("Task schema definition not found");
    assert!(
        task_timeline_pos < task_schema_def_pos,
        "TaskTimeline should be defined before Task (Task references TaskTimeline)"
    );

    let subtask_pos = output
        .find("export const SubtaskSchema")
        .expect("Subtask schema not found");
    assert!(
        subtask_pos < task_schema_def_pos,
        "Subtask should be defined before Task (Task references Subtask in array)"
    );

    let milestone_pos = output
        .find("export const MilestoneSchema")
        .expect("Milestone schema not found");
    let timeline_def_pos = output
        .find("export const TimelineSchema")
        .expect("Timeline definition not found");
    assert!(
        milestone_pos < timeline_def_pos,
        "Milestone should be defined before Timeline (Timeline references Milestone)"
    );

    let project_def_pos = output
        .find("export const ProjectSchema")
        .expect("Project definition not found");
    assert!(
        timeline_def_pos < project_def_pos,
        "Timeline should be defined before Project (Project references Timeline)"
    );

    assert!(output.contains("z.object"), "Should generate Zod objects");
    assert!(output.contains("z.array"), "Should generate Zod arrays");
    assert!(output.contains("z.string"), "Should generate Zod strings");
    assert!(output.contains("export type"), "Should generate type exports");
}

#[test]
fn typescript_generation_handles_simple_schema_without_cycles() {
    let simple_spec = serde_json::json!({
        "openapi": "3.0.0",
        "info": { "title": "Simple API", "version": "1.0.0" },
        "paths": {},
        "components": {
            "schemas": {
                "User": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string" },
                        "name": { "type": "string" }
                    },
                    "required": ["id", "name"]
                }
            }
        }
    });

    let directory = tempfile::tempdir().expect("temp dir");
    let schema_path = directory.path().join("openapi.json");
    std::fs::write(&schema_path, simple_spec.to_string()).expect("Failed to write schema file");
    let output = generate_typescript(&schema_path);

    assert!(
        output.contains("export const UserSchema"),
        "Should generate User schema"
    );
    assert!(output.contains("z.object"), "Should use Zod z.object");
    assert!(output.contains("id: z.string()"), "Should have id as string");
    assert!(output.contains("name: z.string()"), "Should have name as string");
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
