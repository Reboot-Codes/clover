import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:spanner/components/window_controls.dart';
import 'package:spanner/features/settings/screens/categories.dart';
import 'package:spanner/services/clover_state.dart';

class SettingsShell extends ConsumerWidget {
  final Widget child;

  const SettingsShell({super.key, required this.child});

  void _handleBack(BuildContext context, WidgetRef ref) {
    if (ref.read(settingsSelectedRepoProvider) != null) {
      ref.read(settingsSelectedRepoProvider.notifier).set(null);
      return;
    }
    final isWide = MediaQuery.sizeOf(context).width >= 840;
    if (!isWide && ref.read(settingsSelectedCategoryProvider) != null) {
      ref.read(settingsSelectedCategoryProvider.notifier).set(null);
      return;
    }
    if (context.canPop()) {
      context.pop();
      return;
    }
    final session = ref.read(cloverSessionProvider);
    if (session.connected && session.instanceId != null) {
      context.go('/configurator/${session.instanceId}/overview');
    } else {
      context.go('/');
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _handleBack(context, ref);
      },
      child: Scaffold(
        appBar: SpannerAppBar(
          leading: IconButton(
            icon: const Icon(Icons.arrow_back),
            onPressed: () => _handleBack(context, ref),
          ),
          title: const Text("Settings"),
          actions: const [WindowControls()],
        ),
        body: child,
      ),
    );
  }
}
