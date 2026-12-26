import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

/// Filterable gesture catalog with responsive Active Priority Stack and
/// bottom-pinned floating playback controls.
class GestureQuickSettings extends ConsumerStatefulWidget {
  const GestureQuickSettings({super.key});

  @override
  ConsumerState<GestureQuickSettings> createState() =>
      _GestureQuickSettingsState();
}

class _GestureQuickSettingsState extends ConsumerState<GestureQuickSettings> {
  String _search = '';
  bool _repeat = false;
  bool _stackPulloutOpen = false;
  String? _lastPlayedGestureId;
  final Set<String> _pausedGestures = {};

  void _beginGesture(String id, {int priority = 10}) {
    setState(() {
      _lastPlayedGestureId = id;
      _pausedGestures.remove(id);
    });
    ref.read(cloverSessionProvider.notifier).sendGestureUpdate(
          GestureUpdateCommand.begin(
            name: id,
            priority: priority,
            repeat: _repeat,
          ),
        );
  }

  void _togglePauseResume(String id) {
    final isPaused = _pausedGestures.contains(id);
    setState(() {
      if (isPaused) {
        _pausedGestures.remove(id);
      } else {
        _pausedGestures.add(id);
      }
    });
    ref.read(cloverSessionProvider.notifier).sendGestureUpdate(
          isPaused
              ? GestureUpdateCommand.resume(name: id)
              : GestureUpdateCommand.pause(name: id),
        );
  }

  void _endGesture(String id) {
    setState(() => _pausedGestures.remove(id));
    ref.read(cloverSessionProvider.notifier).sendGestureUpdate(
          GestureUpdateCommand.end(name: id),
        );
  }

  void _stopAllGestures(CloverSessionState session) {
    final all = [
      ...(session.activeGestures?.foreground ?? const <String>[]),
      ...(session.activeGestures?.background ?? const <String>[]),
    ];
    setState(() => _pausedGestures.clear());
    final notifier = ref.read(cloverSessionProvider.notifier);
    for (final id in all) {
      notifier.sendGestureUpdate(GestureUpdateCommand.end(name: id));
    }
  }

