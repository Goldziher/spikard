```python
from spikard import App

app = App()


@app.get("/orders/{order_id:int}")
async def get_order(order_id: int, details: bool = False) -> dict:
    # `order_id` comes from the path; every other plain parameter is a query parameter.
    return {"id": order_id, "details": details}
```
