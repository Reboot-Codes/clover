import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:spanner/services/clover_state.dart';

/// Responsive Shell for the Repositories list and detail view.
///
/// On wide viewports (`>= 840px`), renders the list on the left and [child] on
/// the right. On narrow viewports, shows the list when no repo is selected or
/// empties the list to show [child] (preserving Back navigation).
class ReposMasterDetailShell extends StatelessWidget {
  final String? selectedRepoId;
  final Widget child;

  const ReposMasterDetailShell({
    super.key,
    required this.selectedRepoId,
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
                child: RepoList(selectedRepoId: selectedRepoId),
              ),
              const VerticalDivider(width: 1, indent: 16, endIndent: 16),
              Expanded(child: child),
            ],
          );
        }
        if (selectedRepoId != null) {
          return child;
        }
        return const RepoList();
      },
    );
  }
}

/// Displays and manages Warehouse repositories via `.../warehouse/config/repos`.
class RepoList extends ConsumerStatefulWidget {
  final String? selectedRepoId;
  final void Function(String repoId)? onSelectRepo;

  const RepoList({super.key, this.selectedRepoId, this.onSelectRepo});

  @override
  ConsumerState<RepoList> createState() => _RepoListState();
}

class _RepoListState extends ConsumerState<RepoList> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      ref.read(cloverSessionProvider.notifier).refreshRepos();
    });
  }

  void _showAddRepoDialog() {
    final idCtrl = TextEditingController();
    final nameCtrl = TextEditingController();
    final srcCtrl = TextEditingController();
    final branchCtrl = TextEditingController(text: 'main');

    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Add / Update Repository'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(
              controller: idCtrl,
              decoration: const InputDecoration(
                labelText: 'Repo RFQDN / ID',
                hintText: 'com.example.clover.pack',
                border: OutlineInputBorder(),
              ),
            ),
            const SizedBox(height: 8),
            TextField(
              controller: nameCtrl,
              decoration: const InputDecoration(
                labelText: 'Display Name (optional)',
                border: OutlineInputBorder(),
              ),
            ),
            const SizedBox(height: 8),
            TextField(
              controller: srcCtrl,
              decoration: const InputDecoration(
                labelText: 'Git URL',
                border: OutlineInputBorder(),
              ),
            ),
            const SizedBox(height: 8),
            TextField(
              controller: branchCtrl,
              decoration: const InputDecoration(
                labelText: 'Branch',
                border: OutlineInputBorder(),
              ),
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () {
              final id = idCtrl.text.trim();
              final src = srcCtrl.text.trim();
              final branch = branchCtrl.text.trim();
              if (id.isEmpty || src.isEmpty) return;
              Navigator.of(ctx).pop();
              ref.read(cloverSessionProvider.notifier).upsertRepo(
                    id: id,
                    name: nameCtrl.text.trim().isEmpty
                        ? null
                        : nameCtrl.text.trim(),
                    src: src,
                    branch: branch.isEmpty ? 'main' : branch,
                  );
            },
            child: const Text('Save'),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final session = ref.watch(cloverSessionProvider);
    final repos = session.repos;

    return Stack(
      children: [
        Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                'Repositories (${repos.length})',
                style: Theme.of(context).textTheme.titleLarge,
              ),
              const SizedBox(height: 12),
              if (repos.isEmpty)
                const Expanded(
                  child: Center(
                    child: Text(
                      'No repositories returned (or pair with API key).',
                    ),
                  ),
                )
              else
                Expanded(
                  child: ListView.builder(
                    padding: const EdgeInsets.only(bottom: 80),
                    itemCount: repos.length,
                    itemBuilder: (context, idx) {
                      final repo = repos[idx];
                      final isSelected = widget.selectedRepoId == repo.id;
                      return Card(
                        color: isSelected
                            ? Theme.of(context).colorScheme.secondaryContainer
                            : null,
                        child: ListTile(
                          selected: isSelected,
                          leading: const Icon(Icons.cloud_outlined),
                          title: Text(repo.name ?? repo.id),
                          subtitle: Text(
                            '${repo.id}\n${repo.src} (${repo.branch})',
                          ),
                          isThreeLine: true,
                          onTap: session.instanceId == null
                              ? null
                              : () {
                                  if (widget.onSelectRepo != null) {
                                    widget.onSelectRepo!(repo.id);
                                  } else {
                                    context.push(
                                      '/settings/repos/${Uri.encodeComponent(repo.id)}',
                                    );
                                  }
                                },
                          trailing: IconButton(
                            icon: const Icon(Icons.delete_outline),
                            tooltip: 'Remove Repository',
                            onPressed: () => ref
                                .read(cloverSessionProvider.notifier)
                                .removeRepo(repo.id),
                          ),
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
                heroTag: 'repos_refresh_fab',
                shape: const CircleBorder(),
                tooltip: 'Refresh Repositories',
                onPressed: session.connected
                    ? () =>
                        ref.read(cloverSessionProvider.notifier).refreshRepos()
                    : null,
                child: const Icon(Icons.refresh),
              ),
              const SizedBox(width: 10),
              FloatingActionButton.extended(
                heroTag: 'repos_add_fab',
                onPressed: _showAddRepoDialog,
                icon: const Icon(Icons.add),
                label: const Text('Add Repo'),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
