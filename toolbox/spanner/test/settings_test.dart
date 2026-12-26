import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:spanner/features/settings/components/shell.dart';
import 'package:spanner/features/settings/screens/categories.dart';

void main() {
  testWidgets('SettingsCategories renders on mobile width', (tester) async {
    SharedPreferences.setMockInitialValues({});
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(() => tester.view.resetPhysicalSize());

    await tester.pumpWidget(
      const ProviderScope(
        child: MaterialApp(
          home: SettingsShell(
            child: SettingsMasterDetailShell(),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Appearance'), findsOneWidget);
    expect(find.text('Connection'), findsOneWidget);
    expect(find.text('Repositories'), findsOneWidget);

    await tester.tap(find.text('Appearance'));
    await tester.pumpAndSettle();
    expect(find.text('Theme Mode'), findsOneWidget);

    await tester.tap(find.byIcon(Icons.arrow_back).first);
    await tester.pumpAndSettle();
    expect(find.text('Theme Mode'), findsNothing);
    expect(find.text('Appearance'), findsOneWidget);
    expect(find.text('Connection'), findsOneWidget);
  });
}
