import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

/// Detail view for an AppDaemon application: lifecycle controls, status,
/// and permission / scoped-credential management.
class AppDetailScreen extends ConsumerStatefulWidget {
  final String appId;

  const AppDetailScreen({super.key, required this.appId});

  @override
  ConsumerState<AppDetailScreen> createState() => _AppDetailScreenState();
}

class _AppDetailScreenState extends ConsumerState<AppDetailScreen> {
  static const List<String> _availableScopes = [
    'modules:sense:*',
    'modules:command:*',
    'gestures:read:*',
    'gestures:write:*',
    'system_ui:*',
  ];

  final Set<String> _selectedScopes = {
    'modules:sense:*',
    'gestures:read:*',
  };

  bool _issuingKey = false;
  ApiKeyRecord? _lastIssuedKey;

  Future<void> _issueScopedKey(AppSummary app) async {
    if (_selectedScopes.isEmpty) return;
    setState(() => _issuingKey = true);
    try {
      final issued = await frbIssueApiKey(
        subjectType: AuthSubjectType.application,
        scopes: _selectedScopes.toList(),
        appId: app.id,
      );
      if (!mounted) return;
      setState(() {
        _lastIssuedKey = issued;
      });
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Failed to issue scoped API key: $e')),
      );
    } finally {
      if (mounted) setState(() => _issuingKey = false);
    }
  }

  Future<void> _revokeKey(String keyId) async {
    try {
      final ok = await frbRevokeApiKey(id: keyId);
      if (!mounted) return;
      if (ok && _lastIssuedKey?.id == keyId) {
        setState(() => _lastIssuedKey = null);
      }
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(ok ? 'Revoked key $keyId' : 'Failed to revoke key $keyId'),
        ),
      );
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Failed to revoke key $keyId: $e')),
      );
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
                      app.initialized
                          ? Icons.check_circle
                          : Icons.hourglass_empty,
                      color: app.initialized ? Colors.green : Colors.orange,
                    ),
                    const SizedBox(width: 8),
                    Text(
                      app.initialized ? 'Initialized' : 'Pending Initialization',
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
                      'Permissions & Scoped Access',
                      style: theme.textTheme.titleMedium?.copyWith(
                        fontWeight: FontWeight.bold,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Text(
                  'Manage scoped Warehouse/Zenoh permissions granted to this application.',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
                const SizedBox(height: 12),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: _availableScopes.map((scope) {
                    final selected = _selectedScopes.contains(scope);
                    return FilterChip(
                      selected: selected,
                      label: Text(scope),
                      onSelected: (v) {
                        setState(() {
                          if (v) {
                            _selectedScopes.add(scope);
                          } else {
                            _selectedScopes.remove(scope);
                          }
                        });
                      },
                    );
                  }).toList(),
                ),
                const SizedBox(height: 12),
                FilledButton.tonalIcon(
                  onPressed:
                      session.connected && !_issuingKey && _selectedScopes.isNotEmpty
                          ? () => _issueScopedKey(app)
                          : null,
                  icon: _issuingKey
                      ? const SizedBox(
                          width: 16,
                          height: 16,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : const Icon(Icons.vpn_key_outlined, size: 18),
                  label: const Text('Issue Scoped Key'),
                ),
                if (_lastIssuedKey != null) ...[
                  const SizedBox(height: 12),
                  Container(
                    padding: const EdgeInsets.all(12),
                    decoration: BoxDecoration(
                      color: theme.colorScheme.surfaceContainerHighest,
                      borderRadius: BorderRadius.circular(8),
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Row(
                          children: [
                            Expanded(
                              child: Text(
                                'Key ID: ${_lastIssuedKey!.id}',
                                style: theme.textTheme.labelMedium?.copyWith(
                                  fontWeight: FontWeight.bold,
                                ),
                              ),
                            ),
                            IconButton(
                              icon: const Icon(Icons.copy, size: 18),
                              tooltip: 'Copy Key',
                              onPressed: () {
                                Clipboard.setData(
                                  ClipboardData(text: _lastIssuedKey!.key),
                                );
                                ScaffoldMessenger.of(context).showSnackBar(
                                  const SnackBar(
                                    content: Text('API key copied'),
                                  ),
                                );
                              },
                            ),
                            IconButton(
                              icon: const Icon(Icons.delete_outline, size: 18),
                              tooltip: 'Revoke Key',
                              onPressed: session.connected
                                  ? () => _revokeKey(_lastIssuedKey!.id)
                                  : null,
                            ),
                          ],
                        ),
                        SelectableText(
                          _lastIssuedKey!.key,
                          style: theme.textTheme.bodySmall?.copyWith(
                            fontFamily: 'monospace',
                          ),
                        ),
                      ],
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
