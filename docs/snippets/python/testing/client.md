```python
with TestClient.from_app(app) as client:
    response = client.post("/sum", json={"numbers": [4, 5]})

    assert response.status_code == 200
    assert response.json() == {"sum": 9}
```
