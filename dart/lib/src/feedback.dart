import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'web_source_stub.dart' if (dart.library.js_interop) 'web_source.dart' as web;

/// Position of a gamepad or handheld LED zone.
enum GizletLedPosition {
  all,
  left,
  right,
  center;

  /// Converts a raw numeric or string position from a runner message.
  static GizletLedPosition fromValue(Object? value) {
    if (value is num) {
      final index = value.toInt();
      if (index >= 0 && index < values.length) return values[index];
      return all;
    }
    if (value is String) {
      for (final pos in values) {
        if (pos.name == value) return pos;
      }
    }
    return all;
  }
}

/// One addressable LED zone reported by the platform runner.
class GizletLedZone {
  const GizletLedZone({
    required this.position,
    required this.rgb,
    required this.maxLevels,
    required this.writable,
  });

  final GizletLedPosition position;
  final bool rgb;
  final int maxLevels;
  final bool writable;

  factory GizletLedZone.fromMessage(Object? message) {
    if (message is! Map) {
      return const GizletLedZone(
        position: GizletLedPosition.all,
        rgb: false,
        maxLevels: 1,
        writable: false,
      );
    }
    final rawLevels = message['maxLevels'] ?? message['max_levels'];
    final levels = rawLevels is num && rawLevels.isFinite ? rawLevels.toInt().clamp(1, 65535) : 1;
    return GizletLedZone(
      position: GizletLedPosition.fromValue(message['position']),
      rgb: message['rgb'] == true,
      maxLevels: levels,
      writable: message['writable'] == true,
    );
  }

  @override
  bool operator ==(Object other) =>
      other is GizletLedZone &&
      other.position == position &&
      other.rgb == rgb &&
      other.maxLevels == maxLevels &&
      other.writable == writable;

  @override
  int get hashCode => Object.hash(position, rgb, maxLevels, writable);

  @override
  String toString() =>
      'GizletLedZone(position: $position, rgb: $rgb, maxLevels: $maxLevels, writable: $writable)';
}

/// Rumble and gamepad LED capabilities currently available.
class GizletInputCapabilities {
  const GizletInputCapabilities({
    this.rumble = false,
    this.rumbleDevices = 0,
    this.leds = const [],
  });

  static const GizletInputCapabilities none = GizletInputCapabilities();

  final bool rumble;
  final int rumbleDevices;
  final List<GizletLedZone> leds;

  int get ledCount => leds.length;

  factory GizletInputCapabilities.fromMessage(Object? message) {
    if (message is! Map) return none;
    final rawDevices = message['rumbleDevices'] ?? message['rumble_devices'];
    final devices = rawDevices is num && rawDevices.isFinite ? rawDevices.toInt().clamp(0, 255) : 0;
    final rawLeds = message['leds'];
    final leds = rawLeds is List
        ? List<GizletLedZone>.unmodifiable(rawLeds.map(GizletLedZone.fromMessage))
        : const <GizletLedZone>[];
    return GizletInputCapabilities(
      rumble: message['rumble'] == true,
      rumbleDevices: devices,
      leds: leds,
    );
  }

  @override
  bool operator ==(Object other) =>
      other is GizletInputCapabilities &&
      other.rumble == rumble &&
      other.rumbleDevices == rumbleDevices &&
      listEquals(other.leds, leds);

  @override
  int get hashCode => Object.hash(rumble, rumbleDevices, Object.hashAll(leds));

  @override
  String toString() =>
      'GizletInputCapabilities(rumble: $rumble, rumbleDevices: $rumbleDevices, leds: $leds)';
}

/// Controller rumble and gamepad RGB LED feedback.
///
/// In a browser, calls forward to `gizlet-input`'s `guest()` (LEDs are safe
/// no-ops). On native runners, calls invoke the `gizlet/feedback` method
/// channel and degrade gracefully when the platform runner has no handler.
class GizletFeedback {
  GizletFeedback._();

  static const MethodChannel channel = MethodChannel('gizlet/feedback');

  static double _clampUnit(double value) => value.isFinite ? value.clamp(0.0, 1.0).toDouble() : 0.0;

  static Future<T?> _invoke<T>(String method, [Object? arguments]) async {
    try {
      return await channel.invokeMethod<T>(method, arguments);
    } on MissingPluginException {
      return null;
    }
  }

  /// Queries available rumble and gamepad LED capabilities.
  static Future<GizletInputCapabilities> capabilities() async {
    final webCaps = web.capabilities();
    if (webCaps != null) return webCaps;
    final result = await _invoke<Object?>('capabilities');
    return GizletInputCapabilities.fromMessage(result);
  }

  /// Triggers a dual-motor rumble effect (`strong` and `weak` clamped to
  /// `0.0..1.0`) for `durationMs` milliseconds. Stops rumble when
  /// `durationMs <= 0` or both magnitudes are `<= 0`.
  static Future<void> rumble({double strong = 1.0, double weak = 1.0, int durationMs = 200}) async {
    final s = _clampUnit(strong);
    final w = _clampUnit(weak);
    if (durationMs <= 0 || (s <= 0.0 && w <= 0.0)) {
      await stopRumble();
      return;
    }
    if (web.rumble(s, w, durationMs)) return;
    await _invoke<void>('rumble', <String, Object>{
      'strong': s,
      'weak': w,
      'durationMs': durationMs,
    });
  }

  /// Stops any active rumble effect.
  static Future<void> stopRumble() async {
    if (web.stopRumble()) return;
    await _invoke<void>('stopRumble');
  }

  /// Sets every writable gamepad LED zone to `(r, g, b)` (clamped `0..255`).
  static Future<void> setLed({required int r, required int g, required int b}) async {
    final rc = r.clamp(0, 255);
    final gc = g.clamp(0, 255);
    final bc = b.clamp(0, 255);
    if (web.setLed(rc, gc, bc)) return;
    await _invoke<void>('setLed', <String, Object>{'r': rc, 'g': gc, 'b': bc});
  }

  /// Sets one gamepad LED `zone` to `(r, g, b)` (clamped `0..255`).
  static Future<void> setLedZone({required int zone, required int r, required int g, required int b}) async {
    if (zone < 0) return;
    final rc = r.clamp(0, 255);
    final gc = g.clamp(0, 255);
    final bc = b.clamp(0, 255);
    if (web.setLedZone(zone, rc, gc, bc)) return;
    await _invoke<void>('setLedZone', <String, Object>{
      'zone': zone,
      'r': rc,
      'g': gc,
      'b': bc,
    });
  }

  /// Turns off all writable gamepad LED zones.
  static Future<void> clearLeds() async {
    if (web.clearLeds()) return;
    await _invoke<void>('clearLeds');
  }
}
