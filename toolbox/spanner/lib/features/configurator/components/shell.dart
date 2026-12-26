import 'dart:io' show Platform, Process;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:spanner/components/pairing_qr_scanner.dart';
import 'package:spanner/components/window_controls.dart';
import 'package:spanner/services/clover_state.dart';

class NavDestinationConfig {
  final String id; // Unique identifier for reordering/keys
  final String label; // Text shown below the icon
  final IconData icon; // Default outlined icon
  final IconData selectedIcon; // Filled icon when active

  const NavDestinationConfig({
    required this.id,
    required this.label,
    required this.icon,
    required this.selectedIcon,
  });
}

// Your default layout ordering blueprint
const List<NavDestinationConfig> defaultNavDestinations = [
  NavDestinationConfig(
    id: 'overview',
    label: 'Overview',
    icon: Icons.settings_outlined,
    selectedIcon: Icons.settings,
  ),
  NavDestinationConfig(
    id: 'modules',
    label: 'Modules',
    icon: Icons.extension_outlined,
    selectedIcon: Icons.extension,
  ),
  NavDestinationConfig(
    id: 'gestures',
    label: 'Gestures',
    icon: Icons.gesture_outlined,
    selectedIcon: Icons.gesture,
  ),
  NavDestinationConfig(
    id: 'apps',
    label: 'Apps',
    icon: Icons.code_outlined,
    selectedIcon: Icons.code,
  ),
  NavDestinationConfig(
    id: 'remote',
    label: 'Remote',
    icon: Icons.gamepad_outlined,
    selectedIcon: Icons.gamepad,
  ),
];

/// Shell layout wrapping Configurator tabs with responsive navigation and AppBar actions.
class ConfiguratorShell extends ConsumerStatefulWidget {
  final StatefulNavigationShell navigationShell;

  const ConfiguratorShell({super.key, required this.navigationShell});

  @override
  ConsumerState<ConfiguratorShell> createState() => _ConfiguratorShellState();
}

class _ConfiguratorShellState extends ConsumerState<ConfiguratorShell> {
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

  void _onTabSelected(int index) {
    widget.navigationShell.goBranch(
      index,
      initialLocation: index == widget.navigationShell.currentIndex,
    );
  }

  bool _handleGlobalKey(KeyEvent event) {
    if (event is! KeyDownEvent || !mounted) return false;
    if (!(ModalRoute.of(context)?.isCurrent ?? false)) return false;

    final kb = HardwareKeyboard.instance;
    final ctrl = kb.isControlPressed;
    final meta = kb.isMetaPressed;
    final shift = kb.isShiftPressed;
    final alt = kb.isAltPressed;
    final ctrlOrMeta = ctrl || meta;

    if (event.logicalKey == LogicalKeyboardKey.tab && ctrl && !alt && !meta) {
      final count = defaultNavDestinations.length;
      final delta = shift ? -1 : 1;
      final next =
          (widget.navigationShell.currentIndex + delta + count) % count;
      _onTabSelected(next);
      return true;
    }

    if (ctrlOrMeta && !alt && !shift) {
      final int? tabIndex = switch (event.logicalKey) {
        LogicalKeyboardKey.digit1 => 0,
        LogicalKeyboardKey.digit2 => 1,
        LogicalKeyboardKey.digit3 => 2,
        LogicalKeyboardKey.digit4 => 3,
        LogicalKeyboardKey.digit5 => 4,
        _ => null,
      };
      if (tabIndex != null) {
        _onTabSelected(tabIndex);
        return true;
      }
    }

    if (alt && !ctrlOrMeta && event.logicalKey == LogicalKeyboardKey.slash) {
      _showShortcutsDialog(context);
      return true;
    }

    if (ctrlOrMeta &&
        shift &&
        !alt &&
        event.logicalKey == LogicalKeyboardKey.keyP) {
      _showCommandPalette(context);
      return true;
    }

    return false;
  }

  void _showPairDialog(BuildContext context, WidgetRef ref) {
    showPairingQrDialog(context, ref);
  }

