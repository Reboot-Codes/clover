import 'dart:convert';

import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:sliver_dashboard/sliver_dashboard.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

/// Movable, resizable Configurator Overview powered by `sliver_dashboard`.
class ConfiguratorOverview extends ConsumerStatefulWidget {
  const ConfiguratorOverview({super.key});

  @override
  ConsumerState<ConfiguratorOverview> createState() =>
      _ConfiguratorOverviewState();
}

class _ConfiguratorOverviewState extends ConsumerState<ConfiguratorOverview> {
  late final DashboardController _dashboardController;
  final ScrollController _logScrollController = ScrollController();
  bool _autoScrollLogs = true;
  bool _programmaticScroll = false;
  int _lastLogCount = 0;
  bool _restoredSavedLayout = false;
  List<Map<String, dynamic>> _fusionDomains = const [];
  bool _loadingDomains = false;

  void _tryRestoreLayout(List<Map<String, dynamic>>? saved) {
    if (_restoredSavedLayout || saved == null || saved.isEmpty) return;
    _restoredSavedLayout = true;
    try {
      _dashboardController.importLayout(saved);
    } catch (_) {}
  }

  void _persistLayout() {
    final current = ref.read(spannerSettingsProvider).value;
    if (current == null) return;
    ref.read(spannerSettingsProvider.notifier).updateSettings(
          current.copyWith(
            overviewDashboardLayout: _dashboardController.exportLayout(),
          ),
        );
  }

  @override
  void initState() {
    super.initState();
    final initialAutoScroll =
        ref.read(spannerSettingsProvider).value?.autoScrollLogs ?? true;
    _autoScrollLogs = initialAutoScroll;

    _dashboardController = DashboardController(
      initialSlotCount: 12,
      initialLayout: const [
        LayoutItem(id: 'body_areas', x: 0, y: 0, w: 6, h: 4, minW: 3, minH: 3),
        LayoutItem(id: 'estop', x: 6, y: 0, w: 3, h: 2, minW: 2, minH: 2),
        LayoutItem(
          id: 'power_connectivity',
          x: 9,
          y: 0,
          w: 3,
          h: 2,
          minW: 3,
          minH: 2,
        ),
        LayoutItem(
          id: 'quick_gestures',
          x: 6,
          y: 2,
          w: 6,
          h: 2,
          minW: 3,
          minH: 2,
        ),
        LayoutItem(
          id: 'gesture_stack',
          x: 0,
          y: 4,
          w: 5,
          h: 4,
          minW: 3,
          minH: 3,
        ),
        LayoutItem(id: 'logs', x: 5, y: 4, w: 7, h: 4, minW: 4, minH: 3),
        LayoutItem(
          id: 'fusion_domains',
          x: 0,
          y: 8,
          w: 6,
          h: 3,
          minW: 3,
          minH: 2,
        ),
      ],
    );
    _dashboardController.isEditing.value = ref.read(dashboardEditModeProvider);
    _tryRestoreLayout(
      ref.read(spannerSettingsProvider).value?.overviewDashboardLayout,
    );
    _loadFusionDomains();
  }

  Future<void> _loadFusionDomains() async {
    if (_loadingDomains) return;
    setState(() => _loadingDomains = true);
    try {
      final list = await frbListSensorFusionResponses();
      final domains = <Map<String, dynamic>>[];
      for (final entry in list) {
        if (!entry.id.startsWith('domain:')) continue;
        try {
          final parsed = jsonDecode(entry.jsonValue);
          if (parsed is Map<String, dynamic>) {
            domains.add({
              '_entryId': entry.id,
              'enabled': true,
              ...parsed,
            });
          }
        } catch (_) {}
      }
      if (!mounted) return;
      setState(() {
        _fusionDomains = domains;
        _loadingDomains = false;
      });
    } catch (_) {
      if (!mounted) return;
      setState(() => _loadingDomains = false);
    }
  }

