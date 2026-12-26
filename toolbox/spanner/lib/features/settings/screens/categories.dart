import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:spanner/features/configurator/screens/repos/detail.dart';
import 'package:spanner/features/configurator/screens/repos/repo_list.dart';
import 'package:spanner/services/clover_state.dart';

class _SettingsCategoryMeta {
  final String id;
  final String title;
  final String subtitle;
  final IconData icon;
  final Color color;

  const _SettingsCategoryMeta({
    required this.id,
    required this.title,
    required this.subtitle,
    required this.icon,
    required this.color,
  });
}

const List<_SettingsCategoryMeta> _settingsCategories = [
  _SettingsCategoryMeta(
    id: 'appearance',
    title: 'Appearance',
    subtitle: 'Theme mode and visual preferences',
    icon: Icons.palette_outlined,
    color: Colors.teal,
  ),
  _SettingsCategoryMeta(
    id: 'connection',
    title: 'Connection',
    subtitle: 'Default Zenoh endpoint and discovery timeout',
    icon: Icons.wifi,
    color: Colors.indigo,
  ),
  _SettingsCategoryMeta(
    id: 'logging',
    title: 'Logging & Diagnostics',
    subtitle: 'Auto-scroll logs and buffer retention',
    icon: Icons.receipt_long_outlined,
    color: Colors.deepOrange,
  ),
  _SettingsCategoryMeta(
    id: 'instances',
    title: 'Saved Instances',
    subtitle: 'Locally saved CloverHub instances',
    icon: Icons.devices_other,
    color: Colors.purple,
  ),
  _SettingsCategoryMeta(
    id: 'repos',
    title: 'Repositories',
    subtitle: 'Manage Warehouse package & gesture repositories',
    icon: Icons.cloud_outlined,
    color: Colors.green,
  ),
];

class _SettingsSelectedCategoryNotifier extends Notifier<String?> {
  @override
  String? build() => null;
  void set(String? value) => state = value;
}

class _SettingsSelectedRepoNotifier extends Notifier<String?> {
  @override
  String? build() => null;
  void set(String? value) => state = value;
}

/// Selected category id inside [SettingsMasterDetailShell].
final settingsSelectedCategoryProvider =
    NotifierProvider<_SettingsSelectedCategoryNotifier, String?>(
      _SettingsSelectedCategoryNotifier.new,
    );

/// Selected repository id inside Settings' Repositories sub-page.
final settingsSelectedRepoProvider =
    NotifierProvider<_SettingsSelectedRepoNotifier, String?>(
      _SettingsSelectedRepoNotifier.new,
    );

/// Responsive Master-Detail shell for Spanner Settings, matching Modules.
///
/// Manages category and repository sub-page selection via Riverpod so `/settings`
/// stays a single pushed route on top of the originating page's navigation stack.
class SettingsMasterDetailShell extends ConsumerStatefulWidget {
  const SettingsMasterDetailShell({super.key});

  @override
  ConsumerState<SettingsMasterDetailShell> createState() =>
      _SettingsMasterDetailShellState();
}

class _SettingsMasterDetailShellState
    extends ConsumerState<SettingsMasterDetailShell> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      ref.read(settingsSelectedCategoryProvider.notifier).set(null);
      ref.read(settingsSelectedRepoProvider.notifier).set(null);
    });
  }

  void _selectCategory(String id) {
    ref.read(settingsSelectedCategoryProvider.notifier).set(id);
    ref.read(settingsSelectedRepoProvider.notifier).set(null);
  }

  Widget _buildDetailPane(String? selectedCategoryId, String? selectedRepoId) {
    if (selectedCategoryId == null) {
      return const Center(
        child: Text(
          'Select a settings category.',
          style: TextStyle(color: Colors.grey),
        ),
      );
    }
    if (selectedCategoryId == 'repos' && selectedRepoId != null) {
      return RepoDetailScreen(
        repoId: selectedRepoId,
        onBack: () => ref.read(settingsSelectedRepoProvider.notifier).set(null),
      );
    }
    return SettingsCategoryDetailScreen(
      categoryId: selectedCategoryId,
      onBack: () {
        ref.read(settingsSelectedCategoryProvider.notifier).set(null);
        ref.read(settingsSelectedRepoProvider.notifier).set(null);
      },
      onSelectRepo: (repoId) =>
          ref.read(settingsSelectedRepoProvider.notifier).set(repoId),
    );
  }

  @override
  Widget build(BuildContext context) {
    final selectedCategoryId = ref.watch(settingsSelectedCategoryProvider);
    final selectedRepoId = ref.watch(settingsSelectedRepoProvider);

    return LayoutBuilder(
      builder: (context, constraints) {
        if (constraints.maxWidth >= 840) {
          return Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SizedBox(
                width: 360,
                child: SettingsCategories(
                  selectedCategoryId: selectedCategoryId,
                  onSelectCategory: _selectCategory,
                ),
              ),
              const VerticalDivider(width: 1, indent: 16, endIndent: 16),
              Expanded(
                child: _buildDetailPane(selectedCategoryId, selectedRepoId),
              ),
            ],
          );
        }
        if (selectedCategoryId != null) {
          return _buildDetailPane(selectedCategoryId, selectedRepoId);
        }
        return SettingsCategories(
          selectedCategoryId: selectedCategoryId,
          onSelectCategory: _selectCategory,
        );
      },
    );
  }
}

