def test_greets_the_name_in_the_path(start):
    reply = start().request("GET", "/hello/Ada")

    assert reply.status == 200
    assert reply.json() == {"message": "Hello, Ada!"}


def test_an_unknown_path_is_not_found(start):
    reply = start().request("GET", "/goodbye")

    assert reply.status == 404
    assert "Hello" not in reply.text
