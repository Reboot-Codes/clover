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
    id: 'repos',
    label: 'Repos',
    icon: Icons.cloud_outlined,
    selectedIcon: Icons.cloud,
  ),
  NavDestinationConfig(
    id: 'remote',
    label: 'Remote',
    icon: Icons.gamepad_outlined,
    selectedIcon: Icons.gamepad,
  ),
];

/// Shell layout wrapping Configurator tabs with responsive navigation and AppBar actions.
class ConfiguratorShell extends ConsumerWidget {
  final StatefulNavigationShell navigationShell;

  const ConfiguratorShell({super.key, required this.navigationShell});

  void _onTabSelected(int index) {
    navigationShell.goBranch(
      index,
      initialLocation: index == navigationShell.currentIndex,
    );
  }

  void _showPairDialog(BuildContext context, WidgetRef ref) {
    showPairingQrDialog(context, ref);
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final int selectedIndex = navigationShell.currentIndex;
    final bool isEditingDashboard = ref.watch(dashboardEditModeProvider);
    final session = ref.watch(cloverSessionProvider);
    const List<NavDestinationConfig> activeDestinations = defaultNavDestinations;

    ref.listen(
      cloverSessionProvider.select((s) => s.pendingConfirmation),
      (prev, next) {
        if (next == null || prev?.id == next.id || !context.mounted) return;
        showDialog<void>(
          context: context,
          barrierDismissible: false,
          builder: (ctx) => AlertDialog(
            title: const Text("Warehouse Confirmation Required"),
            content: Text("${next.summary}\n\nAction: ${next.action}\nTarget: ${next.target}"),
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
      },
    );

    return LayoutBuilder(
      builder: (context, constraints) {
        final bool isSmall = constraints.maxWidth < 600;

        return Scaffold(
          appBar: SpannerAppBar(
            leading: BackButton(onPressed: () => context.go("/")),
            title: const Text("Spanner"),
            actions: [
              IconButton(
                icon: Icon(
                  session.apiKey != null ? Icons.verified_user : Icons.key_outlined,
                ),
                tooltip: session.apiKey != null
                    ? "Paired (${session.authId})"
                    : "Pair with Primary API Key",
                onPressed: () => _showPairDialog(context, ref),
              ),
              if (selectedIndex == 0)
                IconButton(
                  icon: Icon(
                    isEditingDashboard ? Icons.check : Icons.edit_outlined,
                  ),
                  tooltip: isEditingDashboard
                      ? "Finish editing dashboard"
                      : "Edit dashboard layout",
                  onPressed: () {
                    ref.read(dashboardEditModeProvider.notifier).toggle();
                  },
                ),
              Container(
                padding: const EdgeInsets.only(right: 6.0),
                child: IconButton(
                  icon: const Icon(Icons.settings_outlined),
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

              Expanded(child: navigationShell),
            ],
          ),
        );
      },
    );
  }
}
