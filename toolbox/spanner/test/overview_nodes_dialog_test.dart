import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:spanner/features/configurator/screens/modules/detail.dart';
import 'package:spanner/main.dart';
import 'package:spanner/router.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/models.dart';

class _FakeConnectedSession extends CloverSessionNotifier {
  @override
  CloverSessionState build() => const CloverSessionState(
        connected: true,
        instanceId: 'test-instance',
        modules: [
          ModuleSummary(
            id: 'mod-1',
            moduleType: 'com.example.mod',
            moduleName: 'Test Module',
            initialized: true,
            components: [],
            componentDetails: [],
            registeredBy: 'test',
            connectionType: 'CAN2',
          ),
        ],
      );
}

void main() {
  testWidgets('Overview module tap, return to Overview, Manage Nodes, and Esc', (tester) async {
    SharedPreferences.setMockInitialValues({});
    tester.view.physicalSize = const Size(1280, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(() => tester.view.resetPhysicalSize());

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          cloverSessionProvider.overrideWith(_FakeConnectedSession.new),
        ],
        child: const MyApp(),
      ),
    );
    await tester.pumpAndSettle();

    router.go('/configurator/test-instance/overview');
    await tester.pumpAndSettle();

    // 1. Click module in Body Areas & System Status card -> switches to Modules tab
    await tester.ensureVisible(find.text('Test Module'));
    await tester.tap(find.text('Test Module'));
    await tester.pumpAndSettle();
    expect(find.byType(ModuleDetailScreen), findsOneWidget);

    // 2. Return to Overview via NavigationRail
    await tester.tap(find.text('Overview').first);
    await tester.pumpAndSettle();

    // 3. Open Manage Nodes dialog
    final btn = find.byTooltip('Manage Nodes');
    expect(btn, findsOneWidget);
    await tester.tap(btn);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 200));
    expect(find.text('Cluster Nodes'), findsOneWidget);

    // 4. Close dialog with Esc
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Cluster Nodes'), findsNothing);
  });
}
