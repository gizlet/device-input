import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:ui' show Offset;

import 'package:web/web.dart' as web;

import 'feedback.dart' show GizletInputCapabilities;
import 'state.dart';

/// gizlet-input's game side, which the page creates with `guest()` and keeps
/// at `globalThis.gizletInput`.
extension type _Guest(JSObject _) implements JSObject {
  external _Poll poll();
  external bool active();
}

extension type _Poll(JSObject _) implements JSObject {
  external int get bits;
  external int get pressBits;
  external JSArray<JSNumber> get sticks;
  external JSArray<JSNumber> get raw;
  external JSArray<JSNumber> get triggers;
}

@JS('globalThis.gizletInput')
external _Guest? get _guest;

/// The page's states, polled once a frame. Null when the page has not loaded
/// gizlet-input: it must, before the app starts.
Stream<GizletInputState>? source() {
  if (_guest == null) return null;
  late StreamController<GizletInputState> out;
  var frame = 0;
  void tick(JSNumber _) {
    final guest = _guest;
    if (guest != null) {
      final p = guest.poll();
      List<double> list(JSArray<JSNumber> a) => a.toDart.map((n) => n.toDartDouble).toList();
      final s = list(p.sticks), r = list(p.raw), t = list(p.triggers);
      out.add(GizletInputState(
        buttons: p.bits,
        presses: p.pressBits,
        left: Offset(s[0], s[1]),
        right: Offset(s[2], s[3]),
        leftRaw: Offset(r[0], r[1]),
        rightRaw: Offset(r[2], r[3]),
        l2: t[0],
        r2: t[1],
        active: guest.active(),
      ));
    }
    frame = web.window.requestAnimationFrame(tick.toJS);
  }

  out = StreamController<GizletInputState>.broadcast(
    onListen: () => frame = web.window.requestAnimationFrame(tick.toJS),
    onCancel: () => web.window.cancelAnimationFrame(frame),
  );
  return out.stream;
}

extension type _WebCaps(JSObject _) implements JSObject {
  external bool? get rumble;
}

bool _hasFn(JSObject obj, String name) => obj[name].typeofEquals('function');

GizletInputCapabilities? capabilities() {
  final guest = _guest;
  if (guest == null || !_hasFn(guest, 'capabilities')) return GizletInputCapabilities.none;
  final raw = guest.callMethod('capabilities'.toJS);
  if (raw is! JSObject) return GizletInputCapabilities.none;
  final hasRumble = (raw as _WebCaps).rumble == true;
  return GizletInputCapabilities(
    rumble: hasRumble,
    rumbleDevices: hasRumble ? 1 : 0,
    leds: const [],
  );
}

bool rumble(double strong, double weak, int durationMs) {
  final guest = _guest;
  if (guest != null && _hasFn(guest, 'rumble')) {
    guest.callMethod('rumble'.toJS, strong.toJS, weak.toJS, durationMs.toJS);
  }
  return true;
}

bool stopRumble() {
  final guest = _guest;
  if (guest != null && _hasFn(guest, 'stopRumble')) {
    guest.callMethod('stopRumble'.toJS);
  }
  return true;
}

bool setLed(int r, int g, int b) {
  final guest = _guest;
  if (guest != null && _hasFn(guest, 'setLed')) {
    guest.callMethod('setLed'.toJS, r.toJS, g.toJS, b.toJS);
  }
  return true;
}

bool setLedZone(int zone, int r, int g, int b) {
  final guest = _guest;
  if (guest != null && _hasFn(guest, 'setLedZone')) {
    guest.callMethod('setLedZone'.toJS, zone.toJS, r.toJS, g.toJS, b.toJS);
  }
  return true;
}

bool clearLeds() {
  final guest = _guest;
  if (guest != null && _hasFn(guest, 'clearLeds')) {
    guest.callMethod('clearLeds'.toJS);
  }
  return true;
}
