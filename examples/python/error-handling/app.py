"""Failures answered as RFC 9457 problem details."""

# region: app
import json
import os

from spikard import App, Response, ServerConfig

ORDERS = {"1": "open", "2": "shipped"}

app = App(ServerConfig(port=int(os.environ.get("PORT", "8000"))))


def problem(status: int, type_uri: str, title: str, detail: str) -> Response:
    """Build a problem details response."""
    return Response(
        content=json.dumps({"type": type_uri, "title": title, "status": status, "detail": detail}),
        status_code=status,
        headers={"content-type": "application/problem+json"},
    )


def not_found() -> Response:
    """Build the response for an order that does not exist."""
    return problem(404, "https://example.com/problems/no-order", "Order Not Found", "There is no such order")


@app.get("/orders/{order_id}")
async def get_order(order_id: str) -> object:
    """Return the status of an order."""
    status = ORDERS.get(order_id)
    if status is None:
        return not_found()
    return {"status": status}


@app.delete("/orders/{order_id}")
async def cancel_order(order_id: str) -> object:
    """Cancel an order, unless it has been shipped."""
    status = ORDERS.get(order_id)
    if status is None:
        return not_found()
    if status == "shipped":
        return problem(
            409,
            "https://example.com/problems/order-shipped",
            "Order Already Shipped",
            "A shipped order cannot be cancelled",
        )
    return {"status": "cancelled"}


if __name__ == "__main__":
    app.run()
# endregion
