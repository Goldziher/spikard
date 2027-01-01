import json

# region: problem-codes
from spikard import ProblemCode


def next_step(code: str) -> str:
    """Say what a client does about the `code` member of a problem document."""
    match code:
        case ProblemCode.VALIDATION_ERROR:
            return "correct the listed fields"
        case ProblemCode.RATE_LIMITED:
            return "wait, then send the request again"
        case _:
            return "report the failure"


# endregion


def test_a_valid_order_reaches_the_handler(start):
    reply = start().request("POST", "/orders", body=json.dumps({"item": "tea", "quantity": 2}))

    assert reply.status == 200
    assert reply.json() == {"item": "tea", "quantity": 2}


def test_every_invalid_field_is_reported(start):
    reply = start().request("POST", "/orders", body=json.dumps({"item": "", "quantity": 0}))

    assert reply.status == 422
    problem = reply.json()
    assert next_step(problem["code"]) == "correct the listed fields"
    assert problem["title"] == "Request Validation Failed"
    assert problem["detail"] == "2 validation errors in request"
    assert sorted((error["loc"], error["type"]) for error in problem["errors"]) == [
        (["body", "item"], "string_too_short"),
        (["body", "quantity"], "greater_than_equal"),
    ]


def test_malformed_json_is_a_bad_request(start):
    reply = start().request("POST", "/orders", body='{"item":')

    assert reply.status == 400
    assert reply.json()["detail"] == "Invalid JSON in request body"
