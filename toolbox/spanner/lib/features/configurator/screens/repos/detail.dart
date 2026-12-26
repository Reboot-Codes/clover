import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';

/// Detail view for a single Warehouse repository, showing URL, branch, enabled
/// status, contents summary, sync/delete actions, and a link to Repo Manager.
class RepoDetailScreen extends ConsumerWidget {
  final String repoId;
  final VoidCallback? onBack;

  const RepoDetailScreen({super.key, required this.repoId, this.onBack});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final session = ref.watch(cloverSessionProvider);
    final theme = Theme.of(context);
    final repo = session.repos.where((r) => r.id == repoId).firstOrNull;

    if (repo == null) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            const Icon(Icons.source_outlined, size: 40, color: Colors.grey),
            const SizedBox(height: 8),
            Text('Repository "$repoId" not found.'),
            const SizedBox(height: 12),
            OutlinedButton.icon(
              onPressed: () {
                if (onBack != null) {
                  onBack!();
                } else if (context.canPop()) {
                  context.pop();
                }
              },
              icon: const Icon(Icons.arrow_back),
              label: const Text('Back'),
            ),
          ],
        ),
      );
    }

    final displayName = repo.name?.isNotEmpty == true ? repo.name! : repo.id;
    final matchingModules = session.modules
        .where((m) => m.registeredBy == repo.id || m.moduleType.contains(repo.id))
        .toList();
    final matchingGestures = session.gestures
        .where((g) => g.packId.contains(repo.id))
        .toList();

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        Row(
          children: [
            IconButton(
              icon: const Icon(Icons.arrow_back),
              tooltip: 'Back to repositories',
              onPressed: () {
                if (onBack != null) {
                  onBack!();
                } else if (context.canPop()) {
                  context.pop();
                } else {
                  context.go('/settings/repos');
                }
              },
            ),
            Icon(
              Icons.source_outlined,
              color: theme.colorScheme.primary,
            ),
            const SizedBox(width: 10),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(displayName, style: theme.textTheme.titleLarge),
                  Text(
                    repo.id,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
            const Chip(
              label: Text('Configured'),
              avatar: Icon(Icons.check_circle, size: 16),
            ),
          ],
        ),
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Configuration',
                  style: theme.textTheme.titleSmall?.copyWith(
                    fontWeight: FontWeight.bold,
                  ),
                ),
                const SizedBox(height: 10),
                _DetailRow(label: 'URL', value: repo.src),
                const SizedBox(height: 6),
                _DetailRow(label: 'Branch', value: repo.branch),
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
                Text(
                  'Contents',
                  style: theme.textTheme.titleSmall?.copyWith(
                    fontWeight: FontWeight.bold,
                  ),
                ),
                const SizedBox(height: 8),
                Text(
                  '${matchingModules.length} matching module(s) • ${matchingGestures.length} matching gesture(s)',
                  style: theme.textTheme.bodyMedium,
                ),
                if (matchingModules.isNotEmpty) ...[
                  const SizedBox(height: 8),
                  Wrap(
                    spacing: 6,
                    runSpacing: 6,
                    children: matchingModules
                        .map(
                          (m) => Chip(
                            avatar: const Icon(Icons.memory, size: 15),
                            label: Text(m.customName ?? m.moduleName),
                          ),
                        )
                        .toList(),
                  ),
                ],
                if (matchingGestures.isNotEmpty) ...[
                  const SizedBox(height: 8),
                  Wrap(
                    spacing: 6,
                    runSpacing: 6,
                    children: matchingGestures
                        .take(10)
                        .map(
                          (g) => Chip(
                            avatar: const Icon(Icons.animation, size: 15),
                            label: Text(g.name.isNotEmpty ? g.name : g.id),
                          ),
                        )
                        .toList(),
                  ),
                ],
              ],
            ),
          ),
        ),
        const SizedBox(height: 16),
        Wrap(
          spacing: 10,
          runSpacing: 10,
          children: [
            FilledButton.icon(
              onPressed: () => context.push(
                '/repo_manager/${Uri.encodeComponent(repo.id)}/overview',
              ),
              icon: const Icon(Icons.open_in_new),
              label: const Text('Open in Repo Manager'),
            ),
            FilledButton.tonalIcon(
              onPressed: () async {
                await ref.read(cloverSessionProvider.notifier).refreshRepos();
                if (context.mounted) {
                  ScaffoldMessenger.of(context).showSnackBar(
                    SnackBar(content: Text('Synced ${repo.id}')),
                  );
                }
              },
              icon: const Icon(Icons.sync),
              label: const Text('Sync'),
            ),
            OutlinedButton.icon(
              style: OutlinedButton.styleFrom(
                foregroundColor: theme.colorScheme.error,
              ),
              onPressed: () => _confirmDelete(context, ref, repo),
              icon: const Icon(Icons.delete_outline),
              label: const Text('Delete'),
            ),
          ],
        ),
      ],
    );
  }

  Future<void> _confirmDelete(
    BuildContext context,
    WidgetRef ref,
    FrbRepoEntry repo,
  ) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Remove Repository?'),
        content: Text(
          'Remove "${repo.id}" (${repo.src}) from Warehouse configuration?',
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
    if (confirmed == true) {
      await ref.read(cloverSessionProvider.notifier).removeRepo(repo.id);
      if (onBack != null) {
        onBack!();
      } else if (context.mounted && context.canPop()) {
        context.pop();
      }
    }
  }
}

class _DetailRow extends StatelessWidget {
  final String label;
  final String value;

  const _DetailRow({required this.label, required this.value});

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 76,
          child: Text(
            label,
            style: theme.textTheme.bodySmall?.copyWith(
              fontWeight: FontWeight.bold,
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ),
        Expanded(child: SelectableText(value)),
      ],
    );
  }
}
