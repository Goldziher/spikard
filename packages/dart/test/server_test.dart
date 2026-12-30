import 'dart:convert';
import 'dart:io';

import 'package:spikard/spikard.dart';
import 'package:test/test.dart';

final _client = HttpClient();
final _errors = <Object>[];
late App _app;
late int _port;

Future<(HttpClientResponse, String)> _send(
  String method,
  String target, {
    Object? json,
}) async {
  final request = await _client.openUrl(
    method,
    Uri.parse('http://127.0.0.1:$_port$target'),
  );
  if (json != null) {
    request.headers.contentType = ContentType.json;
    request.write(jsonEncode(json));
  }
  final response = await request.close();
  return (response, await utf8.decodeStream(response));
}

Future<void> _waitForServer() async {
  for (var attempt = 0; attempt < 100; attempt++) {
    try {
      final socket = await Socket.connect('127.0.0.1', _port);
      socket.destroy();
      return;
    } on SocketException {
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
  }
  fail('The server did not accept a connection on port $_port');
}

void _addRoutes() {
  _app.post(
    '/items/{id}',
    (request) => Response.json(
      {
        'method': request.method,
        'path': request.path,
        'id': request.pathParams['id'],
        'tags': request.queryParams['tag'],
        'body': request.body,
      },
      statusCode: 201,
      headers: {'x-kind': 'item'},
    ),
  );
  _app.get('/throws', (_) => throw const FormatException('a secret'));
  _app.get('/status', (_) => const Response(statusCode: 42));
  _app.get('/header', (_) => const Response(headers: {'x-a': 'b\r\nx-c: d'}));
}

void main() {
  setUpAll(() async {
    final socket = await ServerSocket.bind('127.0.0.1', 0);
    _port = socket.port;
    await socket.close();

    _app = await App.create(
      port: _port,
      onError: (error, _) => _errors.add(error),
    );

    _addRoutes();
    // The server runs until the process ends, so nothing awaits it.
    _app.run().ignore();
    await _waitForServer();
  });

  tearDownAll(() => _client.close(force: true));
  setUp(_errors.clear);

  test('gives the request to the handler and sends its response', () async {
    final (response, body) = await _send(
      'POST',
      '/items/42?tag=a&tag=b',
      json: {'name': 'pen'},
    );
    expect(response.statusCode, 201);
    expect(response.headers.value('x-kind'), 'item');
    expect(response.headers.contentType?.mimeType, 'application/json');
    expect(jsonDecode(body), {
      'method': 'POST',
      'path': '/items/42',
      'id': '42',
      'tags': ['a', 'b'],
      'body': {'name': 'pen'},
    });
  });

  test('answers 500 without the text of an error in the handler', () async {
    final (response, body) = await _send('GET', '/throws');
    expect(response.statusCode, 500);
    expect(response.headers.contentType?.mimeType, 'application/problem+json');
    expect(body, isNot(contains('secret')));
    expect(_errors.single, isA<FormatException>());
  });

  test('refuses a response that is not valid', () async {
    expect((await _send('GET', '/status')).$1.statusCode, 500);
    expect(_errors.removeLast(), isA<RangeError>());
    expect((await _send('GET', '/header')).$1.statusCode, 500);
    expect(_errors.single, isA<ArgumentError>());
  });

  test('refuses a registration', () {
    expect(() => _app.get('/late', (_) => const Response()), throwsStateError);
  });
}
