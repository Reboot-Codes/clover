import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

/// Responsive Shell for the Applications list and detail view.
///
/// On wide viewports (`>= 840px`), renders the application list on the left and
/// [child] on the right. On narrow viewports, shows the list when no app is
/// selected or shows [child] when an app is selected.
class AppsMasterDetailShell extends StatelessWidget {
  final String? selectedAppId;
  final Widget child;

  const AppsMasterDetailShell({
    super.key,
    required this.selectedAppId,
    required this.child,
  });

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        if (constraints.maxWidth >= 840) {
          return Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SizedBox(
                width: 360,
                child: ConfiguratorAppsList(selectedAppId: selectedAppId),
              ),
              const VerticalDivider(width: 1, indent: 16, endIndent: 16),
              Expanded(child: child),
            ],
          );
        }
        if (selectedAppId != null) {
          return child;
        }
        return const ConfiguratorAppsList();
      },
    );
  }
}

/// Displays installed/running AppDaemon applications in a selectable list,
/// with a primary FAB to install known apps from synced Warehouse repositories.
class ConfiguratorAppsList extends ConsumerStatefulWidget {
  final String? selectedAppId;

  const ConfiguratorAppsList({super.key, this.selectedAppId});

  @override
  ConsumerState<ConfiguratorAppsList> createState() =>
      _ConfiguratorAppsListState();
}

class _ConfiguratorAppsListState extends ConsumerState<ConfiguratorAppsList> {
  Future<void> _showInstallAppDialog() async {
    await showDialog<void>(
      context: context,
      builder: (ctx) => _InstallCatalogAppDialog(
        onInstalled: () =>
            ref.read(cloverSessionProvider.notifier).refreshApps(),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final session = ref.watch(cloverSessionProvider);
    final theme = Theme.of(context);

    return Stack(
      children: [
        Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                'Applications (${session.apps.length})',
                style: theme.textTheme.titleLarge,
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
                        padding: const EdgeInsets.only(bottom: 72),
                        itemCount: session.apps.length,
                        itemBuilder: (context, idx) {
                          final app = session.apps[idx];
                          final isSelected = widget.selectedAppId == app.id;
                          return Card(
                            color: isSelected
                                ? theme.colorScheme.secondaryContainer
                                : null,
                            child: ListTile(
                              selected: isSelected,
                              leading: Icon(
                                app.running
                                    ? Icons.play_circle
                                    : (app.initialized
                                        ? Icons.apps
                                        : Icons.hourglass_empty),
                                color: app.running
                                    ? Colors.green
                                    : (app.initialized
                                        ? Colors.blueGrey
                                        : Colors.grey),
                              ),
                              title: Text(
                                app.name.isNotEmpty ? app.name : app.id,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                              ),
                              subtitle: Text(
                                'v${app.version} • ${app.running ? 'Running' : (app.initialized ? 'Stopped' : 'Pending')}',
                              ),
                              trailing: const Icon(Icons.chevron_right),
                              onTap: () {
                                final encoded = Uri.encodeComponent(app.id);
                                context.go(
                                  '/configurator/${session.instanceId}/apps/$encoded',
                                );
                              },
                            ),
                          );
                        },
                      ),
              ),
            ],
          ),
        ),
        Positioned(
          right: 16,
          bottom: 16,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              FloatingActionButton(
                heroTag: 'apps_refresh_fab',
                tooltip: 'Refresh Applications',
                onPressed: session.connected
                    ? () =>
                        ref.read(cloverSessionProvider.notifier).refreshApps()
                    : null,
                child: const Icon(Icons.refresh),
              ),
              const SizedBox(width: 12),
              FloatingActionButton.extended(
                heroTag: 'apps_install_fab',
                onPressed: session.connected ? _showInstallAppDialog : null,
                icon: const Icon(Icons.add),
                label: const Text('Install App'),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _InstallCatalogAppDialog extends StatefulWidget {
  final VoidCallback onInstalled;

  const _InstallCatalogAppDialog({required this.onInstalled});

  @override
  State<_InstallCatalogAppDialog> createState() =>
      _InstallCatalogAppDialogState();
}

class _InstallCatalogAppDialogState extends State<_InstallCatalogAppDialog> {
  String _search = '';
  bool _loading = true;
  String? _error;
  List<RepoAppCatalogEntry> _catalog = const [];
  String? _installingId;

  @override
  void initState() {
    super.initState();
    _loadCatalog();
  }

  Future<void> _loadCatalog() async {
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final items = await frbListAppCatalog();
      if (!mounted) return;
      setState(() {
        _catalog = items;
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

  Future<void> _install(RepoAppCatalogEntry entry) async {
    setState(() => _installingId = entry.id);
    try {
      await frbInstallApp(
        appId: entry.id,
        repoId: entry.repoId,
        loadOnStartup: true,
      );
      widget.onInstalled();
      if (!mounted) return;
      Navigator.of(context).pop();
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Installed ${entry.name} (${entry.id})')),
      );
    } catch (e) {
      if (!mounted) return;
      setState(() => _installingId = null);
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Failed to install ${entry.id}: $e')),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final q = _search.trim().toLowerCase();
    final filtered = q.isEmpty
        ? _catalog
        : _catalog
            .where(
              (c) =>
                  c.id.toLowerCase().contains(q) ||
                  c.name.toLowerCase().contains(q) ||
                  c.repoId.toLowerCase().contains(q),
            )
            .toList();

    return AlertDialog(
      title: const Text('Install App from Known Repos'),
      content: SizedBox(
        width: 480,
        height: 380,
        child: Column(
          children: [
            TextField(
              decoration: const InputDecoration(
                prefixIcon: Icon(Icons.search),
                hintText: 'Search known apps or repositories...',
                border: OutlineInputBorder(),
                isDense: true,
              ),
              onChanged: (v) => setState(() => _search = v),
            ),
            const SizedBox(height: 12),
            Expanded(
              child: _loading
                  ? const Center(child: CircularProgressIndicator())
                  : _error != null
                      ? Center(child: Text('Error loading catalog: $_error'))
                      : filtered.isEmpty
                          ? const Center(
                              child: Text(
                                'No matching apps found in synced repositories.',
                                style: TextStyle(color: Colors.grey),
                              ),
                            )
                          : ListView.builder(
                              itemCount: filtered.length,
                              itemBuilder: (ctx, i) {
                                final entry = filtered[i];
                                final busy = _installingId == entry.id;
                                return ListTile(
                                  leading: const Icon(Icons.apps_outlined),
                                  title: Text('${entry.name} (v${entry.version})'),
                                  subtitle: Text(
                                    '${entry.id} • ${entry.repoId}',
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                  trailing: FilledButton.tonal(
                                    onPressed: _installingId == null
                                        ? () => _install(entry)
                                        : null,
                                    child: busy
                                        ? const SizedBox(
                                            width: 14,
                                            height: 14,
                                            child: CircularProgressIndicator(
                                              strokeWidth: 2,
                                            ),
                                          )
                                        : const Text('Install'),
                                  ),
                                );
                              },
                            ),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: _loadCatalog,
          child: const Text('Refresh'),
        ),
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
      ],
    );
  }
}
