import 'dart:io' show Platform;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:spanner/router.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_generated.dart';
import 'package:window_manager/window_manager.dart';

/// Entrypoint for Spanner: initializes the CarbonSteel Rust bridge before launching the UI.
Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  if (Platform.isLinux || Platform.isWindows || Platform.isMacOS) {
    await windowManager.ensureInitialized();
    const windowOptions = WindowOptions(
      minimumSize: Size(420, 560),
      titleBarStyle: TitleBarStyle.hidden,
    );
    await windowManager.waitUntilReadyToShow(windowOptions, () async {
      await windowManager.show();
      await windowManager.focus();
    });
  }
  await RustLib.init(
    externalLibrary: (Platform.isLinux || Platform.isAndroid)
        ? ExternalLibrary.open('libcarbon_steel.so')
        : null,
  );
  runApp(const ProviderScope(child: MyApp()));
}

/// Root Material application configured with GoRouter and adaptive light/dark themes.
class MyApp extends ConsumerStatefulWidget {
  const MyApp({super.key});

  @override
  ConsumerState<MyApp> createState() => _MyAppState();
}

class _MyAppState extends ConsumerState<MyApp> {
  @override
  void initState() {
    super.initState();
    HardwareKeyboard.instance.addHandler(_handleGlobalKey);
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_handleGlobalKey);
    super.dispose();
  }

  bool _handleGlobalKey(KeyEvent event) {
    if (event is! KeyDownEvent || !mounted) return false;
    final kb = HardwareKeyboard.instance;
    final ctrlOrMeta = kb.isControlPressed || kb.isMetaPressed;
    if (event.logicalKey == LogicalKeyboardKey.comma &&
        ctrlOrMeta &&
        !kb.isAltPressed &&
        !kb.isShiftPressed) {
      final path = router.routerDelegate.currentConfiguration.uri.path;
      if (path != '/settings') {
        router.push('/settings');
      }
      return true;
    }
    if (event.logicalKey == LogicalKeyboardKey.escape &&
        !ctrlOrMeta &&
        !kb.isAltPressed) {
      final nav = router.routerDelegate.navigatorKey.currentState;
      if (nav != null) {
        nav.maybePop();
        return true;
      }
    }
    return false;
  }

  ThemeData _generateTheme(bool isDark) {
    return ThemeData(
      brightness: isDark ? Brightness.dark : Brightness.light,
      colorSchemeSeed: const Color(0xFF7CCF9E),
      useMaterial3: true,
    );
  }

  ThemeMode _parseThemeMode(String raw) {
    switch (raw) {
      case 'light':
        return ThemeMode.light;
      case 'dark':
        return ThemeMode.dark;
      default:
        return ThemeMode.system;
    }
  }

  @override
  Widget build(BuildContext context) {
    final settings = ref.watch(spannerSettingsProvider).value ??
        const SpannerSettings();
    return MaterialApp.router(
      routerConfig: router,
      title: 'Spanner',
      theme: _generateTheme(false),
      darkTheme: _generateTheme(true),
      themeMode: _parseThemeMode(settings.themeMode),
      builder: (context, child) {
        if (child == null) return const SizedBox.shrink();
        if (Platform.isLinux || Platform.isWindows || Platform.isMacOS) {
          return DragToResizeArea(child: child);
        }
        return child;
      },
    );
  }
}
