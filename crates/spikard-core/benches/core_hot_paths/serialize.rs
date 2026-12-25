//! The error bodies a client receives: RFC 9457 problem details.

use crate::{POOL_SIZE, counting};
use criterion::{BenchmarkId, Criterion};
use serde_json::{Value, json};
use spikard_core::{ProblemDetails, ValidationError, ValidationErrorDetail};
use std::hint::black_box;

fn validation_error(seed: usize, error_count: usize) -> ValidationError {
    let errors = (0..error_count)
        .map(|index| ValidationErrorDetail {
            error_type: "greater_than_equal".to_string(),
            loc: vec![
                "body".to_string(),
                "items".to_string(),
                index.to_string(),
                "quantity".to_string(),
            ],
            msg: format!("Input should be greater than or equal to {seed}"),
            input: json!(index),
            ctx: Some(json!({ "ge": seed })),
        })
        .collect();
    ValidationError { errors }
}

/// The two steps the server runs for a rejected request.
fn validation_problem(error: &ValidationError) -> String {
    ProblemDetails::from_validation_error(error)
        .to_json()
        .expect("problem details serialize")
}

fn not_found_problem(detail: &str) -> String {
    ProblemDetails::not_found(detail)
        .to_json()
        .expect("problem details serialize")
}

fn parse(body: &str) -> Value {
    serde_json::from_str(body).expect("problem details are valid JSON")
}

pub fn benches(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("serialize");

    let details: Vec<String> = (0..POOL_SIZE).map(|seed| format!("No order with id {seed}")).collect();
    let problem = parse(&not_found_problem(&details[0]));
    assert_eq!(problem["status"], 404);
    assert_eq!(problem["detail"], "No order with id 0");
    let mut detail_cycle = details.iter().cycle();
    group.bench_function(BenchmarkId::new("problem_details", "not_found"), |bencher| {
        counting::iter(bencher, || {
            detail_cycle.next().map(|detail| not_found_problem(black_box(detail)))
        });
    });

    for (label, error_count) in [("1_error", 1), ("10_errors", 10)] {
        let errors: Vec<ValidationError> = (0..POOL_SIZE).map(|seed| validation_error(seed, error_count)).collect();
        let problem = parse(&validation_problem(&errors[0]));
        assert_eq!(problem["status"], 422);
        assert_eq!(problem["errors"].as_array().map(Vec::len), Some(error_count));

        let mut error_cycle = errors.iter().cycle();
        group.bench_function(BenchmarkId::new("problem_details", label), |bencher| {
            counting::iter(bencher, || {
                error_cycle.next().map(|error| validation_problem(black_box(error)))
            });
        });
    }

    group.finish();
}