  void _showShortcutsDialog(BuildContext context) {
    final theme = Theme.of(context);
    Widget row(String keys, String desc) => Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Row(
        children: [
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
            decoration: BoxDecoration(
              color: theme.colorScheme.surfaceContainerHighest,
              borderRadius: BorderRadius.circular(6),
              border: Border.all(color: theme.colorScheme.outlineVariant),
            ),
            child: Text(
              keys,
              style: theme.textTheme.labelMedium?.copyWith(
                fontFamily: 'monospace',
                fontWeight: FontWeight.bold,
              ),
            ),
          ),
          const SizedBox(width: 12),
          Expanded(child: Text(desc)),
        ],
      ),
    );

    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Keyboard Shortcuts'),
        content: SizedBox(
          width: 420,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('Configurator', style: theme.textTheme.titleSmall),
              const SizedBox(height: 6),
              row('Ctrl/Cmd + 1–5', 'Switch Configurator tabs'),
              row('Ctrl + Tab / Shift + Tab', 'Cycle Configurator tabs'),
              row('Ctrl/Cmd + Shift + P', 'Open Command Palette'),
              row('Ctrl/Cmd + ,', 'Open Settings'),
              row('Esc', 'Back / Dismiss'),
              row('Alt + /', 'Show Keyboard Shortcuts'),
              const Divider(height: 20),
              Text('Remote Control', style: theme.textTheme.titleSmall),
              const SizedBox(height: 6),
              row('WASD / Arrows', 'Navigate Up / Down / Left / Right'),
              row('E / Enter', 'Primary action'),
              row('Q / \\', 'Secondary action'),
              row('; / Backspace', 'Back'),
              row('H / Tab', 'Home'),
              row('F', 'Fullscreen active / primary display'),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(),
            child: const Text('Close'),
          ),
        ],
      ),
    );
  }

  void _showCommandPalette(BuildContext context) {
    showDialog<void>(
      context: context,
      builder: (ctx) {
        final theme = Theme.of(ctx);
        return Dialog(
          alignment: Alignment.topCenter,
          insetPadding: const EdgeInsets.only(top: 64, left: 24, right: 24),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 560),
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const TextField(
                    autofocus: true,
                    decoration: InputDecoration(
                      prefixIcon: Icon(Icons.search),
                      hintText: 'Type a command or search...',
                      border: OutlineInputBorder(),
                      isDense: true,
                    ),
                  ),
                  const SizedBox(height: 12),
                  Text(
                    'Command palette actions coming soon.',
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }

  Future<void> _openExternalUrl(String rawUrl) async {
    final uri = Uri.tryParse(rawUrl);
    if (uri == null || (uri.scheme != 'http' && uri.scheme != 'https')) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('Only http/https URLs can be opened externally.')),
      );
      return;
    }
    try {
      if (Platform.isLinux) {
        await Process.start('xdg-open', [rawUrl]);
      } else if (Platform.isMacOS) {
        await Process.start('open', [rawUrl]);
      } else if (Platform.isWindows) {
        await Process.start('cmd', ['/c', 'start', '', rawUrl]);
      } else if (Platform.isAndroid) {
        await Process.start('am', [
          'start',
          '-a',
          'android.intent.action.VIEW',
          '-d',
          rawUrl,
        ]);
      }
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Failed to open URL: $e')),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final int selectedIndex = widget.navigationShell.currentIndex;
    final bool isEditingDashboard = ref.watch(dashboardEditModeProvider);
    final session = ref.watch(cloverSessionProvider);
    const List<NavDestinationConfig> activeDestinations =
        defaultNavDestinations;

    ref.listen(cloverSessionProvider.select((s) => s.pendingConfirmation), (
      prev,
      next,
    ) {
      if (next == null || prev?.id == next.id || !context.mounted) return;
      showDialog<void>(
        context: context,
        barrierDismissible: false,
        builder: (ctx) => AlertDialog(
          title: const Text("Warehouse Confirmation Required"),
          content: Text(
            "${next.summary}\n\nAction: ${next.action}\nTarget: ${next.target}",
          ),
          actions: [
            TextButton(
              onPressed: () {
                Navigator.of(ctx).pop();
                ref
                    .read(cloverSessionProvider.notifier)
                    .respondToConfirmation(next.id, false);
              },
              child: const Text("Deny"),
            ),
            FilledButton(
              onPressed: () {
                Navigator.of(ctx).pop();
                ref
                    .read(cloverSessionProvider.notifier)
                    .respondToConfirmation(next.id, true);
              },
              child: const Text("Approve"),
            ),
          ],
        ),
      );
    });

    ref.listen(cloverSessionProvider.select((s) => s.pendingUnhandledUrl), (
      prev,
      next,
    ) {
      if (next == null || prev?.timestamp == next.timestamp || !context.mounted) {
        return;
      }
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text('Unhandled URL: ${next.url}'),
          action: SnackBarAction(
            label: 'Copy',
            onPressed: () => Clipboard.setData(ClipboardData(text: next.url)),
          ),
        ),
      );
      showDialog<void>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: const Text('Unhandled URL Request'),
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                next.sourceAppId != null
                    ? 'Requested by: ${next.sourceAppId}'
                    : 'No Clover app handler is registered for this URL.',
              ),
              const SizedBox(height: 12),
              SelectableText(
                next.url,
                style: const TextStyle(fontFamily: 'monospace'),
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () {
                Navigator.of(ctx).pop();
                ref.read(cloverSessionProvider.notifier).clearUnhandledUrl();
              },
              child: const Text('Dismiss'),
            ),
            TextButton.icon(
              icon: const Icon(Icons.copy),
              label: const Text('Copy'),
              onPressed: () {
                Clipboard.setData(ClipboardData(text: next.url));
                ScaffoldMessenger.of(context).showSnackBar(
                  const SnackBar(content: Text('URL copied to clipboard')),
                );
              },
            ),
            FilledButton.icon(
              icon: const Icon(Icons.open_in_new),
              label: const Text('Open'),
              onPressed: () {
                Navigator.of(ctx).pop();
                ref.read(cloverSessionProvider.notifier).clearUnhandledUrl();
                _openExternalUrl(next.url);
              },
            ),
          ],
        ),
      );
    });

    return LayoutBuilder(
      builder: (context, constraints) {
        final bool isSmall = constraints.maxWidth < 600;

        return Scaffold(
          appBar: SpannerAppBar(
            automaticallyImplyLeading: false,
            title: const Text("Spanner"),
            actions: [
              if (selectedIndex == 0 ||
                  (selectedIndex == 4 &&
                      ref.watch(remoteDashboardAvailableProvider)))
                IconButton(
                  icon: Icon(isEditingDashboard ? Icons.check : Icons.edit),
                  tooltip: isEditingDashboard
                      ? "Finish editing dashboard"
                      : "Edit dashboard layout",
                  onPressed: () {
                    ref.read(dashboardEditModeProvider.notifier).toggle();
                  },
                ),
              IconButton(
                icon: const Icon(Icons.home),
                tooltip: "Welcome Screen",
                onPressed: () => context.go("/"),
              ),
              IconButton(
                icon: Icon(
                  session.apiKey != null
                      ? Icons.verified_user
                      : Icons.key_outlined,
                ),
                tooltip: session.apiKey != null
                    ? "Paired (${session.authId})"
                    : "Pair with Primary API Key",
                onPressed: () => _showPairDialog(context, ref),
              ),
              Container(
                padding: const EdgeInsets.only(right: 6.0),
                child: IconButton(
                  icon: const Icon(Icons.settings),
                  tooltip: "Settings",
                  onPressed: () {
                    context.push("/settings");
                  },
                ),
              ),
              const WindowControls(),
            ],
          ),
          bottomNavigationBar: isSmall
              ? NavigationBar(
                  selectedIndex: selectedIndex,
                  onDestinationSelected: _onTabSelected,
                  destinations: activeDestinations.map((dest) {
                    return NavigationDestination(
                      icon: Icon(dest.icon),
                      selectedIcon: Icon(dest.selectedIcon),
                      label: dest.label,
                    );
                  }).toList(),
                )
              : null,

          body: Row(
            children: [
              if (!isSmall) ...[
                NavigationRail(
                  selectedIndex: selectedIndex,
                  onDestinationSelected: _onTabSelected,
                  labelType: NavigationRailLabelType.all,
                  destinations: activeDestinations.map((dest) {
                    return NavigationRailDestination(
                      icon: Icon(dest.icon),
                      selectedIcon: Icon(dest.selectedIcon),
                      label: Text(dest.label),
                    );
                  }).toList(),
                ),
              ],

              Expanded(child: widget.navigationShell),
            ],
          ),
        );
      },
    );
  }
}
