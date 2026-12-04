import '../gizlet_device_input.dart' show GizletInputState;

/// Outside a browser there is no page to ask.
Stream<GizletInputState>? source() => null;
