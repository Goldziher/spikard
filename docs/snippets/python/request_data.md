```python
from msgspec import Struct

from spikard import App, Body

app = App()


class Order(Struct):
    item: str
    quantity: int


@app.post("/orders/{order_id:int}")
async def create_order(order_id: int, order: Body[Order], verbose: bool = False) -> dict:
    # Path, body and query values arrive as typed arguments.
    return {"id": order_id, "item": order.item, "quantity": order.quantity, "verbose": verbose}
```
