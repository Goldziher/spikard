import XCTest

#if canImport(FoundationNetworking)
  import FoundationNetworking
#endif

@testable import Spikard

final class SpikardTests: XCTestCase {
  /// Round-trips the generated `BackgroundJobMetadata` DTO through `JSONEncoder`/`JSONDecoder`,
  /// so a broken `Codable` conformance or a field that silently stops encoding fails
  /// `swift test` immediately instead of shipping green with a suite that asserts
  /// nothing about the generated API. Create-only scaffold seed. ~keep
  func testBackgroundJobMetadataRoundTripsThroughJSON() throws {
    let original = BackgroundJobMetadata(name: "alef-scaffold", requestId: "alef-scaffold")
    let data = try JSONEncoder().encode(original)
    let decoded = try JSONDecoder().decode(BackgroundJobMetadata.self, from: data)
    XCTAssertEqual(decoded, original)
  }

  /// `run()` returns only when the process gets a signal, so the server stays up until the tests end.
  /// The port differs from the default one, so an ignored configuration fails the test.
  func testTheServerAnswersOnTheConfiguredPort() throws {
    let port: UInt16 = 18_473
    let app = App()
    try app.config(host: "127.0.0.1", port: port)
    try app.get(
      { _ in #"{"content":{"message":"hi"},"status_code":201,"headers":{"x-test":"yes"}}"# },
      path: "/hello")
    try app.get({ _ in "not a reply" }, path: "/broken")

    nonisolated(unsafe) let server = app
    Thread.detachNewThread {
      do {
        try server.run()
      } catch {
        fatalError("the server stopped: \(error)")
      }
    }

    let (response, body) = try get("http://127.0.0.1:\(port)/hello")
    XCTAssertEqual(response.statusCode, 201)
    XCTAssertEqual(response.value(forHTTPHeaderField: "x-test"), "yes")
    XCTAssertEqual(body, #"{"message":"hi"}"#)

    XCTAssertEqual(try get("http://127.0.0.1:\(port)/broken").0.statusCode, 500)
  }

  private final class Outcome: @unchecked Sendable {
    var response: HTTPURLResponse?
    var body = ""
  }

  /// Requests `address` until the server accepts the connection, for at most ten seconds.
  private func get(_ address: String) throws -> (HTTPURLResponse, String) {
    let url = try XCTUnwrap(URL(string: address))
    for _ in 0..<100 {
      let outcome = Outcome()
      let done = DispatchSemaphore(value: 0)
      let session = URLSession(configuration: .ephemeral)
      session.dataTask(with: url) { data, response, _ in
        outcome.response = response as? HTTPURLResponse
        outcome.body = String(decoding: data ?? Data(), as: UTF8.self)
        done.signal()
      }.resume()
      done.wait()
      session.finishTasksAndInvalidate()
      if let response = outcome.response {
        return (response, outcome.body)
      }
      Thread.sleep(forTimeInterval: 0.1)
    }
    throw URLError(.cannotConnectToHost)
  }
}
