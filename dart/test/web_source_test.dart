@TestOn('browser')
library;

import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:flutter_test/flutter_test.dart';
import 'package:gizlet_device_input/gizlet_device_input.dart';
import 'package:gizlet_device_input/src/web_source.dart' as web;

void main() {
  test('in a browser, missing gizlet-input degrades GizletFeedback safely', () async {
    expect(web.source(), isNull, reason: 'no gizlet-input on the page yet');
    expect(await GizletFeedback.capabilities(), GizletInputCapabilities.none);
    await GizletFeedback.rumble();
    await GizletFeedback.stopRumble();
    await GizletFeedback.setLed(r: 255, g: 0, b: 0);
    await GizletFeedback.setLedZone(zone: 0, r: 0, g: 255, b: 0);
    await GizletFeedback.clearLeds();
  });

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
    // Older guest() without feedback methods degrades safely.
    expect(await GizletFeedback.capabilities(), GizletInputCapabilities.none);
    await GizletFeedback.rumble();
    await GizletFeedback.stopRumble();
    await GizletFeedback.setLed(r: 255, g: 0, b: 0);
    await GizletFeedback.clearLeds();
    globalContext.delete('gizletInput'.toJS);
  });

  test('in a browser, GizletFeedback forwards capabilities and rumble to guest()', () async {
    final calls = <String>[];
    final guest = JSObject();
    guest['capabilities'] = (() => JSObject()..['rumble'] = true.toJS..['ledCount'] = 0.toJS).toJS;
    guest['rumble'] = ((JSNumber strong, JSNumber weak, JSNumber durationMs) {
      calls.add('rumble:${strong.toDartDouble},${weak.toDartDouble},${durationMs.toDartInt}');
    }).toJS;
    guest['stopRumble'] = (() {
      calls.add('stopRumble');
    }).toJS;
    globalContext['gizletInput'] = guest;

    final caps = await GizletFeedback.capabilities();
    expect(caps.rumble, isTrue);
    expect(caps.rumbleDevices, 1);
    expect(caps.ledCount, 0);

    await GizletFeedback.rumble(strong: 0.75, weak: 0.25, durationMs: 250);
    await GizletFeedback.stopRumble();
    await GizletFeedback.setLed(r: 255, g: 0, b: 0);
    await GizletFeedback.setLedZone(zone: 0, r: 0, g: 255, b: 0);
    await GizletFeedback.clearLeds();
    expect(calls, ['rumble:0.75,0.25,250', 'stopRumble']);
    globalContext.delete('gizletInput'.toJS);
  });
}
