import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

/// Detail view for an AppDaemon application: lifecycle controls, status,
/// `load_on_startup`, and compiled permission stack management.
class AppDetailScreen extends ConsumerStatefulWidget {
  final String appId;

  const AppDetailScreen({super.key, required this.appId});

  @override
  ConsumerState<AppDetailScreen> createState() => _AppDetailScreenState();
}

class _AppDetailScreenState extends ConsumerState<AppDetailScreen> {
  static const List<String> _standardScopes = [
    'modules:sense:*',
    'modules:command:*',
    'gestures:read:*',
    'gestures:write:*',
    'system_ui:*',
    'sensor_fusion:*',
    'appdaemon:*',
  ];

  final Set<String> _grantedScopes = {};
  bool _loadOnStartup = true;
  String? _syncedAppId;
  bool _savingPermissions = false;
  CompiledPermissionStack? _lastCompiled;

  void _syncFromApp(AppSummary app) {
    if (_syncedAppId == app.id) return;
    _syncedAppId = app.id;
    _loadOnStartup = app.loadOnStartup;
    _grantedScopes
      ..clear()
      ..addAll(
        app.grantedScopes.isNotEmpty
            ? app.grantedScopes
            : app.requestedPermissions,
      );
  }

  Future<void> _applyPermissions(AppSummary app, List<String> allScopes) async {
    setState(() => _savingPermissions = true);
    try {
      final denied = allScopes.where((s) => !_grantedScopes.contains(s)).toList();
      final compiled = await frbSetAppPermissions(
        appId: app.id,
        grantedScopes: _grantedScopes.toList(),
        deniedScopes: denied,
        loadOnStartup: _loadOnStartup,
      );
      await ref.read(cloverSessionProvider.notifier).refreshApps();
      if (!mounted) return;
      setState(() => _lastCompiled = compiled);
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(
            'Compiled ${compiled.effectiveScopes.length} permission scope(s) for ${app.name}',
          ),
        ),
      );
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Failed to update permissions: $e')),
      );
    } finally {
      if (mounted) setState(() => _savingPermissions = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final session = ref.watch(cloverSessionProvider);
    final theme = Theme.of(context);
    final app = session.apps.where((a) => a.id == widget.appId).firstOrNull;

    if (app == null) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(Icons.apps_outlined, size: 48, color: Colors.grey),
              const SizedBox(height: 12),
              Text(
                'Application "${widget.appId}" not found.',
                style: theme.textTheme.titleMedium,
              ),
              const SizedBox(height: 12),
              if (context.canPop())
                OutlinedButton.icon(
                  onPressed: () => context.pop(),
                  icon: const Icon(Icons.arrow_back),
                  label: const Text('Back'),
                ),
            ],
          ),
        ),
      );
    }

    _syncFromApp(app);

    final allScopes = <String>{
      ..._standardScopes,
      ...app.requestedPermissions,
      ...app.grantedScopes,
    }.toList();

    final isWide = MediaQuery.sizeOf(context).width >= 840;
    final controls = Wrap(
      spacing: 8,
      runSpacing: 8,
      children: [
        FilledButton.tonalIcon(
          onPressed: session.connected
              ? () => ref
                  .read(cloverSessionProvider.notifier)
                  .controlApp(app.id, AppCommand.start)
              : null,
          icon: const Icon(Icons.play_arrow, size: 18),
          label: const Text('Start'),
        ),
        OutlinedButton.icon(
          onPressed: session.connected
              ? () => ref
                  .read(cloverSessionProvider.notifier)
                  .controlApp(app.id, AppCommand.restart)
              : null,
          icon: const Icon(Icons.restart_alt, size: 18),
          label: const Text('Restart'),
        ),
        OutlinedButton.icon(
          onPressed: session.connected
              ? () => ref
                  .read(cloverSessionProvider.notifier)
                  .controlApp(app.id, AppCommand.stop)
              : null,
          icon: const Icon(Icons.stop, size: 18),
          label: const Text('Stop'),
        ),
      ],
    );

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        if (!isWide) ...[
          Row(
            children: [
              if (context.canPop())
                IconButton(
                  icon: const Icon(Icons.arrow_back),
                  tooltip: 'Back to Applications',
                  onPressed: () => context.pop(),
                ),
              const Spacer(),
              controls,
            ],
          ),
          const SizedBox(height: 8),
          Text(
            app.name.isNotEmpty ? app.name : app.id,
            style: theme.textTheme.headlineSmall,
          ),
        ] else ...[
          Row(
            children: [
              Expanded(
                child: Text(
                  app.name.isNotEmpty ? app.name : app.id,
                  style: theme.textTheme.headlineSmall,
                ),
              ),
              const SizedBox(width: 12),
              controls,
            ],
          ),
        ],
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    Icon(
                      app.running
                          ? Icons.play_circle
                          : (app.initialized
                              ? Icons.check_circle
                              : Icons.hourglass_empty),
                      color: app.running
                          ? Colors.green
                          : (app.initialized ? Colors.blueGrey : Colors.orange),
                    ),
                    const SizedBox(width: 8),
                    Text(
                      app.running
                          ? 'Running'
                          : (app.initialized
                              ? 'Initialized (Stopped)'
                              : 'Pending Initialization'),
                      style: theme.textTheme.titleMedium?.copyWith(
                        fontWeight: FontWeight.bold,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 12),
                Text('App ID: ${app.id}', style: theme.textTheme.bodyMedium),
                const SizedBox(height: 4),
                Text(
                  'Version: ${app.version}',
                  style: theme.textTheme.bodyMedium,
                ),
                const Divider(height: 20),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: const Text('Load on Startup'),
                  subtitle: const Text(
                    'Automatically initialize and start this application on boot',
                  ),
                  value: _loadOnStartup,
                  onChanged: session.connected
                      ? (v) => setState(() => _loadOnStartup = v)
                      : null,
                ),
              ],
            ),
          ),
        ),
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    const Icon(Icons.security_outlined),
                    const SizedBox(width: 8),
                    Text(
                      'Permissions & Compiled Entitlements',
                      style: theme.textTheme.titleMedium?.copyWith(
                        fontWeight: FontWeight.bold,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Text(
                  'Select permissions granted to this application. Saving compiles Warehouse ACLs and updates its mounted credentials.',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
                const SizedBox(height: 12),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: allScopes.map((scope) {
                    final selected = _grantedScopes.contains(scope);
                    final isRequested = app.requestedPermissions.contains(scope);
                    return FilterChip(
                      selected: selected,
                      label: Text(isRequested ? '$scope (manifest)' : scope),
                      onSelected: session.connected
                          ? (v) {
                              setState(() {
                                if (v) {
                                  _grantedScopes.add(scope);
                                } else {
                                  _grantedScopes.remove(scope);
                                }
                              });
                            }
                          : null,
                    );
                  }).toList(),
                ),
                const SizedBox(height: 12),
                FilledButton.tonalIcon(
                  onPressed: session.connected && !_savingPermissions
                      ? () => _applyPermissions(app, allScopes)
                      : null,
                  icon: _savingPermissions
                      ? const SizedBox(
                          width: 16,
                          height: 16,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : const Icon(Icons.save_outlined, size: 18),
                  label: const Text('Apply & Compile Permissions'),
                ),
                if (_lastCompiled != null) ...[
                  const SizedBox(height: 12),
                  Text(
                    'Compiled Zenoh ACLs (${_lastCompiled!.zenohKeyExprs.length}):',
                    style: theme.textTheme.labelMedium?.copyWith(
                      fontWeight: FontWeight.bold,
                    ),
                  ),
                  const SizedBox(height: 4),
                  for (final expr in _lastCompiled!.zenohKeyExprs)
                    Text(
                      '• $expr',
                      style: theme.textTheme.bodySmall?.copyWith(
                        fontFamily: 'monospace',
                      ),
                    ),
                ],
              ],
            ),
          ),
        ),
      ],
    );
  }
}
