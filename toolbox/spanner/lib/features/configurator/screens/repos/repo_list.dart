import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:spanner/services/clover_state.dart';

/// Displays and manages Warehouse repositories via `.../warehouse/config/repos`.
class RepoList extends ConsumerStatefulWidget {
  const RepoList({super.key});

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

    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Text(
                'Repositories (${repos.length})',
                style: Theme.of(context).textTheme.titleLarge,
              ),
              const Spacer(),
              IconButton(
                onPressed: () =>
                    ref.read(cloverSessionProvider.notifier).refreshRepos(),
                icon: const Icon(Icons.refresh),
                tooltip: 'Refresh Repositories',
              ),
              const SizedBox(width: 8),
              FilledButton.icon(
                onPressed: _showAddRepoDialog,
                icon: const Icon(Icons.add),
                label: const Text('Add Repo'),
              ),
            ],
          ),
          const SizedBox(height: 12),
          if (repos.isEmpty)
            const Expanded(
              child: Center(
                child: Text('No repositories returned (or pair with API key).'),
              ),
            )
          else
            Expanded(
              child: ListView.builder(
                itemCount: repos.length,
                itemBuilder: (context, idx) {
                  final repo = repos[idx];
                  return Card(
                    child: ListTile(
                      leading: const Icon(Icons.cloud_outlined),
                      title: Text(repo.name ?? repo.id),
                      subtitle: Text('${repo.id}\n${repo.src} (${repo.branch})'),
                      isThreeLine: true,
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
    );
  }
}
