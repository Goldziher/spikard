import json


def test_a_valid_order_reaches_the_handler(start):
    reply = start().request("POST", "/orders", body=json.dumps({"item": "tea", "quantity": 2}))

    assert reply.status == 201
    assert reply.json() == {"item": "tea", "total": 6}


def test_a_limit_of_the_document_is_checked(start):
    reply = start().request("POST", "/orders", body=json.dumps({"item": "tea", "quantity": 0}))

    assert reply.status == 422
    problem = reply.json()
    assert problem["title"] == "Request Validation Failed"
    assert [(error["loc"], error["type"]) for error in problem["errors"]] == [
        (["body", "quantity"], "greater_than_equal")
    ]


def test_malformed_json_is_a_bad_request(start):
    reply = start().request("POST", "/orders", body='{"item":')

    assert reply.status == 400
    assert reply.json()["detail"] == "Invalid JSON in request body"
