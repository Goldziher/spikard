```python
import uuid

from spikard import App

app = App()
app.provide("app_name", "orders")
app.provide("request_token", lambda: uuid.uuid4().hex, scope="request")


@app.get("/stats")
def stats(app_name: str, request_token: str) -> dict:
    return {"app": app_name, "token": request_token}


app.run()
```
