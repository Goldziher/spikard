```python
from spikard import App, RateLimitConfig

app = App()


@app.get(
    "/reports",
    middleware={
        "request_id": True,
        "request_timeout": 5,
        "rate_limit": RateLimitConfig(per_second=10, burst=20),
    },
)
async def reports() -> dict:
    return {"status": "ok"}
```
