/// A Gizlet button, in device-input's order: its index is its bit in
/// [GizletInputState.buttons]. Face buttons are named by position, A right,
/// B bottom, X top, Y left.
enum GizletButton {
  up,
  down,
  left,
  right,
  a,
  b,
  x,
  y,
  l1,
  r1,
  l2,
  r2,
  select,
  start,
  l3,
  r3;

  /// The button's bit in a state's `buttons` and `presses`.
  int get bit => 1 << index;

  /// The button's name in device-input's configuration, such as `select`.
  String get id => name;
}
