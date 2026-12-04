@TestOn('browser')
library;

import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:flutter_test/flutter_test.dart';
import 'package:gizlet_device_input/gizlet_device_input.dart';
import 'package:gizlet_device_input/src/web_source.dart' as web;

void main() {
  test('in a browser, the states come from the page\'s gizlet-input', () async {
    expect(web.source(), isNull, reason: 'no gizlet-input on the page yet');
    // A stand-in for guest(): the player holds A, has pulled L2 half-way and is in the background.
    final guest = JSObject();
    final poll = JSObject()
      ..['bits'] = GizletButton.a.bit.toJS
      ..['pressBits'] = GizletButton.a.bit.toJS
      ..['sticks'] = [0.5.toJS, 0.toJS, 0.toJS, (-1).toJS].toJS
      ..['raw'] = [0.6.toJS, 0.toJS, 0.toJS, (-1).toJS].toJS
      ..['triggers'] = [0.5.toJS, 0.toJS].toJS;
    guest['poll'] = (() => poll).toJS;
    guest['active'] = (() => false).toJS;
    globalContext['gizletInput'] = guest;
    final state = await web.source()!.first;
    expect(state.down(GizletButton.a), isTrue);
    expect(state.pressed(GizletButton.a), isTrue);
    expect(state.left.dx, 0.5);
    expect(state.right.dy, -1);
    expect(state.l2, 0.5);
    expect(state.active, isFalse);
    globalContext.delete('gizletInput'.toJS);
  });
}
