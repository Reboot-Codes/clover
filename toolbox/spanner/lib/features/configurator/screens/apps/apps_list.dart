import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:spanner/services/clover_state.dart';

/// Responsive Shell for the Applications list and detail view.
///
/// On wide viewports (`>= 840px`), renders the application list on the left and
/// [child] on the right. On narrow viewports, shows the list when no app is
/// selected or shows [child] when an app is selected.
class AppsMasterDetailShell extends StatelessWidget {
  final String? selectedAppId;
  final Widget child;

  const AppsMasterDetailShell({
    super.key,
    required this.selectedAppId,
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
                child: ConfiguratorAppsList(selectedAppId: selectedAppId),
              ),
              const VerticalDivider(width: 1, indent: 16, endIndent: 16),
              Expanded(child: child),
            ],
          );
        }
        if (selectedAppId != null) {
          return child;
        }
        return const ConfiguratorAppsList();
      },
    );
  }
}

/// Displays installed/running AppDaemon applications in a selectable list.
class ConfiguratorAppsList extends ConsumerWidget {
  final String? selectedAppId;

  const ConfiguratorAppsList({super.key, this.selectedAppId});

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
                'Applications (${session.apps.length})',
                style: theme.textTheme.titleLarge,
              ),
              const SizedBox(height: 12),
              Expanded(
                child: session.apps.isEmpty
                    ? const Center(
                        child: Text(
                          'No applications reported by AppDaemon.',
                          style: TextStyle(color: Colors.grey),
                        ),
                      )
                    : ListView.builder(
                        padding: const EdgeInsets.only(bottom: 72),
                        itemCount: session.apps.length,
                        itemBuilder: (context, idx) {
                          final app = session.apps[idx];
                          final isSelected = selectedAppId == app.id;
                          return Card(
                            color: isSelected
                                ? theme.colorScheme.secondaryContainer
                                : null,
                            child: ListTile(
                              selected: isSelected,
                              leading: Icon(
                                app.initialized
                                    ? Icons.apps
                                    : Icons.hourglass_empty,
                                color: app.initialized
                                    ? Colors.green
                                    : Colors.grey,
                              ),
                              title: Text(
                                app.name.isNotEmpty ? app.name : app.id,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                              ),
                              subtitle: Text(
                                'v${app.version} • ${app.initialized ? 'Initialized' : 'Pending'}',
                              ),
                              trailing: const Icon(Icons.chevron_right),
                              onTap: () {
                                final encoded = Uri.encodeComponent(app.id);
                                context.go(
                                  '/configurator/${session.instanceId}/apps/$encoded',
                                );
                              },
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
          child: FloatingActionButton(
            heroTag: 'apps_refresh_fab',
            tooltip: 'Refresh Applications',
            onPressed: session.connected
                ? () => ref.read(cloverSessionProvider.notifier).refreshApps()
                : null,
            child: const Icon(Icons.refresh),
          ),
        ),
      ],
    );
  }
}
