```python
from msgspec import Struct

from spikard import App, Body

app = App()


class Payment(Struct):
    id: str
    amount: float


@app.post("/payments")
async def create_payment(payment: Body[Payment]) -> Payment:
    # An invalid body gets a 422 response and never reaches this handler.
    return payment
```