  Widget _buildActiveStackChips(
    CloverSessionState session, {
    bool scrollable = false,
  }) {
    final activeFg = session.activeGestures?.foreground ?? const [];
    final activeBg = session.activeGestures?.background ?? const [];
    final theme = Theme.of(context);

    if (activeFg.isEmpty && activeBg.isEmpty) {
      return Text(
        'No active gestures in stack.',
        style: theme.textTheme.bodySmall?.copyWith(
          color: theme.colorScheme.onSurfaceVariant,
        ),
      );
    }

    final catalogById = <String, GestureCatalogItem>{
      for (final g in session.gestures) g.id: g,
    };
    final entries = <({String id, bool isForeground, GestureCatalogItem? item})>[
      for (final id in activeFg)
        (id: id, isForeground: true, item: catalogById[id]),
      for (final id in activeBg)
        (id: id, isForeground: false, item: catalogById[id]),
    ];

    double maxDurationMs = 1.0;
    for (final e in entries) {
      final d = e.item?.durationMs ?? 0.0;
      if (d > maxDurationMs) maxDurationMs = d;
    }

    final list = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: entries.map((entry) {
        final item = entry.item;
        final isPaused = _pausedGestures.contains(entry.id);
        final durationMs = item?.durationMs ?? 0.0;
        final relativeSpan = durationMs > 0
            ? (durationMs / maxDurationMs).clamp(0.12, 1.0)
            : 1.0;
        final fractions = item?.keyframeFractions ?? const <double>[];
        final label = (item != null && item.name.isNotEmpty)
            ? item.name
            : entry.id;

        return Padding(
          padding: const EdgeInsets.only(bottom: 8),
          child: Container(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
            decoration: BoxDecoration(
              color: theme.colorScheme.surfaceContainerHighest,
              borderRadius: BorderRadius.circular(10),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 6,
                        vertical: 2,
                      ),
                      decoration: BoxDecoration(
                        color: entry.isForeground
                            ? theme.colorScheme.primaryContainer
                            : theme.colorScheme.secondaryContainer,
                        borderRadius: BorderRadius.circular(6),
                      ),
                      child: Text(
                        entry.isForeground ? 'FG' : 'BG',
                        style: theme.textTheme.labelSmall?.copyWith(
                          fontWeight: FontWeight.bold,
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        label,
                        style: theme.textTheme.labelLarge,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    if (durationMs > 0)
                      Text(
                        '${durationMs.toStringAsFixed(0)} ms',
                        style: theme.textTheme.labelSmall?.copyWith(
                          color: theme.colorScheme.onSurfaceVariant,
                        ),
                      ),
                    IconButton(
                      icon: Icon(
                        isPaused ? Icons.play_arrow : Icons.pause,
                        size: 18,
                      ),
                      tooltip: isPaused ? 'Resume' : 'Pause',
                      visualDensity: VisualDensity.compact,
                      onPressed: session.connected
                          ? () => _togglePauseResume(entry.id)
                          : null,
                    ),
                    IconButton(
                      icon: const Icon(Icons.skip_next, size: 18),
                      tooltip: 'Skip / End',
                      visualDensity: VisualDensity.compact,
                      onPressed: session.connected
                          ? () => _endGesture(entry.id)
                          : null,
                    ),
                  ],
                ),
                const SizedBox(height: 6),
                _KeyframeTimelineBar(
                  relativeSpan: relativeSpan,
                  fractions: fractions,
                  color: entry.isForeground
                      ? theme.colorScheme.primary
                      : theme.colorScheme.secondary,
                ),
              ],
            ),
          ),
        );
      }).toList(),
    );

    if (!scrollable) return list;
    return SingleChildScrollView(child: list);
  }

  Widget _buildPlaybackControlsCard(
    CloverSessionState session, {
    required bool showMobileStackPullout,
  }) {
    final theme = Theme.of(context);
    final activeFg = session.activeGestures?.foreground ?? const [];
    final activeBg = session.activeGestures?.background ?? const [];
    final activeCount = activeFg.length + activeBg.length;
    final currentTargetId = activeFg.isNotEmpty
        ? activeFg.first
        : (activeBg.isNotEmpty ? activeBg.first : null);
    final replayTargetId = currentTargetId ?? _lastPlayedGestureId;
    final isCurrentPaused =
        currentTargetId != null && _pausedGestures.contains(currentTargetId);

    return Card(
      elevation: 4,
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (showMobileStackPullout) ...[
              InkWell(
                borderRadius: BorderRadius.circular(8),
                onTap: () =>
                    setState(() => _stackPulloutOpen = !_stackPulloutOpen),
                child: Padding(
                  padding: const EdgeInsets.symmetric(vertical: 4),
                  child: Row(
                    children: [
                      const Icon(Icons.layers_outlined, size: 18),
                      const SizedBox(width: 8),
                      Text(
                        'Active Stack ($activeCount)',
                        style: theme.textTheme.titleSmall?.copyWith(
                          fontWeight: FontWeight.bold,
                        ),
                      ),
                      const Spacer(),
                      Icon(
                        _stackPulloutOpen
                            ? Icons.keyboard_arrow_down
                            : Icons.keyboard_arrow_up,
                      ),
                    ],
                  ),
                ),
              ),
              if (_stackPulloutOpen) ...[
                const SizedBox(height: 8),
                ConstrainedBox(
                  constraints: const BoxConstraints(maxHeight: 200),
                  child: _buildActiveStackChips(session, scrollable: true),
                ),
              ],
              const Divider(height: 16),
            ] else ...[
              Text(
                'Playback Controls',
                style: theme.textTheme.titleSmall?.copyWith(
                  fontWeight: FontWeight.bold,
                ),
              ),
              const SizedBox(height: 8),
            ],
            Wrap(
              spacing: 8,
              runSpacing: 8,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                IconButton.filledTonal(
                  icon: const Icon(Icons.replay),
                  tooltip: replayTargetId != null
                      ? 'Replay $replayTargetId'
                      : 'Replay previous gesture',
                  onPressed: session.connected && replayTargetId != null
                      ? () => _beginGesture(replayTargetId)
                      : null,
                ),
                IconButton.filledTonal(
                  icon: Icon(isCurrentPaused ? Icons.play_arrow : Icons.pause),
                  tooltip: isCurrentPaused ? 'Resume current' : 'Pause current',
                  onPressed: session.connected && currentTargetId != null
                      ? () => _togglePauseResume(currentTargetId)
                      : null,
                ),
                IconButton.filledTonal(
                  icon: const Icon(Icons.skip_next),
                  tooltip: 'Skip current gesture',
                  onPressed: session.connected && currentTargetId != null
                      ? () => _endGesture(currentTargetId)
                      : null,
                ),
                IconButton.filledTonal(
                  icon: const Icon(Icons.stop),
                  tooltip: 'Stop all gestures',
                  onPressed: session.connected && activeCount > 0
                      ? () => _stopAllGestures(session)
                      : null,
                ),
                FilterChip(
                  selected: _repeat,
                  avatar: Icon(
                    _repeat ? Icons.repeat_on : Icons.repeat,
                    size: 18,
                  ),
                  label: const Text('Repeat'),
                  onSelected: (v) => setState(() => _repeat = v),
                ),
              ],
            ),
            const SizedBox(height: 4),
            Text(
              'Tap Begin for P10, or hold and slide to scrub P1–P100.',
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ],
        ),
      ),
    );
  }

  Future<void> _showSensorFusionDialog() async {
    await showDialog<void>(
      context: context,
      builder: (_) => const _SensorFusionResponsesDialog(),
    );
  }

  Widget _buildGestureListPane(
    CloverSessionState session,
    List<GestureCatalogItem> filtered,
  ) {
    final theme = Theme.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Text('Gestures', style: theme.textTheme.titleLarge),
            const Spacer(),
            IconButton(
              icon: const Icon(Icons.sensors),
              tooltip: 'SensorFusion Responses',
              onPressed: session.connected ? _showSensorFusionDialog : null,
            ),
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
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 12,
                          vertical: 10,
                        ),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Row(
                              children: [
                                const Icon(Icons.animation, size: 20),
                                const SizedBox(width: 10),
                                Expanded(
                                  child: Text(
                                    g.name.isNotEmpty ? g.name : g.id,
                                    style: theme.textTheme.titleMedium,
                                    overflow: TextOverflow.ellipsis,
                                    maxLines: 1,
                                  ),
                                ),
                                const SizedBox(width: 8),
                                IconButton(
                                  icon: Icon(
                                    _pausedGestures.contains(g.id)
                                        ? Icons.play_arrow
                                        : Icons.pause,
                                  ),
                                  tooltip: _pausedGestures.contains(g.id)
                                      ? 'Resume'
                                      : 'Pause',
                                  visualDensity: VisualDensity.compact,
                                  onPressed: session.connected
                                      ? () => _togglePauseResume(g.id)
                                      : null,
                                ),
                                IconButton(
                                  icon: const Icon(Icons.stop),
                                  tooltip: 'End',
                                  visualDensity: VisualDensity.compact,
                                  onPressed: session.connected
                                      ? () => _endGesture(g.id)
                                      : null,
                                ),
                                _PriorityScrubBeginButton(
                                  enabled: session.connected,
                                  onBegin: (priority) =>
                                      _beginGesture(g.id, priority: priority),
                                ),
                              ],
                            ),
                            const SizedBox(height: 6),
                            Text(
                              '${g.packId} • ${g.animType} • ${g.curve} • ${g.durationMs.toStringAsFixed(0)} ms',
                              style: theme.textTheme.bodySmall?.copyWith(
                                color: theme.colorScheme.onSurfaceVariant,
                              ),
                            ),
                            if (g.keyframeFractions.isNotEmpty) ...[
                              const SizedBox(height: 6),
                              _KeyframeTimelineBar(
                                relativeSpan: 1.0,
                                fractions: g.keyframeFractions,
                                color: theme.colorScheme.primary,
                              ),
                            ],
                          ],
                        ),
                      ),
                    );
                  },
                ),
        ),
      ],
    );
  }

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

    return LayoutBuilder(
      builder: (context, constraints) {
        final isWide = constraints.maxWidth >= 840;
        if (isWide) {
          return Padding(
            padding: const EdgeInsets.all(16),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(child: _buildGestureListPane(session, filtered)),
                const SizedBox(width: 16),
                SizedBox(
                  width: 340,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Expanded(
                        child: Card(
                          margin: EdgeInsets.zero,
                          child: Padding(
                            padding: const EdgeInsets.all(14),
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(
                                  'Active Priority Stacks',
                                  style: theme.textTheme.titleSmall?.copyWith(
                                    fontWeight: FontWeight.bold,
                                  ),
                                ),
                                const SizedBox(height: 10),
                                Expanded(
                                  child: _buildActiveStackChips(
                                    session,
                                    scrollable: true,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                      ),
                      const SizedBox(height: 12),
                      _buildPlaybackControlsCard(
                        session,
                        showMobileStackPullout: false,
                      ),
                    ],
                  ),
                ),
              ],
            ),
          );
        }

        return Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Expanded(child: _buildGestureListPane(session, filtered)),
              const SizedBox(height: 10),
              _buildPlaybackControlsCard(session, showMobileStackPullout: true),
            ],
          ),
        );
      },
    );
  }
}

