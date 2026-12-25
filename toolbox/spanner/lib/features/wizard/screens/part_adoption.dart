import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:spanner/services/clover_state.dart';

/// Wizard step for pairing/adopting pending hardware modules via 6-digit PINs.
class WizardPartAdoption extends ConsumerWidget {
  const WizardPartAdoption({super.key});

  Future<void> _promptPin(
    BuildContext context,
    WidgetRef ref,
    String moduleId,
  ) async {
    final controller = TextEditingController();
    final pin = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text("Adopt $moduleId"),
        content: TextField(
          controller: controller,
          maxLength: 6,
          decoration: const InputDecoration(
            labelText: "6-character Pairing PIN",
            hintText: "e.g. 123456",
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(),
            child: const Text("Cancel"),
          ),
          FilledButton(
            onPressed: () => Navigator.of(ctx).pop(controller.text.trim()),
            child: const Text("Submit PIN"),
          ),
        ],
      ),
    );
    controller.dispose();
    if (pin != null && pin.isNotEmpty) {
      await ref.read(cloverSessionProvider.notifier).submitModulePin(moduleId, pin);
    }
  }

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
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      "Adopt your new Modules",
                      style: theme.textTheme.titleLarge,
                    ),
                    const Text(
                      "Each module may have a pairing PIN. Submit PINs for pending modules below.",
                    ),
                  ],
                ),
              ),
              IconButton(
                onPressed: session.connected
                    ? () => ref.read(cloverSessionProvider.notifier).refreshModules()
                    : null,
                icon: const Icon(Icons.refresh),
                tooltip: "Refresh modules",
              ),
            ],
          ),
          const SizedBox(height: 16),
          Expanded(
            child: session.modules.isEmpty
                ? const Center(
                    child: Text(
                      "No modules reported yet. Connect to an instance first.",
                      style: TextStyle(color: Colors.grey),
                    ),
                  )
                : ListView.builder(
                    itemCount: session.modules.length,
                    itemBuilder: (context, idx) {
                      final mod = session.modules[idx];
                      return Card(
                        child: ListTile(
                          leading: Icon(
                            mod.initialized
                                ? Icons.check_circle
                                : Icons.pending_actions,
                            color: mod.initialized
                                ? Colors.green
                                : Colors.orange,
                          ),
                          title: Text(mod.customName ?? mod.moduleName),
                          subtitle: Text(
                            "${mod.id} • ${mod.connectionType} • ${mod.initialized ? 'Adopted' : 'Pending'}",
                          ),
                          trailing: FilledButton.tonal(
                            onPressed: () => _promptPin(context, ref, mod.id),
                            child: Text(mod.initialized ? "Update PIN" : "Enter PIN"),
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
