import 'dart:io';

import 'package:test/test.dart';

const _library = 'lib/spikard.dart';

final _export = RegExp(
  r"^export\s+'([^']+)'((?:\s+(?:show|hide)\s+[\w\s,]+)*);",
  multiLine: true,
);
final _combinator = RegExp(
  r'(show|hide)\s+((?!show\b|hide\b)[\w\s,]+?)(?=\s+(?:show|hide)\s|$)',
);
final _type = RegExp(
  r'^(?:(?:abstract|base|final|interface|sealed)\s+)*'
  r'(?:mixin class|class|mixin|enum|extension type|extension)\s+(\w+)',
);
final _callable = RegExp(
  r'\b([A-Za-z]\w*)(?:<[^()]*>)?\(|\b(?:get|set)\s+([A-Za-z]\w*)',
);

/// The public methods, getters, setters and functions that formatted Dart [source] declares, as
/// `Type.member` or `function`.
List<String> _declarations(String source, bool Function(String) isExported) {
  final names = <String>[];
  String? type;
  for (final line in source.split('\n')) {
    final isMember = line.startsWith(RegExp(r'  \S'));
    if (!isMember && !line.startsWith(RegExp('[A-Za-z]'))) {
      continue;
    }
    if (!isMember) {
      type = _type.firstMatch(line)?.group(1);
      if (type != null) {
        continue;
      }
    }
    final signature = line.split('=>').first;
    if (signature.trimLeft().startsWith('//')) {
      continue;
    }
    for (final match in _callable.allMatches(signature)) {
      final name = match.group(1) ?? match.group(2)!;
      if (isExported(isMember ? type ?? name : name)) {
        names.add(isMember && type != null ? '$type.$name' : name);
      }
    }
  }
  return names;
}

bool Function(String) _filter(String combinators) {
  final shown = <Set<String>>[];
  final hidden = <String>{};
  for (final match in _combinator.allMatches(combinators.trim())) {
    final names = match.group(2)!.split(',').map((name) => name.trim()).toSet();
    match.group(1) == 'show' ? shown.add(names) : hidden.addAll(names);
  }
  return (name) =>
      !hidden.contains(name) && shown.every((names) => names.contains(name));
}

/// The declarations of the library at [path] and of every library that it exports.
List<String> _publicApi(
  Uri path,
  List<String> files, [
    bool Function(String)? isExported,
]) {
  final visible = isExported ?? (_) => true;
  final source = File.fromUri(path).readAsStringSync();
  files.add(path.pathSegments.last);
  return [
    ..._declarations(source, visible),
    for (final match in _export.allMatches(source))
      ..._publicApi(path.resolve(match.group(1)!), files, (name) {
        return visible(name) && _filter(match.group(2)!)(name);
      }),
  ];
}

void main() {
  test('the scan finds a method that ends in an underscore', () {
    const source = '''
abstract class RouteBuilder implements RustOpaqueInterface {
  Future<RouteBuilder> bodyLimit({required BigInt maxBytes});

  /// Calls hidden_().
  Future<RouteBuilder> sync_();
}

class Hidden {
  void skipped_() {}
}

Future<void> load_() => other_();
''';
    expect(_declarations(source, _filter(' hide Hidden')), [
      'RouteBuilder.bodyLimit',
      'RouteBuilder.sync_',
      'load_',
    ]);
    expect(_declarations(source, _filter(' show Hidden')), ['Hidden.skipped_']);
  });

  test('no public method name ends in an underscore', () {
    final files = <String>[];
    final names = _publicApi(Directory.current.uri.resolve(_library), files);
    expect(files, containsAll(['app.dart', 'lib.dart', 'frb_generated.dart']));
    expect(
      names,
      containsAll([
        'App.get',
        'RouteBuilder.requestSchemaJson',
        'RustLib.init',
      ]),
    );
    expect(names.where((name) => name.endsWith('_')), isEmpty);
  });
}
