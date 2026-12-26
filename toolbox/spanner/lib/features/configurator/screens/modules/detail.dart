import 'dart:convert';

import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:spanner/features/configurator/components/component_emulator.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

/// Dedicated detail screen for a single module showing status, a **Simulate**
/// pane for component emulation, and an **Updates** pane separating actual
/// errors from normal status updates.
class ModuleDetailScreen extends ConsumerStatefulWidget {
  final String moduleId;

  const ModuleDetailScreen({super.key, required this.moduleId});

  @override
  ConsumerState<ModuleDetailScreen> createState() => _ModuleDetailScreenState();
}

enum _ModulePane { simulate, updates }

class _ModuleUpdateItem {
  final bool isError;
  final String title;
  final String subtitle;
  final String? timestamp;

  const _ModuleUpdateItem({
    required this.isError,
    required this.title,
    required this.subtitle,
    this.timestamp,
  });
}

class _ModuleDetailScreenState extends ConsumerState<ModuleDetailScreen> {
  final PageController _pageController = PageController();
  _ModulePane _selectedPane = _ModulePane.simulate;

  @override
  void dispose() {
    _pageController.dispose();
    super.dispose();
  }

  Future<void> _promptPin(BuildContext context) async {
    final controller = TextEditingController();
    final pin = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text('Adopt ${widget.moduleId}'),
        content: TextField(
          controller: controller,
          maxLength: 6,
          decoration: const InputDecoration(
            labelText: '6-character Pairing PIN',
            hintText: 'e.g. 123456',
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(ctx).pop(controller.text.trim()),
            child: const Text('Submit PIN'),
          ),
        ],
      ),
    );
    controller.dispose();
    if (pin != null && pin.isNotEmpty) {
      await ref
          .read(cloverSessionProvider.notifier)
          .submitModulePin(widget.moduleId, pin);
    }
  }

  bool _isErrorAlertPayload(String payloadJson) {
    try {
      final decoded = jsonDecode(payloadJson);
      if (decoded is Map<String, dynamic>) {
        final severity = decoded['severity']?.toString().toLowerCase();
        if (severity == 'critical' || severity == 'fatal' || severity == 'error') {
          return true;
        }
        final payload = decoded['payload'];
        if (payload is Map<String, dynamic> && payload.containsKey('ActuatorFault')) {
          return true;
        }
      }
    } catch (_) {
      // Fall back to substring check if non-JSON.
    }
    final lower = payloadJson.toLowerCase();
    return lower.contains('fault') || lower.contains('fatal');
  }

  List<_ModuleUpdateItem> _buildUpdates(
    ModuleSummary mod,
    List<ComponentSummary> details,
    CloverSessionState session,
  ) {
    final items = <_ModuleUpdateItem>[];
    final ids = <String>{mod.id, ...details.map((c) => c.id)};

    for (final a in session.alerts) {
      if (!ids.any((id) => a.keyExpr.contains(id))) continue;
      final isErr = _isErrorAlertPayload(a.payloadJson);
      items.add(_ModuleUpdateItem(
        isError: isErr,
        title: a.keyExpr,
        subtitle: a.payloadJson,
      ));
    }

    for (final log in session.logs) {
      final matchesModule = ids.any(
        (id) => log.target.contains(id) || log.message.contains(id),
      );
      if (!matchesModule) continue;
      final level = log.level.toUpperCase();
      final isErr = level == 'ERROR';
      items.add(_ModuleUpdateItem(
        isError: isErr,
        title: '${log.level} • ${log.target}',
        subtitle: log.message,
        timestamp: log.timestamp,
      ));
    }

    return items;
  }

  Widget _buildSimulatePane(
    BuildContext context,
    ModuleSummary mod,
    List<ComponentSummary> details,
  ) {
    final theme = Theme.of(context);
    return ListView(
      padding: const EdgeInsets.only(bottom: 16),
      children: [
        Text(
          'Simulate (${details.length})',
          style: theme.textTheme.titleMedium,
        ),
        const SizedBox(height: 8),
        if (details.isEmpty)
          const Card(
            child: ListTile(
              title: Text('No components reported for this module.'),
            ),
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
    );
  }

  Widget _buildUpdatesPane(
    BuildContext context,
    List<_ModuleUpdateItem> updates,
  ) {
    final theme = Theme.of(context);
    final errors = updates.where((u) => u.isError).toList();
    final statuses = updates.where((u) => !u.isError).toList();

    return ListView(
      padding: const EdgeInsets.only(bottom: 16),
      children: [
        Text('Updates (${updates.length})', style: theme.textTheme.titleMedium),
        const SizedBox(height: 8),
        if (updates.isEmpty)
          const Card(
            child: ListTile(
              leading: Icon(Icons.notifications_none),
              title: Text('No updates or errors yet'),
              subtitle: Text(
                'Live component alerts and module events will appear here.',
              ),
            ),
          ),
        if (errors.isNotEmpty) ...[
          Text(
            'Errors (${errors.length})',
            style: theme.textTheme.labelLarge?.copyWith(
              color: theme.colorScheme.error,
              fontWeight: FontWeight.bold,
            ),
          ),
          const SizedBox(height: 4),
          ...errors.take(25).map(
                (u) => Card(
                  color: theme.colorScheme.errorContainer,
                  child: ListTile(
                    dense: true,
                    leading: Icon(
                      Icons.error_outline,
                      color: theme.colorScheme.onErrorContainer,
                    ),
                    title: Text(
                      u.title,
                      style: TextStyle(color: theme.colorScheme.onErrorContainer),
                    ),
                    subtitle: Text(
                      u.subtitle,
                      style: TextStyle(color: theme.colorScheme.onErrorContainer),
                    ),
                  ),
                ),
              ),
          const SizedBox(height: 12),
        ],
        if (statuses.isNotEmpty) ...[
          Text(
            'Status Updates (${statuses.length})',
            style: theme.textTheme.labelLarge?.copyWith(
              color: theme.colorScheme.primary,
              fontWeight: FontWeight.bold,
            ),
          ),
          const SizedBox(height: 4),
          ...statuses.take(25).map(
                (u) => Card(
                  child: ListTile(
                    dense: true,
                    leading: Icon(
                      Icons.info_outline,
                      color: theme.colorScheme.primary,
                    ),
                    title: Text(u.title),
                    subtitle: Text(u.subtitle),
                  ),
                ),
              ),
        ],
      ],
    );
  }

  Future<void> _renameModule(ModuleSummary mod) async {
    final ctrl = TextEditingController(text: mod.customName ?? mod.moduleName);
    final nextName = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Rename Module'),
        content: TextField(
          controller: ctrl,
          autofocus: true,
          decoration: const InputDecoration(
            labelText: 'Custom Pretty Name',
            border: OutlineInputBorder(),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(ctx).pop(ctrl.text.trim()),
            child: const Text('Save'),
          ),
        ],
      ),
    );
    if (nextName == null || nextName.isEmpty) return;
    try {
      await frbRenameModule(moduleId: mod.id, customName: nextName);
      await ref.read(cloverSessionProvider.notifier).refreshModules();
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Failed to rename module: $e')),
      );
    }
  }

  Future<void> _removeModule(ModuleSummary mod) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Remove Module?'),
        content: Text(
          'Remove "${mod.customName ?? mod.moduleName}" (${mod.id}) from Warehouse configuration?',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(ctx).pop(true),
            child: const Text('Remove'),
          ),
        ],
      ),
    );
    if (confirmed != true) return;
    try {
      await frbRemoveModule(moduleId: mod.id);
      await ref.read(cloverSessionProvider.notifier).refreshModules();
      if (mounted && context.canPop()) context.pop();
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Failed to remove module: $e')),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final session = ref.watch(cloverSessionProvider);
    final theme = Theme.of(context);
    final mod = session.modules.where((m) => m.id == widget.moduleId).firstOrNull;

    if (mod == null) {
      return Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            TextButton.icon(
              onPressed: () => context.pop(),
              icon: const Icon(Icons.arrow_back),
              label: const Text('Back'),
            ),
            const SizedBox(height: 16),
            Text(
              'Module "${widget.moduleId}" not found.',
              style: theme.textTheme.titleLarge,
            ),
          ],
        ),
      );
    }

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

    final updates = _buildUpdates(mod, details, session);
    final errorCount = updates.where((u) => u.isError).length;

    final isMobile = MediaQuery.sizeOf(context).width < 840;
    final pinButton = FilledButton.tonal(
      onPressed: () => _promptPin(context),
      child: Text(mod.initialized ? 'Update PIN' : 'Adopt / Enter PIN'),
    );
    final refreshButton = IconButton(
      icon: const Icon(Icons.refresh),
      tooltip: 'Refresh modules',
      onPressed: () =>
          ref.read(cloverSessionProvider.notifier).refreshModules(),
    );

    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (isMobile) ...[
            Row(
              children: [
                if (context.canPop())
                  IconButton(
                    icon: const Icon(Icons.arrow_back),
                    onPressed: () => context.pop(),
                    tooltip: 'Back',
                  ),
                const Spacer(),
                IconButton(
                  icon: const Icon(Icons.edit_outlined),
                  tooltip: 'Rename Module',
                  onPressed: session.connected ? () => _renameModule(mod) : null,
                ),
                IconButton(
                  icon: const Icon(Icons.delete_outline),
                  tooltip: 'Remove Module',
                  onPressed: session.connected ? () => _removeModule(mod) : null,
                ),
                pinButton,
                const SizedBox(width: 8),
                refreshButton,
              ],
            ),
            const SizedBox(height: 8),
            Text(
              mod.customName ?? mod.moduleName,
              style: theme.textTheme.titleLarge,
            ),
          ] else
            Row(
              children: [
                Expanded(
                  child: Text(
                    mod.customName ?? mod.moduleName,
                    style: theme.textTheme.titleLarge,
                  ),
                ),
                IconButton(
                  icon: const Icon(Icons.edit_outlined),
                  tooltip: 'Rename Module',
                  onPressed: session.connected ? () => _renameModule(mod) : null,
                ),
                IconButton(
                  icon: const Icon(Icons.delete_outline),
                  tooltip: 'Remove Module',
                  onPressed: session.connected ? () => _removeModule(mod) : null,
                ),
                pinButton,
                const SizedBox(width: 8),
                refreshButton,
              ],
            ),
          const SizedBox(height: 12),
          Card(
            child: ListTile(
              leading: Icon(
                mod.initialized ? Icons.check_circle : Icons.pending,
                color: mod.initialized ? Colors.green : Colors.orange,
              ),
              title: Text(
                mod.initialized ? 'Initialized & Online' : 'Pending / Uninitialized',
              ),
              subtitle: Text(
                'Connection: ${mod.connectionType}\nRegistered by: ${mod.registeredBy}',
              ),
            ),
          ),
          const SizedBox(height: 12),
          Expanded(
            child: LayoutBuilder(
              builder: (context, constraints) {
                final isWide = constraints.maxWidth >= 720;
                if (isWide) {
                  return Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(child: _buildSimulatePane(context, mod, details)),
                      const SizedBox(width: 16),
                      Expanded(child: _buildUpdatesPane(context, updates)),
                    ],
                  );
                }

                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    SegmentedButton<_ModulePane>(
                      segments: [
                        const ButtonSegment<_ModulePane>(
                          value: _ModulePane.simulate,
                          icon: Icon(Icons.tune),
                          label: Text('Simulate'),
                        ),
                        ButtonSegment<_ModulePane>(
                          value: _ModulePane.updates,
                          icon: Icon(
                            errorCount > 0 ? Icons.error_outline : Icons.history,
                          ),
                          label: Text(
                            errorCount > 0
                                ? 'Updates ($errorCount err)'
                                : 'Updates (${updates.length})',
                          ),
                        ),
                      ],
                      selected: {_selectedPane},
                      onSelectionChanged: (sel) {
                        final target = sel.first;
                        setState(() => _selectedPane = target);
                        _pageController.animateToPage(
                          target == _ModulePane.simulate ? 0 : 1,
                          duration: const Duration(milliseconds: 220),
                          curve: Curves.easeOutCubic,
                        );
                      },
                    ),
                    const SizedBox(height: 12),
                    Expanded(
                      child: PageView(
                        controller: _pageController,
                        onPageChanged: (idx) {
                          setState(() {
                            _selectedPane = idx == 0
                                ? _ModulePane.simulate
                                : _ModulePane.updates;
                          });
                        },
                        children: [
                          _buildSimulatePane(context, mod, details),
                          _buildUpdatesPane(context, updates),
                        ],
                      ),
                    ),
                  ],
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}
