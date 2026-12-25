import Foundation
import Spikard

/// The reply of a handler: `content` is the body, and `status_code` and `headers` go with it.
struct Reply: Encodable {
  let content: [String: String]
  let statusCode: Int
  let headers: [String: String]

  enum CodingKeys: String, CodingKey {
    case content, headers
    case statusCode = "status_code"
  }
}

/// A handler gets the request as JSON and returns its reply as JSON. A reply that is not valid
/// answers the request with status 500.
func hello(_ request: String) -> String {
  let reply = Reply(
    content: ["message": "Hello, World!"],
    statusCode: 200,
    headers: ["content-type": "application/json"]
  )
  guard let data = try? JSONEncoder().encode(reply) else { return "" }
  return String(decoding: data, as: UTF8.self)
}

let app = App()
try app.config(host: "127.0.0.1", port: 8000)
try app.get(hello, path: "/hello")
print("Listening on http://127.0.0.1:8000/hello")
try app.run()
