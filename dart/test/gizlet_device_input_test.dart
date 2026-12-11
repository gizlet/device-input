import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:gizlet_device_input/gizlet_device_input.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('the buttons follow device-input\'s order', () {
    final names = jsonDecode(File('../spec/names.json').readAsStringSync()) as Map<String, dynamic>;
    final targets = (names['targets'] as List).cast<String>().take(names['buttons'] as int).toList();
    expect(GizletButton.values.map((b) => b.id).toList(), targets);
    expect(GizletButton.select.bit, 1 << 12);
  }, testOn: 'vm');

  test('a message becomes a state; missing or odd fields are idle', () {
    final s = GizletInputState.fromMessage({
      'buttons': GizletButton.a.bit | GizletButton.down.bit,
      'presses': GizletButton.b.bit,
      'sticks': [0.5, -1, 0, 0.25],
      'raw': [0.6, -1, 0, 0.3],
      'triggers': [0.75, 2],
      'active': false,
    });
    expect(s.down(GizletButton.a), isTrue);
    expect(s.down(GizletButton.down), isTrue);
    expect(s.down(GizletButton.b), isFalse);
    expect(s.pressed(GizletButton.b), isTrue);
    expect(s.left, const Offset(0.5, -1));
    expect(s.right, const Offset(0, 0.25));
    expect(s.leftRaw, const Offset(0.6, -1));
    expect(s.l2, 0.75);
    expect(s.r2, 1, reason: 'triggers are clamped to 0..1');
    expect(s.active, isFalse);
    final idle = GizletInputState.fromMessage('nonsense');
    expect(idle.buttons, 0);
    expect(idle.active, isTrue);
    expect(GizletInputState.fromMessage({'sticks': [1]}).left, const Offset(1, 0));
  });

  test('the runner\'s event channel feeds GizletInput', () async {
    final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockStreamHandler(
      GizletInput.channel,
      MockStreamHandler.inline(onListen: (_, events) {
        events.success({'buttons': GizletButton.start.bit, 'presses': GizletButton.start.bit});
        events.success({'buttons': 0});
      }),
    );
    final input = GizletInput(GizletInput.channel.receiveBroadcastStream().map(GizletInputState.fromMessage));
    final states = await input.states.take(2).toList();
    expect(states[0].pressed(GizletButton.start), isTrue);
    expect(states[1].buttons, 0);
    expect(input.last.buttons, 0);
    messenger.setMockStreamHandler(GizletInput.channel, null);
  });

  testWidgets('presses move the focus and activate, and reach Actions first', (tester) async {
    final states = StreamController<GizletInputState>();
    final pressed = <String>[];
    final seen = <GizletButton>[];
    // A focusable box that A activates, as a button would be.
    Widget button(String name, {bool autofocus = false}) => FocusableActionDetector(
          autofocus: autofocus,
          actions: {ActivateIntent: CallbackAction<ActivateIntent>(onInvoke: (_) => pressed.add(name))},
          child: const SizedBox(width: 100, height: 40),
        );
    await tester.pumpWidget(WidgetsApp(
      color: const Color(0xFF000000),
      builder: (_, __) => Actions(
        actions: {
          GizletButtonIntent: CallbackAction<GizletButtonIntent>(onInvoke: (i) {
            seen.add(i.button);
            // Handle Start here; leave the rest to focus and activation.
            return i.button == GizletButton.start ? true : null;
          }),
        },
        child: GizletInputScope(
          input: GizletInput(states.stream),
          child: Column(children: [button('first', autofocus: true), button('second')]),
        ),
      ),
    ));
    await tester.pump();
    Future<void> send(int buttons, {int presses = 0}) async {
      states.add(GizletInputState(buttons: buttons, presses: presses));
      await tester.pump();
      await tester.pump();
    }

    await send(GizletButton.a.bit);
    await send(0);
    expect(pressed, ['first']);

    await send(GizletButton.down.bit);
    await send(0);
    await send(GizletButton.a.bit);
    await send(0);
    expect(pressed, ['first', 'second']);

    // A tap between two states, reported only as a press.
    await send(0, presses: GizletButton.a.bit);
    expect(pressed, ['first', 'second', 'second']);

    await send(GizletButton.start.bit);
    await send(0);
    expect(seen, contains(GizletButton.start));
    expect(pressed.length, 3, reason: 'Start was handled by the app');
    await states.close();
  });

  testWidgets('a held direction repeats', (tester) async {
    final states = StreamController<GizletInputState>();
    final moves = <GizletButton>[];
    await tester.pumpWidget(Actions(
      actions: {
        GizletButtonIntent: CallbackAction<GizletButtonIntent>(onInvoke: (i) {
          moves.add(i.button);
          return true;
        }),
      },
      child: GizletInputScope(input: GizletInput(states.stream), child: const SizedBox()),
    ));
    states.add(GizletInputState(buttons: GizletButton.right.bit));
    await tester.pump();
    expect(moves, [GizletButton.right]);
    await tester.pump(const Duration(milliseconds: 380));
    await tester.pump(const Duration(milliseconds: 160));
    expect(moves.length, greaterThanOrEqualTo(3));
    states.add(const GizletInputState());
    await tester.pump();
    final count = moves.length;
    await tester.pump(const Duration(milliseconds: 500));
    expect(moves.length, count, reason: 'released: no more repeats');
    await states.close();
  });

  test('GizletInputCapabilities decodes runner maps and defaults safely', () {
    final caps = GizletInputCapabilities.fromMessage({
      'rumble': true,
      'rumbleDevices': 2,
      'leds': [
        {'position': 1, 'rgb': true, 'maxLevels': 255, 'writable': true},
        {'position': 'right', 'rgb': false, 'max_levels': 1, 'writable': false},
      ],
    });
    expect(caps.rumble, isTrue);
    expect(caps.rumbleDevices, 2);
    expect(caps.ledCount, 2);
    expect(
      caps.leds[0],
      const GizletLedZone(position: GizletLedPosition.left, rgb: true, maxLevels: 255, writable: true),
    );
    expect(
      caps.leds[1],
      const GizletLedZone(position: GizletLedPosition.right, rgb: false, maxLevels: 1, writable: false),
    );
    expect(GizletInputCapabilities.fromMessage('bad'), GizletInputCapabilities.none);
  });

  test('GizletFeedback calls runner channel and degrades safely when missing', () async {
    final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(GizletFeedback.channel, null);
    expect(await GizletFeedback.capabilities(), GizletInputCapabilities.none);
    await GizletFeedback.rumble();
    await GizletFeedback.stopRumble();
    await GizletFeedback.setLed(r: 255, g: 0, b: 0);
    await GizletFeedback.setLedZone(zone: 0, r: 0, g: 255, b: 0);
    await GizletFeedback.clearLeds();

    final calls = <MethodCall>[];
    messenger.setMockMethodCallHandler(GizletFeedback.channel, (call) async {
      calls.add(call);
      if (call.method == 'capabilities') {
        return {
          'rumble': true,
          'rumbleDevices': 1,
          'leds': [
            {'position': 0, 'rgb': true, 'maxLevels': 1, 'writable': true},
          ],
        };
      }
      return null;
    });

    final caps = await GizletFeedback.capabilities();
    expect(caps.rumble, isTrue);
    expect(caps.rumbleDevices, 1);
    expect(caps.ledCount, 1);
    expect(caps.leds.first.position, GizletLedPosition.all);

    await GizletFeedback.rumble(strong: 1.5, weak: -0.2, durationMs: 300);
    await GizletFeedback.rumble(strong: 0.0, weak: 0.0, durationMs: 100);
    await GizletFeedback.rumble(strong: 0.5, weak: 0.5, durationMs: 0);
    await GizletFeedback.stopRumble();
    await GizletFeedback.setLed(r: 300, g: -5, b: 128);
    await GizletFeedback.setLedZone(zone: 0, r: 10, g: 20, b: 30);
    await GizletFeedback.setLedZone(zone: -1, r: 10, g: 20, b: 30);
    await GizletFeedback.clearLeds();

    expect(calls.map((c) => c.method).toList(), [
      'capabilities',
      'rumble',
      'stopRumble',
      'stopRumble',
      'stopRumble',
      'setLed',
      'setLedZone',
      'clearLeds',
    ]);
    expect(calls[1].arguments, {'strong': 1.0, 'weak': 0.0, 'durationMs': 300});
    expect(calls[5].arguments, {'r': 255, 'g': 0, 'b': 128});
    expect(calls[6].arguments, {'zone': 0, 'r': 10, 'g': 20, 'b': 30});
    messenger.setMockMethodCallHandler(GizletFeedback.channel, null);
  }, testOn: 'vm');
}
