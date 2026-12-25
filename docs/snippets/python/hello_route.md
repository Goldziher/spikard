```python
from msgspec import Struct

from spikard import App

app = App()


class User(Struct):
    id: int
    name: str


@app.get("/users/{id:int}")
async def get_user(id: int) -> User:
    return User(id=id, name="Alice")


if __name__ == "__main__":
    app.run()  # listens on 127.0.0.1:8000
```
