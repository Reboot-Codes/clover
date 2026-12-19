import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/models.dart';

/// Filterable gesture catalog and active foreground/background priority stack controls.
class GestureQuickSettings extends ConsumerStatefulWidget {
  const GestureQuickSettings({super.key});

  @override
  ConsumerState<GestureQuickSettings> createState() =>
      _GestureQuickSettingsState();
}

class _GestureQuickSettingsState extends ConsumerState<GestureQuickSettings> {
  String _search = '';
  int _priority = 10;
  bool _repeat = false;

  @override
  Widget build(BuildContext context) {
    final session = ref.watch(cloverSessionProvider);
    final theme = Theme.of(context);

    final filtered = session.gestures.where((g) {
      if (_search.isEmpty) return true;
      final q = _search.toLowerCase();
      return g.id.toLowerCase().contains(q) ||
          g.name.toLowerCase().contains(q) ||
          g.packId.toLowerCase().contains(q);
    }).toList();

    final activeFg = session.activeGestures?.foreground ?? const [];
    final activeBg = session.activeGestures?.background ?? const [];

    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Text('Gestures', style: theme.textTheme.titleLarge),
              const Spacer(),
              Row(
                children: [
                  const Text('Repeat: '),
                  Switch(
                    value: _repeat,
                    onChanged: (v) => setState(() => _repeat = v),
                  ),
                  const SizedBox(width: 8),
                  DropdownButton<int>(
                    value: _priority,
                    items: const [1, 5, 10, 25, 50, 100]
                        .map(
                          (p) => DropdownMenuItem(
                            value: p,
                            child: Text('Priority $p'),
                          ),
                        )
                        .toList(),
                    onChanged: (v) {
                      if (v != null) setState(() => _priority = v);
                    },
                  ),
                ],
              ),
              const SizedBox(width: 8),
              IconButton(
                icon: const Icon(Icons.refresh),
                tooltip: 'Refresh gestures',
                onPressed: session.connected
                    ? () =>
                        ref.read(cloverSessionProvider.notifier).refreshGestures()
                    : null,
              ),
            ],
          ),
          const SizedBox(height: 8),
          if (activeFg.isNotEmpty || activeBg.isNotEmpty) ...[
            Card(
              child: Padding(
                padding: const EdgeInsets.all(12),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Active Priority Stacks',
                      style: theme.textTheme.titleSmall
                          ?.copyWith(fontWeight: FontWeight.bold),
                    ),
                    const SizedBox(height: 8),
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      children: [
                        ...activeFg.map(
                          (name) => Chip(
                            avatar: const Icon(Icons.play_arrow, size: 16),
                            label: Text('FG: $name'),
                            onDeleted: () => ref
                                .read(cloverSessionProvider.notifier)
                                .sendGestureUpdate(
                                  GestureUpdateCommand.end(name: name),
                                ),
                          ),
                        ),
                        ...activeBg.map(
                          (name) => Chip(
                            avatar: const Icon(Icons.layers, size: 16),
                            label: Text('BG: $name'),
                            onDeleted: () => ref
                                .read(cloverSessionProvider.notifier)
                                .sendGestureUpdate(
                                  GestureUpdateCommand.end(name: name),
                                ),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
            const SizedBox(height: 12),
          ],
          TextField(
            decoration: const InputDecoration(
              prefixIcon: Icon(Icons.search),
              hintText: 'Filter gestures by name or pack...',
              border: OutlineInputBorder(),
              isDense: true,
            ),
            onChanged: (v) => setState(() => _search = v),
          ),
          const SizedBox(height: 12),
          Expanded(
            child: filtered.isEmpty
                ? const Center(
                    child: Text(
                      'No matching gestures.',
                      style: TextStyle(color: Colors.grey),
                    ),
                  )
                : ListView.builder(
                    itemCount: filtered.length,
                    itemBuilder: (context, idx) {
                      final g = filtered[idx];
                      return Card(
                        child: ListTile(
                          leading: const Icon(Icons.animation),
                          title: Text(g.name.isNotEmpty ? g.name : g.id),
                          subtitle: Text(
                            '${g.packId} • ${g.animType} (${g.curve}, ${g.durationMs.toStringAsFixed(0)} ms)',
                          ),
                          trailing: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              IconButton(
                                icon: const Icon(Icons.pause),
                                tooltip: 'Pause',
                                onPressed: session.connected
                                    ? () => ref
                                        .read(cloverSessionProvider.notifier)
                                        .sendGestureUpdate(
                                          GestureUpdateCommand.pause(
                                            name: g.id,
                                          ),
                                        )
                                    : null,
                              ),
                              IconButton(
                                icon: const Icon(Icons.stop),
                                tooltip: 'End',
                                onPressed: session.connected
                                    ? () => ref
                                        .read(cloverSessionProvider.notifier)
                                        .sendGestureUpdate(
                                          GestureUpdateCommand.end(name: g.id),
                                        )
                                    : null,
                              ),
                              FilledButton.icon(
                                onPressed: session.connected
                                    ? () => ref
                                        .read(cloverSessionProvider.notifier)
                                        .sendGestureUpdate(
                                          GestureUpdateCommand.begin(
                                            name: g.id,
                                            priority: _priority,
                                            repeat: _repeat,
                                          ),
                                        )
                                    : null,
                                icon: const Icon(Icons.play_arrow),
                                label: const Text('Begin'),
                              ),
                            ],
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
