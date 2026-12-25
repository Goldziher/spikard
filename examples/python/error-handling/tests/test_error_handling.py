def test_a_known_order_is_returned(start):
    reply = start().request("GET", "/orders/1")

    assert reply.status == 200
    assert reply.json() == {"status": "open"}


def test_an_unknown_order_is_a_not_found_problem(start):
    reply = start().request("GET", "/orders/9")

    assert reply.status == 404
    assert reply.headers["content-type"] == "application/problem+json"
    assert reply.json() == {
        "type": "https://example.com/problems/no-order",
        "title": "Order Not Found",
        "status": 404,
        "detail": "There is no such order",
    }


def test_cancelling_a_shipped_order_is_a_conflict(start):
    server = start()

    conflict = server.request("DELETE", "/orders/2")
    assert conflict.status == 409
    assert conflict.json() == {
        "type": "https://example.com/problems/order-shipped",
        "title": "Order Already Shipped",
        "status": 409,
        "detail": "A shipped order cannot be cancelled",
    }

    cancelled = server.request("DELETE", "/orders/1")
    assert cancelled.status == 200
    assert cancelled.json() == {"status": "cancelled"}
