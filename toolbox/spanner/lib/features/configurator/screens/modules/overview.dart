import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:spanner/features/configurator/components/component_emulator.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/models.dart';

/// Displays registered hardware modules, component trees, alerts, and tailored component emulators.
class ConfiguratorModulesOverview extends ConsumerWidget {
  const ConfiguratorModulesOverview({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final session = ref.watch(cloverSessionProvider);
    final theme = Theme.of(context);

    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Text(
                'Modules (${session.modules.length})',
                style: theme.textTheme.titleLarge,
              ),
              const Spacer(),
              FilledButton.tonalIcon(
                onPressed: session.connected
                    ? () =>
                        ref.read(cloverSessionProvider.notifier).refreshModules()
                    : null,
                icon: const Icon(Icons.refresh),
                label: const Text('Refresh'),
              ),
            ],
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
                    itemCount: session.modules.length,
                    itemBuilder: (context, idx) {
                      final mod = session.modules[idx];
                      final details = mod.componentDetails.isNotEmpty
                          ? mod.componentDetails
                          : mod.components
                              .map(
                                (c) => ComponentSummary(
                                  id: c.$1,
                                  name: c.$1,
                                  location: '',
                                  critical: c.$2,
                                  internal: false,
                                  componentKind: 'Unknown',
                                  detailsJson: '',
                                ),
                              )
                              .toList();

                      return Card(
                        margin: const EdgeInsets.only(bottom: 12),
                        child: ExpansionTile(
                          leading: Icon(
                            mod.initialized
                                ? Icons.memory
                                : Icons.warning_amber_rounded,
                            color:
                                mod.initialized ? Colors.green : Colors.orange,
                          ),
                          title: Text(mod.customName ?? mod.moduleName),
                          subtitle: Text(
                            '${mod.id} • ${mod.moduleType} • ${mod.connectionType}',
                          ),
                          trailing: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              if (session.instanceId != null)
                                IconButton(
                                  icon: const Icon(Icons.open_in_new, size: 18),
                                  tooltip: 'Open module page',
                                  onPressed: () => context.push(
                                    '/configurator/${session.instanceId}/modules/${mod.id}',
                                  ),
                                ),
                              const Icon(Icons.expand_more),
                            ],
                          ),
                          childrenPadding: const EdgeInsets.symmetric(
                            horizontal: 12,
                            vertical: 4,
                          ),
                          children: [
                            if (details.isEmpty)
                              const Padding(
                                padding: EdgeInsets.all(16),
                                child: Text('No components declared.'),
                              )
                            else
                              ...details.asMap().entries.map(
                                    (entry) => ComponentEmulatorCard(
                                      moduleId: mod.id,
                                      componentIndex: entry.key,
                                      component: entry.value,
                                    ),
                                  ),
                          ],
                        ),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}