/// Android-Settings-style searchable category list.
class SettingsCategories extends StatefulWidget {
  final String? selectedCategoryId;
  final ValueChanged<String> onSelectCategory;

  const SettingsCategories({
    super.key,
    this.selectedCategoryId,
    required this.onSelectCategory,
  });

  @override
  State<SettingsCategories> createState() => _SettingsCategoriesState();
}

class _SettingsCategoriesState extends State<SettingsCategories> {
  String _search = '';

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final query = _search.trim().toLowerCase();
    final filtered = query.isEmpty
        ? _settingsCategories
        : _settingsCategories
              .where(
                (c) =>
                    c.title.toLowerCase().contains(query) ||
                    c.subtitle.toLowerCase().contains(query),
              )
              .toList();

    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          TextField(
            decoration: InputDecoration(
              prefixIcon: const Icon(Icons.search),
              hintText: 'Search settings',
              border: OutlineInputBorder(
                borderRadius: BorderRadius.circular(28),
              ),
              isDense: true,
            ),
            onChanged: (v) => setState(() => _search = v),
          ),
          const SizedBox(height: 12),
          Expanded(
            child: filtered.isEmpty
                ? const Center(
                    child: Text(
                      'No matching settings categories.',
                      style: TextStyle(color: Colors.grey),
                    ),
                  )
                : ListView.separated(
                    itemCount: filtered.length,
                    separatorBuilder: (_, _) => const SizedBox(height: 4),
                    itemBuilder: (context, index) {
                      final category = filtered[index];
                      final isSelected =
                          widget.selectedCategoryId == category.id;
                      return Material(
                        color: isSelected
                            ? theme.colorScheme.secondaryContainer
                            : Colors.transparent,
                        borderRadius: BorderRadius.circular(16),
                        child: ListTile(
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(16),
                          ),
                          selected: isSelected,
                          leading: CircleAvatar(
                            backgroundColor: category.color.withValues(
                              alpha: 0.16,
                            ),
                            foregroundColor: category.color,
                            child: Icon(category.icon),
                          ),
                          title: Text(
                            category.title,
                            style: theme.textTheme.titleMedium?.copyWith(
                              fontWeight: FontWeight.w500,
                            ),
                          ),
                          subtitle: Text(
                            category.subtitle,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          onTap: () => widget.onSelectCategory(category.id),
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

/// Detail screen for a single Settings category (`appearance`, `connection`,
/// `logging`, `instances`, or `repos`).
class SettingsCategoryDetailScreen extends ConsumerStatefulWidget {
  final String categoryId;
  final VoidCallback onBack;
  final ValueChanged<String> onSelectRepo;

  const SettingsCategoryDetailScreen({
    super.key,
    required this.categoryId,
    required this.onBack,
    required this.onSelectRepo,
  });

  @override
  ConsumerState<SettingsCategoryDetailScreen> createState() =>
      _SettingsCategoryDetailScreenState();
}

class _SettingsCategoryDetailScreenState
    extends ConsumerState<SettingsCategoryDetailScreen> {
  final TextEditingController _endpointController = TextEditingController();
  bool _initializedEndpoint = false;

  @override
  void dispose() {
    _endpointController.dispose();
    super.dispose();
  }

  Widget _buildHeader(BuildContext context, String title) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Row(children: [Text(title, style: theme.textTheme.headlineSmall)]),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    if (widget.categoryId == 'repos') {
      final session = ref.watch(cloverSessionProvider);
      final isWide = MediaQuery.sizeOf(context).width >= 840;
      if (!session.connected) {
        return ListView(
          padding: const EdgeInsets.all(16),
          children: [
            _buildHeader(context, 'Repositories'),
            const Card(
              child: Padding(
                padding: EdgeInsets.all(20),
                child: Row(
                  children: [
                    Icon(Icons.cloud_off_outlined, color: Colors.grey),
                    SizedBox(width: 12),
                    Expanded(
                      child: Text(
                        'Connect to a CloverHub instance to view and manage Warehouse repositories.',
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ],
        );
      }

      if (!isWide) {
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(8, 8, 16, 0),
              child: Row(
                children: [
                  IconButton(
                    icon: const Icon(Icons.arrow_back),
                    tooltip: 'Back to Settings',
                    onPressed: widget.onBack,
                  ),
                  Text('Repositories', style: theme.textTheme.titleLarge),
                ],
              ),
            ),
            Expanded(child: RepoList(onSelectRepo: widget.onSelectRepo)),
          ],
        );
      }
      return RepoList(onSelectRepo: widget.onSelectRepo);
    }

    final settingsAsync = ref.watch(spannerSettingsProvider);
    final savedAsync = ref.watch(savedInstancesProvider);

    return settingsAsync.when(
      loading: () => const Center(child: CircularProgressIndicator()),
      error: (e, _) => Center(child: Text('Failed to load settings: $e')),
      data: (settings) {
        if (!_initializedEndpoint) {
          _endpointController.text = settings.defaultEndpoint;
          _initializedEndpoint = true;
        }
        final notifier = ref.read(spannerSettingsProvider.notifier);

        switch (widget.categoryId) {
          case 'appearance':
            return ListView(
              padding: const EdgeInsets.all(16),
              children: [
                _buildHeader(context, 'Appearance'),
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
                              ButtonSegment(
                                value: 'system',
                                label: Text('System'),
                              ),
                              ButtonSegment(
                                value: 'light',
                                label: Text('Light'),
                              ),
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
                const SizedBox(height: 12),
                Card(
                  child: Padding(
                    padding: const EdgeInsets.all(16),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Row(
                          children: [
                            const Icon(Icons.palette_outlined),
                            const SizedBox(width: 12),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text(
                                    'System Theme Preset',
                                    style: theme.textTheme.titleSmall,
                                  ),
                                  Text(
                                    'Derived from core/themes/ Polaris palettes',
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
                        Wrap(
                          spacing: 8,
                          runSpacing: 8,
                          children: [
                            for (final preset in (ref
                                    .watch(systemThemesProvider)
                                    .value ??
                                bundledSystemThemes))
                              ChoiceChip(
                                avatar: CircleAvatar(
                                  backgroundColor: Color(preset.primaryArgb),
                                  radius: 8,
                                ),
                                label: Text(preset.name),
                                selected: settings.selectedThemeId == preset.id,
                                onSelected: (_) {
                                  notifier.updateSettings(
                                    settings.copyWith(selectedThemeId: preset.id),
                                  );
                                },
                              ),
                          ],
                        ),
                      ],
                    ),
                  ),
                ),
              ],
            );

          case 'connection':
            return ListView(
              padding: const EdgeInsets.all(16),
              children: [
                _buildHeader(context, 'Connection'),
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
                                    defaultEndpoint: _endpointController.text
                                        .trim(),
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
              ],
            );

          case 'logging':
            return ListView(
              padding: const EdgeInsets.all(16),
              children: [
                _buildHeader(context, 'Logging & Diagnostics'),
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
              ],
            );

          case 'instances':
            return ListView(
              padding: const EdgeInsets.all(16),
              children: [
                _buildHeader(context, 'Saved Instances'),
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

          default:
            return Center(
              child: Text(
                'Unknown settings category "${widget.categoryId}".',
                style: const TextStyle(color: Colors.grey),
              ),
            );
        }
      },
    );
  }
}
