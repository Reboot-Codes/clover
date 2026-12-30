import 'dart:io' show Platform;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:spanner/router.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/services/connection_persistence.dart';
import 'package:spanner/src/rust/frb_generated.dart';
import 'package:spanner/src/rust/models.dart';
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
    await ConnectionPersistenceService.instance.init();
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
      if (nav != null && nav.canPop()) {
        nav.maybePop();
        return true;
      }
    }
    return false;
  }

  ThemeData _generateTheme(FrbThemePreset preset, bool isDark) {
    final brightness = isDark ? Brightness.dark : Brightness.light;
    final baseScheme = ColorScheme.fromSeed(
      seedColor: Color(preset.primaryArgb),
      brightness: brightness,
      error: Color(preset.dangerArgb),
    );
    final matchesPresetPolarity =
        (isDark && preset.brightness == 'dark') ||
        (!isDark && preset.brightness == 'light');
    final scheme = matchesPresetPolarity
        ? baseScheme.copyWith(surface: Color(preset.surfaceArgb))
        : baseScheme;
    final bgColor = matchesPresetPolarity ? Color(preset.backgroundArgb) : scheme.surface;
    return ThemeData(
      brightness: brightness,
      colorScheme: scheme,
      scaffoldBackgroundColor:
          matchesPresetPolarity ? Color(preset.backgroundArgb) : null,
      appBarTheme: AppBarTheme(
        backgroundColor: bgColor,
        foregroundColor: scheme.onSurface,
        surfaceTintColor: Colors.transparent,
        elevation: 0,
      ),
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
    ref.listen(
      cloverSessionProvider.select((s) => (s.connected, s.instanceId)),
      (prev, next) {
        if (prev?.$1 == next.$1 && prev?.$2 == next.$2) return;
        ConnectionPersistenceService.instance.init(
          onDisconnect: () =>
              ref.read(cloverSessionProvider.notifier).disconnect(),
        );
        ConnectionPersistenceService.instance.updateConnectionState(
          connected: next.$1,
          instanceId: next.$2,
        );
      },
    );
    ref.listen(
      cloverSessionProvider.select((s) => s.pendingConfirmation),
      (prev, next) {
        if (next == null || prev?.id == next.id) return;
        ConnectionPersistenceService.instance.notifyMeshEvent(
          title: 'CloverHub Confirmation Required',
          body: '${next.action}: ${next.summary}',
        );
      },
    );
    ref.listen(
      cloverSessionProvider.select((s) => s.pendingUnhandledUrl),
      (prev, next) {
        if (next == null || prev?.timestamp == next.timestamp) return;
        ConnectionPersistenceService.instance.notifyMeshEvent(
          title: 'Unhandled URL Request',
          body: next.url,
        );
      },
    );
    ref.listen(
      cloverSessionProvider.select((s) => s.alerts.firstOrNull),
      (prev, next) {
        if (next == null ||
            (prev?.keyExpr == next.keyExpr &&
                prev?.payloadJson == next.payloadJson)) {
          return;
        }
        ConnectionPersistenceService.instance.notifyMeshEvent(
          title: 'Component Alert: ${next.keyExpr}',
          body: next.payloadJson,
        );
      },
    );

    final settings = ref.watch(spannerSettingsProvider).value ??
        const SpannerSettings();
    final themes = ref.watch(systemThemesProvider).value ?? bundledSystemThemes;
    final activePreset = themes
            .where((t) => t.id == settings.selectedThemeId)
            .firstOrNull ??
        bundledSystemThemes.first;
    return MaterialApp.router(
      routerConfig: router,
      title: 'Spanner',
      theme: _generateTheme(activePreset, false),
      darkTheme: _generateTheme(activePreset, true),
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
