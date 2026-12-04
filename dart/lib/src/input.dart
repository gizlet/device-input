import 'dart:async';

import 'package:flutter/services.dart';

import 'state.dart';
import 'web_source_stub.dart' if (dart.library.js_interop) 'web_source.dart' as web;

/// The Gizlet buttons as they change.
///
/// [GizletInput.instance] picks the source for the platform: gizlet-input's
/// `guest()` in a browser, else the event channel `gizlet/input` that
/// flutter_gizlet's runner fills. Tests and other hosts pass their own stream
/// to [GizletInput.new].
class GizletInput {
  GizletInput(Stream<GizletInputState> source) : _source = source;

  /// The event channel the Gizlet OS runner sends states on: maps with
  /// `buttons`, `presses`, `sticks`, `raw`, `triggers` and `active`.
  static const EventChannel channel = EventChannel('gizlet/input');

  static GizletInput? _instance;

  static GizletInput get instance => _instance ??= GizletInput(
        web.source() ??
            channel.receiveBroadcastStream().map(GizletInputState.fromMessage),
      );

  final Stream<GizletInputState> _source;
  Stream<GizletInputState>? _states;
  GizletInputState _last = GizletInputState.idle;

  /// Every state, shared by all listeners.
  Stream<GizletInputState> get states => _states ??= _source.map((s) {
        _last = s;
        return s;
      }).asBroadcastStream();

  /// The latest state seen.
  GizletInputState get last => _last;
}
