import 'dart:ui' show Offset;

import 'button.dart';

/// One state of the controls, as device-input's readers send it: the same
/// fields as the web module's `{buttons, presses, sticks, raw, triggers,
/// active}` messages.
class GizletInputState {
  const GizletInputState({
    this.buttons = 0,
    this.presses = 0,
    this.left = Offset.zero,
    this.right = Offset.zero,
    this.leftRaw = Offset.zero,
    this.rightRaw = Offset.zero,
    this.l2 = 0,
    this.r2 = 0,
    this.active = true,
  });

  static const GizletInputState idle = GizletInputState();

  /// The Gizlet buttons held, bit `n` for [GizletButton.values]`[n]`.
  final int buttons;

  /// The buttons pressed since the previous state, including ones released
  /// again before it, so a quick tap is not lost.
  final int presses;

  /// The sticks past their dead zones, x and y in -1..1, right and down positive.
  final Offset left;
  final Offset right;

  /// The sticks as reported, before the dead zone.
  final Offset leftRaw;
  final Offset rightRaw;

  /// How far L2 and R2 are pulled, 0..1.
  final double l2;
  final double r2;

  /// Whether the app is in front. Inside the gizlet.io player the game never
  /// has the focus itself: pause on this.
  final bool active;

  bool down(GizletButton button) => buttons & button.bit != 0;

  bool pressed(GizletButton button) => presses & button.bit != 0;

  /// The state from a channel or player message; missing fields are idle.
  factory GizletInputState.fromMessage(Object? message) {
    if (message is! Map) return idle;
    double number(Object? v) => v is num && v.isFinite ? v.toDouble() : 0;
    List<double> numbers(Object? v, int n) =>
        List.generate(n, (i) => v is List && i < v.length ? number(v[i]) : 0);
    final sticks = numbers(message['sticks'], 4);
    final raw = numbers(message['raw'], 4);
    final triggers = numbers(message['triggers'], 2);
    int bits(Object? v) => v is num ? v.toInt() & 0xffff : 0;
    return GizletInputState(
      buttons: bits(message['buttons']),
      presses: bits(message['presses']),
      left: Offset(sticks[0], sticks[1]),
      right: Offset(sticks[2], sticks[3]),
      leftRaw: Offset(raw[0], raw[1]),
      rightRaw: Offset(raw[2], raw[3]),
      l2: triggers[0].clamp(0, 1),
      r2: triggers[1].clamp(0, 1),
      active: message['active'] != false,
    );
  }

  @override
  String toString() =>
      'GizletInputState(buttons: 0x${buttons.toRadixString(16)}, presses: 0x${presses.toRadixString(16)}, left: $left, right: $right, l2: $l2, r2: $r2, active: $active)';
}
