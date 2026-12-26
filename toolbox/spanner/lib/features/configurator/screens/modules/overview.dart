import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:spanner/services/clover_state.dart';

/// Responsive Shell for the Modules list and detail view.
///
/// On wide viewports (`>= 840px`), renders the module list on the left and
/// [child] on the right. On narrow viewports, shows the list when no module is
/// selected or empties the list to show [child] (preserving Back navigation).
class ModulesMasterDetailShell extends StatelessWidget {
  final String? selectedModuleId;
  final Widget child;

  const ModulesMasterDetailShell({
    super.key,
    required this.selectedModuleId,
    required this.child,
  });

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        if (constraints.maxWidth >= 840) {
          return Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SizedBox(
                width: 360,
                child: ConfiguratorModulesOverview(
                  selectedModuleId: selectedModuleId,
                ),
              ),
              const VerticalDivider(width: 1, indent: 16, endIndent: 16),
              Expanded(child: child),
            ],
          );
        }
        if (selectedModuleId != null) {
          return child;
        }
        return const ConfiguratorModulesOverview();
      },
    );
  }
}

/// Displays registered hardware modules, component trees, alerts, and tailored component emulators.
class ConfiguratorModulesOverview extends ConsumerWidget {
  final String? selectedModuleId;

  const ConfiguratorModulesOverview({super.key, this.selectedModuleId});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final session = ref.watch(cloverSessionProvider);
    final theme = Theme.of(context);

    return Stack(
      children: [
        Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                'Modules (${session.modules.length})',
                style: theme.textTheme.titleLarge,
              ),
              const SizedBox(height: 12),
              if (session.alerts.isNotEmpty) ...[
                Card(
                  color: theme.colorScheme.errorContainer,
                  child: Padding(
                    padding: const EdgeInsets.all(12),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          'Recent Component Alerts (${session.alerts.length})',
                          style: TextStyle(
                            fontWeight: FontWeight.bold,
                            color: theme.colorScheme.onErrorContainer,
                          ),
                        ),
                        const SizedBox(height: 4),
                        ...session.alerts.take(3).map(
                              (a) => Text(
                                '${a.keyExpr}: ${a.payloadJson}',
                                style: TextStyle(
                                  fontSize: 12,
                                  color: theme.colorScheme.onErrorContainer,
                                ),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                              ),
                            ),
                      ],
                    ),
                  ),
                ),
                const SizedBox(height: 12),
              ],
              Expanded(
                child: session.modules.isEmpty
                    ? const Center(
                        child: Text(
                          'No modules found on this CloverHub instance.',
                          style: TextStyle(color: Colors.grey),
                        ),
                      )
                    : ListView.builder(
                        padding: const EdgeInsets.only(bottom: 80),
                        itemCount: session.modules.length,
                        itemBuilder: (context, idx) {
                          final mod = session.modules[idx];
                          final componentCount =
                              mod.componentDetails.isNotEmpty
                                  ? mod.componentDetails.length
                                  : mod.components.length;
                          final isSelected = selectedModuleId == mod.id;
                          return Card(
                            margin: const EdgeInsets.only(bottom: 10),
                            color: isSelected
                                ? theme.colorScheme.secondaryContainer
                                : null,
                            child: ListTile(
                              selected: isSelected,
                              leading: Icon(
                                mod.initialized
                                    ? Icons.memory
                                    : Icons.warning_amber_rounded,
                                color: mod.initialized
                                    ? Colors.green
                                    : Colors.orange,
                              ),
                              title: Text(mod.customName ?? mod.moduleName),
                              subtitle: Text(
                                '${mod.id} • $componentCount component(s) • ${mod.initialized ? 'Connected' : 'Pending'}',
                              ),
                              trailing: const Icon(Icons.chevron_right),
                              onTap: session.instanceId == null
                                  ? null
                                  : () => context.push(
                                      '/configurator/${session.instanceId}/modules/${mod.id}',
                                    ),
                            ),
                          );
                        },
                      ),
              ),
            ],
          ),
        ),
        Positioned(
          right: 16,
          bottom: 16,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              FloatingActionButton(
                heroTag: 'modules_refresh_fab',
                shape: const CircleBorder(),
                tooltip: 'Refresh Modules',
                onPressed: session.connected
                    ? () => ref
                        .read(cloverSessionProvider.notifier)
                        .refreshModules()
                    : null,
                child: const Icon(Icons.refresh),
              ),
              const SizedBox(width: 10),
              FloatingActionButton.extended(
                heroTag: 'modules_adopt_fab',
                onPressed: () => context.push('/wizard'),
                icon: const Icon(Icons.add),
                label: const Text('Adopt Module'),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
