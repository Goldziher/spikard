```ruby
Spikard::TestClient.from_app(app) do |client|
  response = client.post('/sum', json: { numbers: [4, 5] })

  expect(response.status).to(eq(200))
  expect(response.json).to(eq({ 'sum' => 9 }))
end
```
