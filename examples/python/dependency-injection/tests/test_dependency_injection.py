def test_injects_the_value_and_a_token_for_each_request(start):
    server = start()

    first = server.request("GET", "/stats")
    second = server.request("GET", "/stats")

    assert first.status == 200
    assert first.json()["app"] == "orders"
    assert first.json()["token"] != second.json()["token"]
