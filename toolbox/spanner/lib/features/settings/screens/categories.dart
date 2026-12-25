import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:spanner/services/clover_state.dart';

/// Application settings screen backed by [spannerSettingsProvider].
class SettingsCategories extends ConsumerStatefulWidget {
  const SettingsCategories({super.key});

  @override
  ConsumerState<SettingsCategories> createState() => _SettingsCategoriesState();
}

class _SettingsCategoriesState extends ConsumerState<SettingsCategories> {
  final TextEditingController _endpointController = TextEditingController();
  bool _initializedEndpoint = false;

  @override
  void dispose() {
    _endpointController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final settingsAsync = ref.watch(spannerSettingsProvider);
    final savedAsync = ref.watch(savedInstancesProvider);
    final theme = Theme.of(context);

    return settingsAsync.when(
      loading: () => const Center(child: CircularProgressIndicator()),
      error: (e, _) => Center(child: Text('Failed to load settings: $e')),
      data: (settings) {
        if (!_initializedEndpoint) {
          _endpointController.text = settings.defaultEndpoint;
          _initializedEndpoint = true;
        }

        final notifier = ref.read(spannerSettingsProvider.notifier);

        return ListView(
          padding: const EdgeInsets.all(16),
          children: [
            Text('Appearance', style: theme.textTheme.titleMedium),
            const SizedBox(height: 8),
            Card(
              child: Padding(
                padding: const EdgeInsets.all(16),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      children: [
                        const Icon(Icons.brightness_6_outlined),
                        const SizedBox(width: 12),
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                'Theme Mode',
                                style: theme.textTheme.titleSmall,
                              ),
                              Text(
                                'Choose light, dark, or system theme',
                                style: theme.textTheme.bodySmall?.copyWith(
                                  color: theme.colorScheme.onSurfaceVariant,
                                ),
                              ),
                            ],
                          ),
                        ),
                      ],
                    ),
                    const SizedBox(height: 12),
                    SizedBox(
                      width: double.infinity,
                      child: SegmentedButton<String>(
                        segments: const [
                          ButtonSegment(value: 'system', label: Text('System')),
                          ButtonSegment(value: 'light', label: Text('Light')),
                          ButtonSegment(value: 'dark', label: Text('Dark')),
                        ],
                        selected: {settings.themeMode},
                        onSelectionChanged: (selection) {
                          notifier.updateSettings(
                            settings.copyWith(themeMode: selection.first),
                          );
                        },
                      ),
                    ),
                  ],
                ),
              ),
            ),
            const SizedBox(height: 16),
            Text('Zenoh Connection', style: theme.textTheme.titleMedium),
            const SizedBox(height: 8),
            Card(
              child: Padding(
                padding: const EdgeInsets.all(16),
                child: Column(
                  children: [
                    Row(
                      children: [
                        Expanded(
                          child: TextField(
                            controller: _endpointController,
                            decoration: const InputDecoration(
                              labelText: 'Default Zenoh Endpoint(s)',
                              hintText: 'tcp/localhost:6699',
                              border: OutlineInputBorder(),
                              isDense: true,
                            ),
                          ),
                        ),
                        const SizedBox(width: 12),
                        FilledButton.tonal(
                          onPressed: () {
                            notifier.updateSettings(
                              settings.copyWith(
                                defaultEndpoint:
                                    _endpointController.text.trim(),
                              ),
                            );
                            ScaffoldMessenger.of(context).showSnackBar(
                              const SnackBar(
                                content: Text('Default endpoint saved'),
                              ),
                            );
                          },
                          child: const Text('Save'),
                        ),
                      ],
                    ),
                    const SizedBox(height: 12),
                    ListTile(
                      contentPadding: EdgeInsets.zero,
                      leading: const Icon(Icons.timer_outlined),
                      title: const Text('Instance Discovery Timeout'),
                      subtitle: Text('${settings.discoveryTimeoutMs} ms'),
                      trailing: DropdownButton<int>(
                        value: settings.discoveryTimeoutMs,
                        items: const [500, 1000, 1500, 3000, 5000]
                            .map(
                              (ms) => DropdownMenuItem(
                                value: ms,
                                child: Text('$ms ms'),
                              ),
                            )
                            .toList(),
                        onChanged: (v) {
                          if (v != null) {
                            notifier.updateSettings(
                              settings.copyWith(discoveryTimeoutMs: v),
                            );
                          }
                        },
                      ),
                    ),
                  ],
                ),
              ),
            ),
            const SizedBox(height: 16),
            Text('Logging & Diagnostics', style: theme.textTheme.titleMedium),
            const SizedBox(height: 8),
            Card(
              child: Column(
                children: [
                  SwitchListTile(
                    secondary: const Icon(Icons.vertical_align_bottom),
                    title: const Text('Auto-scroll Live Logs'),
                    subtitle: const Text(
                      'Default auto-scroll state on the Overview log card',
                    ),
                    value: settings.autoScrollLogs,
                    onChanged: (v) {
                      notifier.updateSettings(
                        settings.copyWith(autoScrollLogs: v),
                      );
                    },
                  ),
                  const Divider(height: 1),
                  ListTile(
                    leading: const Icon(Icons.storage_outlined),
                    title: const Text('Max Retained Log Lines'),
                    trailing: DropdownButton<int>(
                      value: settings.maxLogLines,
                      items: const [100, 250, 500, 1000]
                          .map(
                            (n) => DropdownMenuItem(
                              value: n,
                              child: Text('$n lines'),
                            ),
                          )
                          .toList(),
                      onChanged: (v) {
                        if (v != null) {
                          notifier.updateSettings(
                            settings.copyWith(maxLogLines: v),
                          );
                        }
                      },
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: 16),
            Text('Saved Instances', style: theme.textTheme.titleMedium),
            const SizedBox(height: 8),
            Card(
              child: Padding(
                padding: const EdgeInsets.all(16),
                child: Row(
                  children: [
                    const Icon(Icons.devices_other),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            'Locally Saved CloverHub Instances',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            '${savedAsync.value?.length ?? 0} saved instance(s)',
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      onPressed: (savedAsync.value?.isEmpty ?? true)
                          ? null
                          : () async {
                              final list = [
                                ...(savedAsync.value ?? const []),
                              ];
                              for (final inst in list) {
                                await ref
                                    .read(savedInstancesProvider.notifier)
                                    .removeInstance(inst.instanceId);
                              }
                            },
                      icon: const Icon(Icons.delete_sweep_outlined),
                      label: const Text('Clear All'),
                    ),
                  ],
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}