  Future<void> _toggleFusionDomain(
    Map<String, dynamic> domain,
    bool enabled,
    CloverSessionState session,
  ) async {
    final entryId = domain['_entryId']?.toString();
    if (entryId == null) return;
    final updated = Map<String, dynamic>.from(domain)
      ..remove('_entryId')
      ..['enabled'] = enabled;

    setState(() {
      _fusionDomains = _fusionDomains
          .map(
            (d) => d['_entryId'] == entryId ? {'_entryId': entryId, ...updated} : d,
          )
          .toList();
    });

    try {
      await frbUpsertSensorFusionResponse(
        id: entryId,
        jsonValue: jsonEncode(updated),
      );
      if (!enabled) {
        final gestures = updated['gestures'];
        if (gestures is List) {
          for (final g in gestures) {
            final gid = (g is Map ? g['gestureId'] : null)?.toString();
            final activeNames = {
              ...?session.activeGestures?.foreground,
              ...?session.activeGestures?.background,
            };
            if (gid != null && gid.isNotEmpty && activeNames.contains(gid)) {
              await ref.read(cloverSessionProvider.notifier).sendGestureUpdate(
                    GestureUpdateCommand.end(name: gid),
                  );
            }
          }
        }
      }
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Failed to update domain: $e')),
      );
    }
  }

  void _scrollLogsToBottom() {
    if (_logScrollController.hasClients) {
      _programmaticScroll = true;
      _logScrollController.jumpTo(
        _logScrollController.position.maxScrollExtent,
      );
      _programmaticScroll = false;
    }
  }

  @override
  void dispose() {
    _logScrollController.dispose();
    _dashboardController.dispose();
    super.dispose();
  }

  Widget _cardShell({
    required String title,
    required IconData icon,
    required Widget child,
    List<Widget> actions = const [],
  }) {
    final theme = Theme.of(context);
    return Card(
      margin: EdgeInsets.zero,
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            color: theme.colorScheme.surfaceContainerHighest,
            child: Row(
              children: [
                Icon(icon, size: 18),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    title,
                    style: theme.textTheme.titleSmall?.copyWith(
                      fontWeight: FontWeight.bold,
                    ),
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                ...actions,
              ],
            ),
          ),
          Expanded(
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: child,
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildBodyAreasCard(CloverSessionState session) {
    final totalModules = session.modules.length;
    final onlineModules = session.modules.where((m) => m.initialized).length;
    final alertCount = session.alerts.length;
    return _cardShell(
      title: 'Body Areas & System Status',
      icon: Icons.accessibility_new,
      actions: [
        IconButton(
          icon: const Icon(Icons.refresh, size: 18),
          tooltip: 'Refresh',
          onPressed: session.connected
              ? () => ref.read(cloverSessionProvider.notifier).refreshAll()
              : null,
        ),
      ],
      child: ListView(
        children: [
          _statusTile(
            label: 'Modules Online',
            value: '$onlineModules / $totalModules',
            color: onlineModules == totalModules && totalModules > 0
                ? Colors.green
                : Colors.orange,
          ),
          _statusTile(
            label: 'Active Alerts',
            value: '$alertCount',
            color: alertCount > 0 ? Colors.red : Colors.green,
          ),
          const Divider(),
          if (session.modules.isEmpty)
            const Text(
              'No modules registered yet.',
              style: TextStyle(color: Colors.grey),
            )
          else
            ...session.modules.map(
              (m) => ListTile(
                dense: true,
                contentPadding: EdgeInsets.zero,
                leading: Icon(
                  m.initialized ? Icons.check_circle : Icons.warning_amber,
                  color: m.initialized ? Colors.green : Colors.orange,
                  size: 18,
                ),
                title: Text(m.customName ?? m.moduleName),
                subtitle: Text('${m.components.length} component(s) • ${m.connectionType}'),
                trailing: const Icon(Icons.chevron_right, size: 18),
                onTap: session.instanceId != null
                    ? () => context.go(
                          '/configurator/${session.instanceId}/modules/${m.id}',
                        )
                    : null,
              ),
            ),
        ],
      ),
    );
  }

  Widget _statusTile({
    required String label,
    required String value,
    required Color color,
  }) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Row(
        children: [
          Container(
            width: 10,
            height: 10,
            decoration: BoxDecoration(color: color, shape: BoxShape.circle),
          ),
          const SizedBox(width: 8),
          Expanded(child: Text(label)),
          Text(value, style: const TextStyle(fontWeight: FontWeight.bold)),
        ],
      ),
    );
  }

  Widget _buildEstopCard(CloverSessionState session) {
    return _cardShell(
      title: 'Emergency Stop',
      icon: Icons.emergency,
      child: Center(
        child: SizedBox.expand(
          child: FilledButton.icon(
            style: FilledButton.styleFrom(
              backgroundColor: Colors.red.shade700,
              foregroundColor: Colors.white,
              shape: RoundedRectangleBorder(
                borderRadius: BorderRadius.circular(12),
              ),
            ),
            onPressed: session.connected
                ? () => ref.read(cloverSessionProvider.notifier).estopAll()
                : null,
            icon: const Icon(Icons.stop_circle, size: 28),
            label: const Text(
              'E-STOP ALL',
              style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16),
            ),
          ),
        ),
      ),
    );
  }

  Future<void> _showNodesDialog() async {
    await showDialog<void>(
      context: context,
      builder: (ctx) => const _NodesManagementDialog(),
    );
  }

  Future<void> _restartHost() async {
    try {
      await frbRestartNode(nodeId: '@master');
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('CloverHub restart requested')),
      );
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Failed to restart host: $e')),
      );
    }
  }

  Widget _buildPowerConnectivityCard(CloverSessionState session) {
    final canPorts = session.ports?.can2.length ?? 0;
    final uartPorts = session.ports?.uart.length ?? 0;
    return _cardShell(
      title: 'Power & Connectivity',
      icon: Icons.bolt,
      actions: [
        IconButton(
          icon: const Icon(Icons.hub_outlined, size: 18),
          tooltip: 'Manage Nodes',
          visualDensity: VisualDensity.compact,
          onPressed: session.connected ? _showNodesDialog : null,
        ),
        IconButton(
          icon: const Icon(Icons.restart_alt, size: 18),
          tooltip: 'Restart CloverHub Host',
          visualDensity: VisualDensity.compact,
          onPressed: session.connected ? _restartHost : null,
        ),
      ],
      child: SingleChildScrollView(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            _statusTile(
              label: 'Zenoh',
              value: session.connected ? 'Connected' : 'Offline',
              color: session.connected ? Colors.green : Colors.red,
            ),
            _statusTile(
              label: 'Hosts',
              value: '${session.hosts.length}',
              color: session.hosts.isNotEmpty ? Colors.green : Colors.grey,
            ),
            _statusTile(
              label: 'Ports (CAN2 / UART)',
              value: '$canPorts / $uartPorts',
              color: (canPorts + uartPorts) > 0 ? Colors.blue : Colors.grey,
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildQuickGesturesCard(CloverSessionState session) {
    final gestures = session.gestures.take(8).toList();
    return _cardShell(
      title: 'Quick Access Gestures',
      icon: Icons.flash_on,
      child: gestures.isEmpty
          ? const Center(
              child: Text(
                'No gestures loaded.',
                style: TextStyle(color: Colors.grey),
              ),
            )
          : SingleChildScrollView(
              child: Wrap(
                spacing: 8,
                runSpacing: 8,
                children: gestures
                    .map(
                      (g) => ActionChip(
                        avatar: const Icon(Icons.play_arrow, size: 16),
                        label: Text(g.name.isNotEmpty ? g.name : g.id),
                        onPressed: session.connected
                            ? () => ref
                                .read(cloverSessionProvider.notifier)
                                .sendGestureUpdate(
                                  GestureUpdateCommand.begin(
                                    name: g.id,
                                    priority: 10,
                                    repeat: false,
                                  ),
                                )
                            : null,
                      ),
                    )
                    .toList(),
              ),
            ),
    );
  }

  Widget _buildGestureStackCard(CloverSessionState session) {
    final active = session.activeGestures;
    final fg = active?.foreground ?? const [];
    final bg = active?.background ?? const [];
    final all = [
      ...fg.map((g) => ('FG', g)),
      ...bg.map((g) => ('BG', g)),
    ];

    return _cardShell(
      title: 'Current Gesture Stack',
      icon: Icons.layers,
      child: all.isEmpty
          ? const Center(
              child: Text(
                'No active gestures running.',
                style: TextStyle(color: Colors.grey),
              ),
            )
          : ListView.builder(
              itemCount: all.length,
              itemBuilder: (context, idx) {
                final (layer, name) = all[idx];
                return ListTile(
                  dense: true,
                  contentPadding: EdgeInsets.zero,
                  leading: Chip(label: Text(layer)),
                  title: Text(name, overflow: TextOverflow.ellipsis),
                  trailing: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      IconButton(
                        icon: const Icon(Icons.pause, size: 18),
                        tooltip: 'Pause',
                        onPressed: () => ref
                            .read(cloverSessionProvider.notifier)
                            .sendGestureUpdate(
                              GestureUpdateCommand.pause(name: name),
                            ),
                      ),
                      IconButton(
                        icon: const Icon(Icons.play_arrow, size: 18),
                        tooltip: 'Resume',
                        onPressed: () => ref
                            .read(cloverSessionProvider.notifier)
                            .sendGestureUpdate(
                              GestureUpdateCommand.resume(name: name),
                            ),
                      ),
                      IconButton(
                        icon: const Icon(Icons.stop, size: 18),
                        tooltip: 'End',
                        onPressed: () => ref
                            .read(cloverSessionProvider.notifier)
                            .sendGestureUpdate(
                              GestureUpdateCommand.end(name: name),
                            ),
                      ),
                    ],
                  ),
                );
              },
            ),
    );
  }

  Color _logLevelColor(String level) {
    switch (level.toUpperCase()) {
      case 'ERROR':
        return Colors.redAccent;
      case 'WARN':
      case 'WARNING':
        return Colors.orangeAccent;
      case 'INFO':
        return Colors.lightGreenAccent.shade400;
      case 'DEBUG':
        return Colors.lightBlueAccent;
      default:
        return Colors.grey;
    }
  }

  String _formatLogTimestamp(String raw) {
    final parsed = DateTime.tryParse(raw);
    if (parsed == null) return raw;
    final local = parsed.toLocal();
    final hh = local.hour.toString().padLeft(2, '0');
    final mm = local.minute.toString().padLeft(2, '0');
    final ss = local.second.toString().padLeft(2, '0');
    final ms = local.millisecond.toString().padLeft(3, '0');
    return '$hh:$mm:$ss.$ms';
  }

  Widget _buildFusionDomainsCard(CloverSessionState session) {
    final theme = Theme.of(context);
    return _cardShell(
      title: 'Fusion Domains',
      icon: Icons.hub_outlined,
      actions: [
        IconButton(
          tooltip: 'Refresh Domains',
          onPressed: _loadingDomains ? null : _loadFusionDomains,
          icon: _loadingDomains
              ? const SizedBox(
                  width: 16,
                  height: 16,
                  child: CircularProgressIndicator(strokeWidth: 2),
                )
              : const Icon(Icons.refresh, size: 18),
        ),
        IconButton(
          tooltip: 'Configure SensorFusion',
          onPressed: () => context.push('/wizard/sensor-fusion'),
          icon: const Icon(Icons.tune, size: 18),
        ),
      ],
      child: _fusionDomains.isEmpty
          ? Center(
              child: Text(
                _loadingDomains
                    ? 'Loading Fusion Domains...'
                    : 'No SensorFusion domains configured.',
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
            )
          : ListView.separated(
              itemCount: _fusionDomains.length,
              separatorBuilder: (_, _) => const Divider(height: 1),
              itemBuilder: (context, idx) {
                final d = _fusionDomains[idx];
                final name = d['name']?.toString() ?? d['id']?.toString() ?? 'Domain';
                final enabled = d['enabled'] != false;
                final gestures = d['gestures'] is List ? (d['gestures'] as List).length : 0;
                return SwitchListTile(
                  dense: true,
                  contentPadding: EdgeInsets.zero,
                  title: Text(name),
                  subtitle: Text(
                    enabled
                        ? '$gestures gesture${gestures == 1 ? '' : 's'} active'
                        : 'Disabled',
                  ),
                  value: enabled,
                  onChanged: session.connected
                      ? (val) => _toggleFusionDomain(d, val, session)
                      : null,
                );
              },
            ),
    );
  }

  Widget _buildLogsCard(CloverSessionState session) {
    final chronologicalLogs = session.logs.reversed.toList();
    if (_autoScrollLogs &&
        chronologicalLogs.isNotEmpty &&
        chronologicalLogs.length != _lastLogCount) {
      _lastLogCount = chronologicalLogs.length;
      WidgetsBinding.instance.addPostFrameCallback((_) => _scrollLogsToBottom());
    } else if (chronologicalLogs.length != _lastLogCount) {
      _lastLogCount = chronologicalLogs.length;
    }

    return _cardShell(
      title: 'Live Log Stream (${chronologicalLogs.length})',
      icon: Icons.terminal,
      actions: [
        InkWell(
          onTap: () {
            final next = !_autoScrollLogs;
            setState(() => _autoScrollLogs = next);
            if (next && _logScrollController.hasClients) {
              _logScrollController.jumpTo(
                _logScrollController.position.maxScrollExtent,
              );
            }
          },
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Checkbox(
                value: _autoScrollLogs,
                visualDensity: VisualDensity.compact,
                onChanged: (v) {
                  final next = v ?? true;
                  setState(() => _autoScrollLogs = next);
                  if (next && _logScrollController.hasClients) {
                    _logScrollController.jumpTo(
                      _logScrollController.position.maxScrollExtent,
                    );
                  }
                },
              ),
              const Text('Auto-Scroll', style: TextStyle(fontSize: 12)),
              const SizedBox(width: 4),
            ],
          ),
        ),
      ],
      child: chronologicalLogs.isEmpty
          ? const Center(
              child: Text(
                'Waiting for CloverHub logs...',
                style: TextStyle(color: Colors.grey),
              ),
            )
          : SelectionArea(
              child: NotificationListener<Notification>(
                onNotification: (notification) {
                  if (notification is ScrollMetricsNotification) {
                    if (_autoScrollLogs) {
                      WidgetsBinding.instance.addPostFrameCallback(
                        (_) => _scrollLogsToBottom(),
                      );
                    }
                    return false;
                  }
                  if (!_programmaticScroll &&
                      notification is ScrollUpdateNotification) {
                    if (!_logScrollController.hasClients) return false;
                    final pos = _logScrollController.position;
                    final atBottom = pos.pixels >= (pos.maxScrollExtent - 12.0);
                    if (atBottom != _autoScrollLogs) {
                      setState(() => _autoScrollLogs = atBottom);
                    }
                  }
                  return false;
                },
                child: ListView.builder(
                  controller: _logScrollController,
                  itemCount: chronologicalLogs.length,
                itemBuilder: (context, idx) {
                  final rec = chronologicalLogs[idx];
                  final levelColor = _logLevelColor(rec.level);
                  final ts = _formatLogTimestamp(rec.timestamp);
                  return Padding(
                    padding: const EdgeInsets.symmetric(vertical: 2),
                    child: Text.rich(
                      TextSpan(
                        style: const TextStyle(
                          fontFamily: 'monospace',
                          fontSize: 12,
                        ),
                        children: [
                          TextSpan(
                            text: '$ts ',
                            style: const TextStyle(color: Colors.grey),
                          ),
                          TextSpan(
                            text: '[${rec.level}] ',
                            style: TextStyle(
                              color: levelColor,
                              fontWeight: FontWeight.bold,
                            ),
                          ),
                          TextSpan(
                            text: '${rec.target}: ',
                            style: const TextStyle(color: Colors.cyanAccent),
                          ),
                          TextSpan(text: rec.message),
                        ],
                      ),
                    ),
                  );
                },
              ),
            ),
          ),
    );
  }

  @override
  Widget build(BuildContext context) {
    ref.listen<AsyncValue<SpannerSettings>>(spannerSettingsProvider, (_, next) {
      _tryRestoreLayout(next.value?.overviewDashboardLayout);
    });
    ref.listen<bool>(dashboardEditModeProvider, (prev, next) {
      _dashboardController.isEditing.value = next;
      if (prev == true && !next) {
        _persistLayout();
      }
    });

    return Padding(
      padding: const EdgeInsets.all(12),
      child: Dashboard<String>(
        controller: _dashboardController,
        slotAspectRatio: 1.2,
        breakpoints: {0.0: 4, 600.0: 8, 1000.0: 12},
        dragStartGesture: DragStartGesture.tap,
        itemBuilder: (context, item) {
          return Consumer(
            builder: (context, itemRef, _) {
              final liveSession = itemRef.watch(cloverSessionProvider);
              switch (item.id) {
                case 'body_areas':
                  return _buildBodyAreasCard(liveSession);
                case 'estop':
                  return _buildEstopCard(liveSession);
                case 'power_connectivity':
                  return _buildPowerConnectivityCard(liveSession);
                case 'quick_gestures':
                  return _buildQuickGesturesCard(liveSession);
                case 'gesture_stack':
                  return _buildGestureStackCard(liveSession);
                case 'logs':
                  return _buildLogsCard(liveSession);
                case 'fusion_domains':
                  return _buildFusionDomainsCard(liveSession);
                default:
                  return const SizedBox.shrink();
              }
            },
          );
        },
      ),
    );
  }
}

