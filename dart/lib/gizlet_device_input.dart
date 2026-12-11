/// Gizlet's keyboard and controller mapping for Flutter apps.
///
/// The app never reads keys or controller buttons itself: it gets the sixteen
/// Gizlet buttons, two sticks and two triggers, already mapped by the
/// player's settings. Where they come from depends on where the app runs:
///
/// - On Gizlet OS, flutter_gizlet's runner reads the handheld through
///   gizlet/device-input's C interface and sends each state on the event
///   channel `gizlet/input`.
/// - In a browser, gizlet-input (`/sdk/input/1.js`, loaded by the page) hands
///   over the state the gizlet.io player computed.
///
/// This package implements no mapping rules: device-input's Rust crate and
/// web module do, both tested against its `spec/cases.json`.
library;

export 'src/button.dart';
export 'src/feedback.dart';
export 'src/input.dart';
export 'src/scope.dart';
export 'src/state.dart';
