```dart
import 'package:spikard/spikard.dart';

Future<void> main() async {
  final app = await App.create(port: 8000);

  app.get('/hello', (request) => Response.json({'message': 'Hello, World!'}));

  await app.run();
  RustLib.dispose();
}
```
