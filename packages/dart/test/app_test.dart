import 'dart:io';

import 'package:spikard/spikard.dart';
import 'package:test/test.dart';

/// These tests load the native library. Set `FRB_DART_LOAD_EXTERNAL_LIBRARY_NATIVE_LIB_DIR` to the
/// directory that `cargo build --release --manifest-path rust/Cargo.toml` writes it to.
void main() {
  group('Response', () {
    test('json encodes the value and sets the content type', () {
      final response = Response.json({'id': 7}, statusCode: 201);
      expect(response.statusCode, 201);
      expect(response.body, '{"id":7}');
      expect(response.headers, {'content-type': 'application/json'});
    });

    test('json keeps a content type of the caller', () {
      final response = Response.json(
        null,
        headers: {'Content-Type': 'application/problem+json'},
      );
      expect(response.body, 'null');
      expect(response.headers, {'Content-Type': 'application/problem+json'});
    });
  });

  test('Request finds a header in any letter case', () {
    const request = Request(
      method: 'GET',
      path: '/',
      headers: {'x-token': 'abc'},
    );
    expect(request.header('X-Token'), 'abc');
    expect(request.header('X-Other'), isNull);
  });

  test('a port out of range throws a ConfigurationException', () {
    expect(App.create(port: 70000), throwsA(isA<ConfigurationException>()));
  });

  test('an app registers a route for every method', () async {
    final app = await App.create();
    Response handler(Request _) => const Response();
    for (final register in [
      app.get,
      app.post,
      app.put,
      app.patch,
      app.delete,
      app.head,
      app.options,
      app.connect,
      app.trace,
    ]) {
      register('/items/{id}', handler);
    }
  });

  test('a rejected route throws a RouteRegistrationException', () async {
    final app = await App.create();
    final builder = await RouteBuilder.newInstance(
      method: Method.post,
      path: '/items',
    );
    final invalid = await builder.requestSchemaJson(
      schema: '{"type":"no-such-type"}',
    );
    expect(
      () => app.route(invalid, (_) => const Response()),
      throwsA(isA<RouteRegistrationException>()),
    );
    app.post('/items', (_) => const Response());
  });

  test('a port in use throws a ServerException', () async {
    final socket = await ServerSocket.bind('127.0.0.1', 0);
    addTearDown(socket.close);
    final app = await App.create(port: socket.port);
    await expectLater(app.run(), throwsA(isA<ServerException>()));
  });
}