/// Begin button that triggers at P10 on tap, or lets the user scrub P1–P100
/// by pressing, holding, and sliding horizontally.
class _PriorityScrubBeginButton extends StatefulWidget {
  final bool enabled;
  final void Function(int priority) onBegin;

  const _PriorityScrubBeginButton({
    required this.enabled,
    required this.onBegin,
  });

  @override
  State<_PriorityScrubBeginButton> createState() =>
      _PriorityScrubBeginButtonState();
}

class _PriorityScrubBeginButtonState extends State<_PriorityScrubBeginButton> {
  static const int _defaultPriority = 10;
  static const int _scrubStartPriority = 50;
  OverlayEntry? _overlayEntry;
  int _scrubPriority = _scrubStartPriority;

  void _removeOverlay() {
    _overlayEntry?.remove();
    _overlayEntry = null;
  }

  void _showOverlay() {
    _removeOverlay();
    final renderBox = context.findRenderObject() as RenderBox?;
    final overlay = Overlay.maybeOf(context);
    if (renderBox == null || overlay == null) return;

    final offset = renderBox.localToGlobal(Offset.zero);
    final size = renderBox.size;
    final screenWidth = MediaQuery.sizeOf(context).width;
    const pillWidth = 172.0;
    final left = (offset.dx + size.width / 2 - pillWidth / 2)
        .clamp(8.0, screenWidth - pillWidth - 8.0);
    final top = (offset.dy - 64.0).clamp(8.0, double.infinity);

    _overlayEntry = OverlayEntry(
      builder: (ctx) {
        final theme = Theme.of(ctx);
        return Positioned(
          left: left,
          top: top,
          width: pillWidth,
          child: Material(
            elevation: 6,
            borderRadius: BorderRadius.circular(12),
            color: theme.colorScheme.inverseSurface,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    'Priority: P$_scrubPriority',
                    style: theme.textTheme.labelLarge?.copyWith(
                      color: theme.colorScheme.onInverseSurface,
                      fontWeight: FontWeight.bold,
                    ),
                  ),
                  const SizedBox(height: 6),
                  ClipRRect(
                    borderRadius: BorderRadius.circular(4),
                    child: LinearProgressIndicator(
                      value: _scrubPriority / 100.0,
                      minHeight: 6,
                      backgroundColor:
                          theme.colorScheme.onInverseSurface.withValues(alpha: 0.2),
                      valueColor: AlwaysStoppedAnimation<Color>(
                        theme.colorScheme.inversePrimary,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
    overlay.insert(_overlayEntry!);
  }

  @override
  void dispose() {
    _removeOverlay();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final bgColor = widget.enabled
        ? theme.colorScheme.primary
        : theme.colorScheme.onSurface.withValues(alpha: 0.12);
    final fgColor = widget.enabled
        ? theme.colorScheme.onPrimary
        : theme.colorScheme.onSurface.withValues(alpha: 0.38);

    return GestureDetector(
      onTap: widget.enabled ? () => widget.onBegin(_defaultPriority) : null,
      onLongPressStart: widget.enabled
          ? (_) {
              setState(() => _scrubPriority = _scrubStartPriority);
              _showOverlay();
            }
          : null,
      onLongPressMoveUpdate: widget.enabled
          ? (details) {
              final next =
                  (_scrubStartPriority + (details.offsetFromOrigin.dx / 1.2).round())
                      .clamp(1, 100);
              if (next != _scrubPriority) {
                _scrubPriority = next;
                _overlayEntry?.markNeedsBuild();
              }
            }
          : null,
      onLongPressEnd: widget.enabled
          ? (_) {
              final chosen = _scrubPriority;
              _removeOverlay();
              widget.onBegin(chosen);
            }
          : null,
      onLongPressCancel: _removeOverlay,
      child: Material(
        color: bgColor,
        borderRadius: BorderRadius.circular(20),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(Icons.play_arrow, size: 18, color: fgColor),
              const SizedBox(width: 6),
              Text(
                'Begin',
                style: theme.textTheme.labelLarge?.copyWith(color: fgColor),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Plots a gesture's duration span and normalized keyframe positions (`0.0..1.0`)
/// relative to the longest active gesture in the stack.
class _KeyframeTimelineBar extends StatelessWidget {
  final double relativeSpan;
  final List<double> fractions;
  final Color color;

  const _KeyframeTimelineBar({
    required this.relativeSpan,
    required this.fractions,
    required this.color,
  });

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return LayoutBuilder(
      builder: (context, constraints) {
        final trackWidth = constraints.maxWidth * relativeSpan.clamp(0.1, 1.0);
        return Container(
          height: 14,
          width: constraints.maxWidth,
          decoration: BoxDecoration(
            color: theme.colorScheme.surfaceContainerLow,
            borderRadius: BorderRadius.circular(7),
          ),
          alignment: Alignment.centerLeft,
          child: SizedBox(
            width: trackWidth,
            height: 14,
            child: Stack(
              clipBehavior: Clip.none,
              children: [
                Positioned.fill(
                  child: Container(
                    decoration: BoxDecoration(
                      color: color.withValues(alpha: 0.28),
                      borderRadius: BorderRadius.circular(7),
                    ),
                  ),
                ),
                for (final f in fractions)
                  Positioned(
                    left: (f.clamp(0.0, 1.0) * (trackWidth - 6)).clamp(0.0, trackWidth - 6),
                    top: 3,
                    child: Container(
                      width: 6,
                      height: 8,
                      decoration: BoxDecoration(
                        color: color,
                        borderRadius: BorderRadius.circular(2),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        );
      },
    );
  }
}

/// Dialog for inspecting, adding, editing, and removing SensorFusion responses.
class _SensorFusionResponsesDialog extends StatefulWidget {
  const _SensorFusionResponsesDialog();

  @override
  State<_SensorFusionResponsesDialog> createState() =>
      _SensorFusionResponsesDialogState();
}

class _SensorFusionResponsesDialogState
    extends State<_SensorFusionResponsesDialog> {
  List<FrbSensorFusionResponse> _responses = const [];
  bool _loading = true;
  String? _error;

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
      final list = await frbListSensorFusionResponses();
      if (!mounted) return;
      setState(() {
        _responses = list;
        _loading = false;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _error = '$e';
        _loading = false;
      });
    }
  }

  Future<void> _editOrAdd([FrbSensorFusionResponse? existing]) async {
    final idController = TextEditingController(text: existing?.id ?? '');
    final jsonController = TextEditingController(
      text: existing?.jsonValue ?? '{}',
    );
    final saved = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(
          existing == null
              ? 'Add SensorFusion Response'
              : 'Edit ${existing.id}',
        ),
        content: SizedBox(
          width: 420,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              TextField(
                controller: idController,
                enabled: existing == null,
                decoration: const InputDecoration(
                  labelText: 'Response ID',
                  border: OutlineInputBorder(),
                  isDense: true,
                ),
              ),
              const SizedBox(height: 12),
              TextField(
                controller: jsonController,
                maxLines: 6,
                decoration: const InputDecoration(
                  labelText: 'JSON Payload',
                  border: OutlineInputBorder(),
                ),
              ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(ctx).pop(true),
            child: const Text('Save'),
          ),
        ],
      ),
    );
    final id = idController.text.trim();
    final jsonValue = jsonController.text.trim();
    idController.dispose();
    jsonController.dispose();

    if (saved != true || id.isEmpty) return;
    try {
      await frbUpsertSensorFusionResponse(id: id, jsonValue: jsonValue);
      await _load();
    } catch (e) {
      if (!mounted) return;
      setState(() => _error = 'Failed to save response: $e');
    }
  }

  Future<void> _remove(String id) async {
    try {
      await frbRemoveSensorFusionResponse(id: id);
      await _load();
    } catch (e) {
      if (!mounted) return;
      setState(() => _error = 'Failed to remove response: $e');
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AlertDialog(
      title: Row(
        children: [
          const Expanded(child: Text('SensorFusion Responses')),
          IconButton(
            icon: const Icon(Icons.add),
            tooltip: 'Add response',
            onPressed: () => _editOrAdd(),
          ),
          IconButton(
            icon: const Icon(Icons.refresh),
            tooltip: 'Refresh',
            onPressed: _load,
          ),
        ],
      ),
      content: SizedBox(
        width: 520,
        height: 360,
        child: _loading
            ? const Center(child: CircularProgressIndicator())
            : _error != null
                ? Center(
                    child: Text(
                      _error!,
                      style: TextStyle(color: theme.colorScheme.error),
                    ),
                  )
                : _responses.isEmpty
                    ? const Center(
                        child: Text(
                          'No SensorFusion responses configured.',
                          style: TextStyle(color: Colors.grey),
                        ),
                      )
                    : ListView.separated(
                        itemCount: _responses.length,
                        separatorBuilder: (_, _) => const Divider(height: 1),
                        itemBuilder: (context, idx) {
                          final item = _responses[idx];
                          return ListTile(
                            title: Text(item.id),
                            subtitle: Text(
                              item.jsonValue,
                              maxLines: 2,
                              overflow: TextOverflow.ellipsis,
                            ),
                            trailing: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                IconButton(
                                  icon: const Icon(Icons.edit_outlined),
                                  tooltip: 'Edit',
                                  onPressed: () => _editOrAdd(item),
                                ),
                                IconButton(
                                  icon: const Icon(Icons.delete_outline),
                                  tooltip: 'Remove',
                                  onPressed: () => _remove(item.id),
                                ),
                              ],
                            ),
                          );
                        },
                      ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
      ],
    );
  }
}
