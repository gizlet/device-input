import 'feedback.dart' show GizletInputCapabilities;
import 'state.dart' show GizletInputState;

/// Outside a browser there is no page to ask.
Stream<GizletInputState>? source() => null;

GizletInputCapabilities? capabilities() => null;

bool rumble(double strong, double weak, int durationMs) => false;

bool stopRumble() => false;

bool setLed(int r, int g, int b) => false;

bool setLedZone(int zone, int r, int g, int b) => false;

bool clearLeds() => false;
