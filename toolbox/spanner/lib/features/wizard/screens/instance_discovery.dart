import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

/// Wizard step that discovers CloverHub instances over Zenoh or connects manually.
class WizardInstanceDiscovery extends ConsumerStatefulWidget {
  const WizardInstanceDiscovery({super.key});

  @override
  ConsumerState<WizardInstanceDiscovery> createState() =>
      _WizardInstanceDiscoveryState();
}

class _WizardInstanceDiscoveryState
    extends ConsumerState<WizardInstanceDiscovery> {
  final _endpointController = TextEditingController(text: 'tcp/localhost:6699');
  final _manualIdController = TextEditingController();
  bool _scanning = false;
  String? _error;
  List<DiscoveredInstance> _discovered = const [];

  @override
  void initState() {
    super.initState();
    _scan();
  }

  @override
  void dispose() {
    _endpointController.dispose();
    _manualIdController.dispose();
    super.dispose();
  }

  List<String> _parseEndpoints() {
    final raw = _endpointController.text.trim();
    if (raw.isEmpty) return const [];
    return raw
        .split(',')
        .map((e) => e.trim())
        .where((e) => e.isNotEmpty)
        .toList();
  }

  Future<void> _scan() async {
    setState(() {
      _scanning = true;
      _error = null;
    });
    try {
      final results = await frbDiscoverInstances(
        endpoints: _parseEndpoints(),
        timeoutMs: BigInt.from(1500),
      );
      if (mounted) {
        setState(() {
          _discovered = results;
          _scanning = false;
        });
      }
    } catch (e) {
      if (mounted) {
        setState(() {
          _error = e.toString();
          _scanning = false;
        });
      }
    }
  }

  Future<void> _connectAndSave({
    required String instanceId,
    String? label,
  }) async {
    final endpoints = _parseEndpoints();
    await ref.read(savedInstancesProvider.notifier).saveInstance(
          SavedInstance(
            instanceId: instanceId,
            label: (label != null && label.isNotEmpty) ? label : instanceId,
            endpoints: endpoints,
          ),
        );
    final ok = await ref.read(cloverSessionProvider.notifier).connect(
          instanceId: instanceId,
          endpoints: endpoints,
        );
    if (mounted && ok) {
      context.push('/configurator/$instanceId');
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            "Searching for Instances",
            style: theme.textTheme.titleLarge,
          ),
          const SizedBox(height: 4),
          const Text(
            "Power on your instance, or enter a Zenoh endpoint (leave blank for local scouting).",
          ),
          const SizedBox(height: 16),
          Row(
            children: [
              Expanded(
                child: TextField(
                  controller: _endpointController,
                  decoration: const InputDecoration(
                    labelText: "Zenoh Endpoint(s)",
                    hintText: "tcp/localhost:6699 (comma-separated)",
                    border: OutlineInputBorder(),
                    isDense: true,
                  ),
                ),
              ),
              const SizedBox(width: 12),
              FilledButton.icon(
                onPressed: _scanning ? null : _scan,
                icon: _scanning
                    ? const SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      )
                    : const Icon(Icons.radar),
                label: Text(_scanning ? "Scanning..." : "Scan"),
              ),
            ],
          ),
          if (_error != null) ...[
            const SizedBox(height: 8),
            Text(_error!, style: TextStyle(color: theme.colorScheme.error)),
          ],
          const SizedBox(height: 16),
          Expanded(
            child: _discovered.isEmpty
                ? Center(
                    child: Text(
                      _scanning
                          ? "Querying com/reboot-codes/clover/hub/*/status..."
                          : "No instances responded yet. You can also connect by Instance ID below.",
                      style: const TextStyle(color: Colors.grey),
                    ),
                  )
                : ListView.builder(
                    itemCount: _discovered.length,
                    itemBuilder: (context, index) {
                      final inst = _discovered[index];
                      final title = inst.instanceName ?? inst.instanceId;
                      return Card(
                        child: ListTile(
                          leading: const Icon(Icons.hub),
                          title: Text(title),
                          subtitle: Text(
                            "${inst.instanceId} • ${inst.hosts.length} host(s)",
                          ),
                          trailing: FilledButton(
                            onPressed: () => _connectAndSave(
                              instanceId: inst.instanceId,
                              label: inst.instanceName,
                            ),
                            child: const Text("Connect"),
                          ),
                        ),
                      );
                    },
                  ),
          ),
          const Divider(),
          Row(
            children: [
              Expanded(
                child: TextField(
                  controller: _manualIdController,
                  decoration: const InputDecoration(
                    labelText: "Manual Instance UUID",
                    hintText: "Paste instance_id from config.json",
                    border: OutlineInputBorder(),
                    isDense: true,
                  ),
                ),
              ),
              const SizedBox(width: 12),
              OutlinedButton(
                onPressed: () {
                  final id = _manualIdController.text.trim();
                  if (id.isNotEmpty) {
                    _connectAndSave(instanceId: id);
                  }
                },
                child: const Text("Connect Manually"),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
