```python
from spikard import App, Response

app = App()


@app.get("/health")
async def health() -> dict:
    return {"status": "ok"}  # a plain value is a 200 JSON response


@app.post("/jobs")
async def create_job() -> Response:
    return Response(content="queued", status_code=202, headers={"location": "/jobs/1"})
```
