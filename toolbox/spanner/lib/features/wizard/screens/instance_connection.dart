import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:spanner/services/clover_state.dart';

/// Wizard step displaying live Zenoh connection progress and connected hosts.
class WizardInstanceConnection extends ConsumerWidget {
  const WizardInstanceConnection({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final session = ref.watch(cloverSessionProvider);
    final theme = Theme.of(context);

    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            session.connected
                ? "Connected to ${session.instanceId}"
                : session.connecting
                    ? "Connecting to your instance..."
                    : "Not connected",
            style: theme.textTheme.titleLarge,
          ),
          const SizedBox(height: 12),
          if (session.connecting) const LinearProgressIndicator(),
          if (session.error != null) ...[
            const SizedBox(height: 8),
            Text(
              session.error!,
              style: TextStyle(color: theme.colorScheme.error),
            ),
          ],
          const SizedBox(height: 12),
          if (session.hosts.isNotEmpty) ...[
            Text("Responding Hosts (${session.hosts.length})",
                style: theme.textTheme.titleMedium),
            const SizedBox(height: 8),
            Expanded(
              child: ListView.builder(
                itemCount: session.hosts.length,
                itemBuilder: (context, idx) {
                  final host = session.hosts[idx];
                  return Card(
                    child: ListTile(
                      leading: const Icon(Icons.dns),
                      title: Text(host.hostId),
                      subtitle: Text("Services: ${host.services.join(', ')}"),
                      trailing: Text("v${host.version}"),
                    ),
                  );
                },
              ),
            ),
          ],
        ],
      ),
    );
  }
}
