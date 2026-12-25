```python
from msgspec import Struct

from spikard import App, Body

app = App()


class User(Struct):
    id: int
    name: str


@app.get("/users/{id:int}")
async def get_user(id: int) -> User:
    return User(id=id, name="Alice")


@app.post("/users")
async def create_user(user: Body[User]) -> User:
    return user


if __name__ == "__main__":
    app.run()  # listens on 127.0.0.1:8000
```
