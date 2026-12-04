import 'dart:async';

import 'package:flutter/widgets.dart';

import 'button.dart';
import 'input.dart';
import 'state.dart';

/// A Gizlet button was pressed. Handle it with [Actions], like any intent.
class GizletButtonIntent extends Intent {
  const GizletButtonIntent(this.button);

  final GizletButton button;
}

/// Turns Gizlet button presses into intents for the focused widget, and
/// directions into focus moves, so a Flutter UI works with Gizlet's controls
/// the way it works with a keyboard:
///
/// - Each press becomes a [GizletButtonIntent] invoked at the primary focus.
/// - Unhandled, the D-pad moves the focus ([DirectionalFocusIntent]) and A
///   activates the focused widget ([ActivateIntent]). Held directions repeat.
///
/// Put it above the app's widgets, under a [Shortcuts]/[Actions] pair if the
/// app has its own.
class GizletInputScope extends StatefulWidget {
  const GizletInputScope({super.key, required this.child, this.input, this.onState});

  final Widget child;

  /// Where the states come from: [GizletInput.instance] by default.
  final GizletInput? input;

  /// Every state, for apps that read the sticks or triggers.
  final ValueChanged<GizletInputState>? onState;

  @override
  State<GizletInputScope> createState() => _GizletInputScopeState();
}

class _GizletInputScopeState extends State<GizletInputScope> {
  static const repeatDelay = Duration(milliseconds: 380);
  static const repeatEvery = Duration(milliseconds: 75);
  static const _directions = {
    GizletButton.up: TraversalDirection.up,
    GizletButton.down: TraversalDirection.down,
    GizletButton.left: TraversalDirection.left,
    GizletButton.right: TraversalDirection.right,
  };

  StreamSubscription<GizletInputState>? _subscription;
  int _held = 0;
  final Map<GizletButton, Timer> _repeats = {};

  @override
  void initState() {
    super.initState();
    _subscription = (widget.input ?? GizletInput.instance).states.listen(_onState);
  }

  @override
  void dispose() {
    _subscription?.cancel();
    for (final t in _repeats.values) {
      t.cancel();
    }
    super.dispose();
  }

  void _onState(GizletInputState state) {
    widget.onState?.call(state);
    final started = state.presses | (state.buttons & ~_held);
    _held = state.buttons;
    for (final button in GizletButton.values) {
      if (started & button.bit != 0) _press(button);
      final direction = _directions.containsKey(button);
      if (direction && state.down(button) && !_repeats.containsKey(button)) {
        _repeats[button] = Timer(repeatDelay, () {
          _repeats[button] = Timer.periodic(repeatEvery, (_) => _press(button));
        });
      } else if (!state.down(button)) {
        _repeats.remove(button)?.cancel();
      }
    }
  }

  void _press(GizletButton button) {
    final context = FocusManager.instance.primaryFocus?.context ?? this.context;
    if (Actions.maybeInvoke(context, GizletButtonIntent(button)) != null) return;
    final direction = _directions[button];
    if (direction != null) {
      Actions.maybeInvoke(context, DirectionalFocusIntent(direction));
    } else if (button == GizletButton.a) {
      Actions.maybeInvoke(context, const ActivateIntent());
    }
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