class _NodesManagementDialog extends StatefulWidget {
  const _NodesManagementDialog();

  @override
  State<_NodesManagementDialog> createState() => _NodesManagementDialogState();
}

class _NodesManagementDialogState extends State<_NodesManagementDialog> {
  bool _loading = true;
  String? _error;
  List<NodeRecord> _nodes = const [];

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final list = await frbListNodes();
      if (!mounted) return;
      setState(() {
        _nodes = list;
        _loading = false;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _error = e.toString();
        _loading = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Cluster Nodes'),
      content: SizedBox(
        width: 460,
        height: 320,
        child: _loading
            ? const Center(child: CircularProgressIndicator())
            : _error != null
                ? Center(child: Text('Failed to load nodes: $_error'))
                : _nodes.isEmpty
                    ? const Center(
                        child: Text(
                          'No nodes registered in Warehouse.',
                          style: TextStyle(color: Colors.grey),
                        ),
                      )
                    : ListView.builder(
                        itemCount: _nodes.length,
                        itemBuilder: (ctx, i) {
                          final n = _nodes[i];
                          return ListTile(
                            leading: const Icon(Icons.memory),
                            title: Text(n.name ?? n.nodeId),
                            subtitle: Text(
                              '${n.nodeId} • ${n.role.name}${n.address != null ? ' • ${n.address}' : ''}',
                            ),
                            trailing: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                IconButton(
                                  icon: const Icon(Icons.restart_alt),
                                  tooltip: 'Restart Node',
                                  onPressed: () async {
                                    await frbRestartNode(nodeId: n.nodeId);
                                  },
                                ),
                                IconButton(
                                  icon: const Icon(Icons.delete_outline),
                                  tooltip: 'Remove Node',
                                  onPressed: () async {
                                    await frbRemoveNode(nodeId: n.nodeId);
                                    await _load();
                                  },
                                ),
                              ],
                            ),
                          );
                        },
                      ),
      ),
      actions: [
        TextButton(onPressed: _load, child: const Text('Refresh')),
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
      ],
    );
  }
}
