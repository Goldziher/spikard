//! Test TypeScript code generation with complex nested schemas
//! Verifies that schemas are generated in topologically sorted order
//! to avoid "variable used before declaration" errors

use spikard_cli::codegen::{NodeDtoStyle, TypeScriptGenerator};
use std::fs;

#[test]
fn typescript_schema_generation_handles_complex_nested_with_correct_ordering() {
    let schema_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testing_data/openapi_schemas/complex_nested.json"
    );
    let schema_content = fs::read_to_string(schema_path).expect("Failed to read schema file");
    let spec: openapiv3::OpenAPI = serde_json::from_str(&schema_content).expect("Failed to parse OpenAPI schema");

    let generator = TypeScriptGenerator::new(spec, NodeDtoStyle::Zod);
    let output = generator.generate().expect("Failed to generate TypeScript");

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

    let spec: openapiv3::OpenAPI = serde_json::from_value(simple_spec).expect("Failed to create spec");

    let generator = TypeScriptGenerator::new(spec, NodeDtoStyle::Zod);
    let output = generator.generate().expect("Failed to generate TypeScript");

    assert!(
        output.contains("export const UserSchema"),
        "Should generate User schema"
    );
    assert!(output.contains("z.object"), "Should use Zod z.object");
    assert!(output.contains("id: z.string()"), "Should have id as string");
    assert!(output.contains("name: z.string()"), "Should have name as string");
}

fn generate(schemas: &serde_json::Value) -> String {
    let spec: openapiv3::OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.0",
        "info": { "title": "Test */ API", "version": "1.0.0" },
        "paths": {},
        "components": { "schemas": schemas }
    }))
    .expect("Failed to create spec");
    TypeScriptGenerator::new(spec, NodeDtoStyle::Zod)
        .generate()
        .expect("Failed to generate TypeScript")
}

fn position(output: &str, text: &str) -> usize {
    output.find(text).unwrap_or_else(|| panic!("no `{text}` in:\n{output}"))
}

#[test]
fn schemas_of_a_cycle_are_declared_and_evaluated_on_first_use() {
    let reference = |name: &str| serde_json::json!({ "$ref": format!("#/components/schemas/{name}") });
    let output = generate(&serde_json::json!({
        "Tree": { "type": "object", "properties": {
            "children": { "type": "array", "items": reference("Tree") }
        } },
        "Author": { "type": "object", "properties": { "book": reference("Book") } },
        "Book": { "type": "object", "properties": { "author": reference("Author") } },
        "Shelf": { "type": "object", "properties": { "book": reference("Book") } }
    }));

    position(
        &output,
        "export const TreeSchema: z.ZodTypeAny = z.lazy(() => z.object({",
    );
    let author = position(
        &output,
        "export const AuthorSchema: z.ZodTypeAny = z.lazy(() => z.object({",
    );
    let book = position(&output, "export const BookSchema = z.object({");
    let shelf = position(&output, "export const ShelfSchema = z.object({");
    assert!(author < book && book < shelf, "{output}");
}

#[test]
fn a_component_that_is_not_an_object_keeps_its_type_and_follows_its_variants() {
    let output = generate(&serde_json::json!({
        "Animal": { "oneOf": [
            { "$ref": "#/components/schemas/Zebra" },
            { "$ref": "#/components/schemas/Yak" }
        ] },
        "Yak": { "type": "object", "properties": { "id": { "type": "string" } } },
        "Zebra": { "type": "object", "properties": { "id": { "type": "string" } } },
        "Status": { "type": "string", "enum": ["on", "off"], "nullable": true }
    }));

    position(
        &output,
        "export const StatusSchema = z.enum([\"on\", \"off\"]).nullable();",
    );
    let animal = position(
        &output,
        "export const AnimalSchema = z.union([ZebraSchema, YakSchema]);",
    );
    assert!(position(&output, "export const YakSchema") < animal, "{output}");
    assert!(position(&output, "export const ZebraSchema") < animal, "{output}");
}

#[test]
fn a_description_stays_inside_its_comment() {
    let output = generate(&serde_json::json!({
        "File": { "type": "object", "description": "Any /files/*/meta\nor none", "properties": {} }
    }));
    position(&output, "/** Any /files/* /meta or none */");
}

fn generate_paths(paths: &serde_json::Value) -> String {
    let spec: openapiv3::OpenAPI = serde_json::from_value(serde_json::json!({
        "openapi": "3.0.0",
        "info": { "title": "Test API", "version": "1.0.0" },
        "paths": paths
    }))
    .expect("Failed to create spec");
    TypeScriptGenerator::new(spec, NodeDtoStyle::Zod)
        .generate()
        .expect("Failed to generate TypeScript")
}

#[test]
fn a_summary_and_a_wildcard_path_stay_inside_the_comment_of_their_handler() {
    let output = generate_paths(&serde_json::json!({
        "/a/*/b": { "get": { "summary": "All */ of\nit", "responses": {} } }
    }));
    position(
        &output,
        "/**\n * All * / of it\n * Route: GET /a/* /b\n */\nexport function get_a_b(_request: Request)",
    );
    position(&output, "route(\"/a/*/b\", { methods: [\"GET\"] })(get_a_b);");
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
            "delete": { "operationId": "delete", "responses": {} }
        }
    }));
    position(
        &output,
        "export function get_user_profiles(_request: Request): { name?: string; \"user-id\": string } {",
    );
    position(&output, "export function _delete(_request: Request)");
    position(&output, "{ methods: [\"DELETE\"] })(_delete);");
}
