import RustBridge
import Spikard
import XCTest

// Both modules declare `App`, so this file qualifies the names. ~keep
final class RegistrationTests: XCTestCase {
  func testARejectedRouteThrows() throws {
    let app = Spikard.App()
    let builder = RustBridge.routeBuilderRequestSchemaJson(
      RustBridge.routeBuilderNew(try RustBridge.methodFromJson("\"Post\""), "/items"),
      #"{"type":"no-such-type"}"#
    )
    XCTAssertThrowsError(try app.route({ _ in "" }, builder: builder)) { error in
      guard case Spikard.ServiceError.registrationFailed = error else {
        return XCTFail("expected registrationFailed, got \(error)")
      }
    }
    XCTAssertNoThrow(try app.post({ _ in "" }, path: "/items"))
  }
}
