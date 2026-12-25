```python
from spikard import App

app = App()


@app.get("/health")
async def health() -> dict:
    return {"status": "ok"}


@app.delete("/users/{id:int}")
async def delete_user(id: int) -> dict:
    return {"deleted": id}
```
