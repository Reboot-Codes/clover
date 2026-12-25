import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/models.dart';

/// Displays installed/running AppDaemon applications with Launch/Stop/Restart controls.
class ConfiguratorAppsList extends ConsumerWidget {
  const ConfiguratorAppsList({super.key});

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
                'Applications (${session.apps.length})',
                style: theme.textTheme.titleLarge,
              ),
              const Spacer(),
              FilledButton.tonalIcon(
                onPressed: session.connected
                    ? () =>
                        ref.read(cloverSessionProvider.notifier).refreshApps()
                    : null,
                icon: const Icon(Icons.refresh),
                label: const Text('Refresh'),
              ),
            ],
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
                    itemCount: session.apps.length,
                    itemBuilder: (context, idx) {
                      final app = session.apps[idx];
                      return Card(
                        child: ListTile(
                          leading: Icon(
                            app.initialized
                                ? Icons.apps
                                : Icons.hourglass_empty,
                            color:
                                app.initialized ? Colors.green : Colors.grey,
                          ),
                          title: Text('${app.name} (${app.version})'),
                          subtitle: Text(app.id),
                          trailing: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              IconButton(
                                icon: const Icon(Icons.play_arrow),
                                tooltip: 'Start',
                                onPressed: session.connected
                                    ? () => ref
                                        .read(cloverSessionProvider.notifier)
                                        .controlApp(app.id, AppCommand.start)
                                    : null,
                              ),
                              IconButton(
                                icon: const Icon(Icons.restart_alt),
                                tooltip: 'Restart',
                                onPressed: session.connected
                                    ? () => ref
                                        .read(cloverSessionProvider.notifier)
                                        .controlApp(app.id, AppCommand.restart)
                                    : null,
                              ),
                              IconButton(
                                icon: const Icon(Icons.stop),
                                tooltip: 'Stop',
                                onPressed: session.connected
                                    ? () => ref
                                        .read(cloverSessionProvider.notifier)
                                        .controlApp(app.id, AppCommand.stop)
                                    : null,
                              ),
                            ],
                          ),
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
