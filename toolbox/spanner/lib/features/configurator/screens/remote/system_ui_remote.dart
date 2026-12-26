import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:sliver_dashboard/sliver_dashboard.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

class _DisplayStreamState {
  StreamSubscription<DisplayFrameEvent>? sub;
  DisplayFrameEvent? latestFrame;
  ui.Image? rawRgbImage;
  final List<DateTime> timestamps = <DateTime>[];
  double fps = 0.0;

  void recordFps() {
    final now = DateTime.now();
    timestamps.add(now);
    final cutoff = now.subtract(const Duration(seconds: 2));
    timestamps.removeWhere((t) => t.isBefore(cutoff));
    if (timestamps.length >= 2) {
      final elapsedMs = now.difference(timestamps.first).inMilliseconds;
      fps = elapsedMs > 0
          ? ((timestamps.length - 1) * 1000.0) / elapsedMs
          : 0.0;
    } else {
      fps = 0.0;
    }
  }

  void dispose() {
    sub?.cancel();
    rawRgbImage?.dispose();
  }
}

/// Remote control & live display monitor for Clover SystemUI.
///
/// Defaults to the first internal display, supports multi-display selection in
/// a `SliverDashboard`, places display(s) on the left and controls on the right
/// on wide viewports, and provides keyboard shortcuts (`WASD`/Arrows, `E`/`Enter`,
/// `Q`/`\`, `;`/`Backspace`, `H`/`Tab`).
class SystemUiRemoteScreen extends ConsumerStatefulWidget {
  const SystemUiRemoteScreen({super.key});

  @override
  ConsumerState<SystemUiRemoteScreen> createState() =>
      _SystemUiRemoteScreenState();
}

class _SystemUiRemoteScreenState extends ConsumerState<SystemUiRemoteScreen> {
  final Map<String, _DisplayStreamState> _streams = {};
  final List<String> _selectedDisplayIds = [];
  final ValueNotifier<int> _frameTick = ValueNotifier<int>(0);
  final FocusNode _keyboardFocusNode = FocusNode(debugLabel: 'SystemUiRemote');
  late DashboardController _dashboardController;

  @override
  void initState() {
    super.initState();
    _dashboardController = DashboardController(
      initialSlotCount: 8,
      initialLayout: const [],
    );
    _dashboardController.isEditing.value = ref.read(dashboardEditModeProvider);
  }

  @override
  void dispose() {
    for (final s in _streams.values) {
      s.dispose();
    }
    _streams.clear();
    _frameTick.dispose();
    _keyboardFocusNode.dispose();
    _dashboardController.dispose();
    super.dispose();
  }

  void _syncSubscriptions(List<String> targetIds) {
    final targetSet = targetIds.toSet();
    final removed =
        _streams.keys.where((id) => !targetSet.contains(id)).toList();
    for (final id in removed) {
      _streams.remove(id)?.dispose();
    }

    for (final id in targetIds) {
      if (_streams.containsKey(id)) continue;
      final state = _DisplayStreamState();
      state.sub = frbSubscribeDisplayFrame(displayId: id).listen((evt) {
        if (!mounted) return;
        state.recordFps();
        if (evt.encoding == FrameEncoding.rawRgb) {
          _decodeRawRgb(state, evt);
        } else {
          state.latestFrame = evt;
          final oldImg = state.rawRgbImage;
          state.rawRgbImage = null;
          if (oldImg != null) {
            WidgetsBinding.instance.addPostFrameCallback((_) {
              oldImg.dispose();
            });
          }
          _frameTick.value++;
          setState(() {});
        }
      });
      _streams[id] = state;
    }

    if (targetIds.length > 1) {
      final cols = _dashboardController.slotCount.value;
      final itemWidth = cols >= 8 ? 4 : cols;
      final savedList =
          ref.read(spannerSettingsProvider).value?.remoteDashboardLayout ??
              const <Map<String, dynamic>>[];
      final savedById = <String, Map<String, dynamic>>{
        for (final item in savedList)
          if (item['id'] is String) item['id'] as String: item,
      };
      final layout = <LayoutItem>[];
      for (int i = 0; i < targetIds.length; i++) {
        final id = targetIds[i];
        final saved = savedById[id];
        final col = (i * itemWidth) % cols;
        final row = ((i * itemWidth) ~/ cols) * 3;
        layout.add(
          LayoutItem(
            id: id,
            x: (saved?['x'] as num?)?.toInt() ?? col,
            y: (saved?['y'] as num?)?.toInt() ?? row,
            w: (saved?['w'] as num?)?.toInt() ?? itemWidth,
            h: (saved?['h'] as num?)?.toInt() ?? 3,
            minW: 2,
            minH: 2,
          ),
        );
      }
      _dashboardController.dispose();
      _dashboardController = DashboardController(
        initialSlotCount: 8,
        initialLayout: layout,
      );
      _dashboardController.isEditing.value =
          ref.read(dashboardEditModeProvider);
    }
  }

  void _persistRemoteLayout() {
    if (_selectedDisplayIds.length <= 1) return;
    final current = ref.read(spannerSettingsProvider).value;
    if (current == null) return;
    ref.read(spannerSettingsProvider.notifier).updateSettings(
          current.copyWith(
            remoteDashboardLayout: _dashboardController.exportLayout(),
          ),
        );
  }

  void _setSelectedDisplays(List<String> ids) {
    setState(() {
      _selectedDisplayIds
        ..clear()
        ..addAll(ids);
      _syncSubscriptions(_selectedDisplayIds);
    });
  }

  void _decodeRawRgb(_DisplayStreamState state, DisplayFrameEvent evt) {
    final int pixelCount = evt.width * evt.height;
    if (pixelCount <= 0 || evt.data.length < pixelCount * 3) {
      return;
    }
    final rgba = Uint8List(pixelCount * 4);
    for (int i = 0, src = 0, dst = 0; i < pixelCount; i++, src += 3, dst += 4) {
      rgba[dst] = evt.data[src];
      rgba[dst + 1] = evt.data[src + 1];
      rgba[dst + 2] = evt.data[src + 2];
      rgba[dst + 3] = 255;
    }
    ui.decodeImageFromPixels(
      rgba,
      evt.width,
      evt.height,
      ui.PixelFormat.rgba8888,
      (ui.Image img) {
        if (!mounted) {
          img.dispose();
          return;
        }
        state.latestFrame = evt;
        final oldImg = state.rawRgbImage;
        state.rawRgbImage = img;
        if (oldImg != null) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            oldImg.dispose();
          });
        }
        _frameTick.value++;
        setState(() {});
      },
    );
  }

  Future<void> _sendNavAction(
    SystemUiAction action, {
    bool pressed = true,
  }) async {
    await ref.read(cloverSessionProvider.notifier).sendSystemUiInput(
          action,
          pressed: pressed,
          autoFocus: true,
        );
  }

  Future<void> _setFocus(bool focused) async {
    await ref.read(cloverSessionProvider.notifier).sendSystemUiInput(
          SystemUiAction.home,
          pressed: false,
          autoFocus: false,
          focus: focused,
        );
  }

  KeyEventResult _handleKeyEvent(FocusNode node, KeyEvent event) {
    if (event is KeyRepeatEvent) return KeyEventResult.handled;
    final bool pressed;
    if (event is KeyDownEvent) {
      pressed = true;
    } else if (event is KeyUpEvent) {
      pressed = false;
    } else {
      return KeyEventResult.ignored;
    }

    if (event.logicalKey == LogicalKeyboardKey.keyF &&
        !HardwareKeyboard.instance.isControlPressed &&
        !HardwareKeyboard.instance.isMetaPressed &&
        !HardwareKeyboard.instance.isAltPressed) {
      if (pressed && _selectedDisplayIds.isNotEmpty) {
        final targetId = _selectedDisplayIds.length == 1
            ? _selectedDisplayIds.first
            : _selectedDisplayIds.firstWhere(
                (id) => id.contains('internal'),
                orElse: () => _selectedDisplayIds.first,
              );
        _openFullscreen(targetId);
      }
      return KeyEventResult.handled;
    }

    final SystemUiAction? action = switch (event.logicalKey) {
      LogicalKeyboardKey.keyW || LogicalKeyboardKey.arrowUp => SystemUiAction.up,
      LogicalKeyboardKey.keyS ||
      LogicalKeyboardKey.arrowDown => SystemUiAction.down,
      LogicalKeyboardKey.keyA ||
      LogicalKeyboardKey.arrowLeft => SystemUiAction.left,
      LogicalKeyboardKey.keyD ||
      LogicalKeyboardKey.arrowRight => SystemUiAction.right,
      LogicalKeyboardKey.keyE ||
      LogicalKeyboardKey.enter ||
      LogicalKeyboardKey.numpadEnter => SystemUiAction.primary,
      LogicalKeyboardKey.keyQ ||
      LogicalKeyboardKey.backslash => SystemUiAction.secondary,
      LogicalKeyboardKey.semicolon ||
      LogicalKeyboardKey.backspace => SystemUiAction.back,
      LogicalKeyboardKey.keyH ||
      LogicalKeyboardKey.tab => SystemUiAction.home,
      _ => null,
    };

    if (action == null) return KeyEventResult.ignored;
    _sendNavAction(action, pressed: pressed);
    return KeyEventResult.handled;
  }

  Widget _buildFrameWidget(BuildContext context, String? displayId) {
    final theme = Theme.of(context);
    final state = displayId != null ? _streams[displayId] : null;
    final frame = state?.latestFrame;

    if (frame == null || frame.data.isEmpty) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              Icons.tv_off,
              size: 40,
              color: theme.colorScheme.onSurfaceVariant,
            ),
            const SizedBox(height: 8),
            Text(
              displayId == null
                  ? 'No Zenoh display components discovered'
                  : 'Waiting for frames from "$displayId"...',
              textAlign: TextAlign.center,
              style: theme.textTheme.bodyMedium?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ],
        ),
      );
    }
    if (frame.encoding == FrameEncoding.jpeg) {
      return Image.memory(
        Uint8List.fromList(frame.data),
        gaplessPlayback: true,
        fit: BoxFit.contain,
        filterQuality: FilterQuality.medium,
      );
    }
    if (state?.rawRgbImage != null) {
      return RawImage(
        image: state!.rawRgbImage,
        fit: BoxFit.contain,
        filterQuality: FilterQuality.none,
      );
    }
    return const Center(child: CircularProgressIndicator());
  }

  Widget _buildViewport({
    required BuildContext context,
    required String? displayId,
    required bool focused,
    double? height,
    required VoidCallback? onFullscreen,
    String? titleOverlay,
  }) {
    final theme = Theme.of(context);
    final state = displayId != null ? _streams[displayId] : null;
    final frame = state?.latestFrame;
    final fps = state?.fps ?? 0.0;

    return Container(
      height: height,
      width: double.infinity,
      decoration: BoxDecoration(
        color: Colors.black,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(
          color: focused
              ? theme.colorScheme.primary
              : theme.colorScheme.outlineVariant,
          width: 2,
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: Stack(
        fit: StackFit.expand,
        children: [
          _buildFrameWidget(context, displayId),
          Positioned(
            top: 8,
            left: 8,
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
              decoration: BoxDecoration(
                color: Colors.black54,
                borderRadius: BorderRadius.circular(6),
              ),
              child: Text(
                [
                  ?titleOverlay,
                  if (frame != null) '${frame.width}x${frame.height}',
                  '${fps.toStringAsFixed(1)} FPS',
                ].join(' • '),
                style: theme.textTheme.labelSmall?.copyWith(color: Colors.white),
              ),
            ),
          ),
          if (onFullscreen != null)
            Positioned(
              top: 4,
              right: 4,
              child: IconButton.filledTonal(
                style: IconButton.styleFrom(
                  backgroundColor: Colors.black54,
                  foregroundColor: Colors.white,
                ),
                tooltip: 'Fullscreen',
                icon: const Icon(Icons.fullscreen),
                onPressed: onFullscreen,
              ),
            ),
        ],
      ),
    );
  }

  Widget _buildDPad({bool transparent = false}) {
    Widget dpadBtn(IconData icon, String tooltip, SystemUiAction action) {
      return Tooltip(
        message: tooltip,
        child: Listener(
          onPointerDown: (_) => _sendNavAction(action, pressed: true),
          onPointerUp: (_) => _sendNavAction(action, pressed: false),
          onPointerCancel: (_) => _sendNavAction(action, pressed: false),
          child: FilledButton.tonal(
            style: FilledButton.styleFrom(
              minimumSize: const Size(54, 54),
              padding: EdgeInsets.zero,
              backgroundColor: transparent ? Colors.black45 : null,
              foregroundColor: transparent ? Colors.white : null,
              shape: RoundedRectangleBorder(
                borderRadius: BorderRadius.circular(12),
              ),
            ),
            onPressed: () {},
            child: Icon(icon, size: 28),
          ),
        ),
      );
    }

    return SizedBox(
      width: 180,
      height: 180,
      child: Column(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          dpadBtn(Icons.keyboard_arrow_up, 'Up (W / ↑)', SystemUiAction.up),
          const SizedBox(height: 6),
          Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              dpadBtn(
                Icons.keyboard_arrow_left,
                'Left (A / ←)',
                SystemUiAction.left,
              ),
              const SizedBox(width: 60),
              dpadBtn(
                Icons.keyboard_arrow_right,
                'Right (D / →)',
                SystemUiAction.right,
              ),
            ],
          ),
          const SizedBox(height: 6),
          dpadBtn(
            Icons.keyboard_arrow_down,
            'Down (S / ↓)',
            SystemUiAction.down,
          ),
        ],
      ),
    );
  }

  Widget _buildActionCluster({bool transparent = false}) {
    Widget actionBtn(
      String label,
      IconData icon,
      SystemUiAction action, {
      bool primary = false,
    }) {
      final child = Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 18),
          const SizedBox(width: 8),
          Text(label),
        ],
      );
      final bg = transparent
          ? (primary ? Colors.white24 : Colors.black45)
          : null;
      final fg = transparent ? Colors.white : null;

      return Listener(
        onPointerDown: (_) => _sendNavAction(action, pressed: true),
        onPointerUp: (_) => _sendNavAction(action, pressed: false),
        onPointerCancel: (_) => _sendNavAction(action, pressed: false),
        child: primary && !transparent
            ? FilledButton(
                style: FilledButton.styleFrom(
                  minimumSize: const Size(124, 46),
                ),
                onPressed: () {},
                child: child,
              )
            : FilledButton.tonal(
                style: FilledButton.styleFrom(
                  minimumSize: const Size(124, 46),
                  backgroundColor: bg,
                  foregroundColor: fg,
                ),
                onPressed: () {},
                child: child,
              ),
      );
    }

    return Wrap(
      spacing: 12,
      runSpacing: 12,
      alignment: WrapAlignment.center,
      children: [
        actionBtn(
          'Primary',
          Icons.check_circle_outline,
          SystemUiAction.primary,
          primary: true,
        ),
        actionBtn('Secondary', Icons.tune, SystemUiAction.secondary),
        actionBtn('Home', Icons.home_outlined, SystemUiAction.home),
        actionBtn('Back', Icons.arrow_back, SystemUiAction.back),
      ],
    );
  }

  Future<void> _openDisplayPickerDialog(List<ComponentSummary> displays) async {
    final chosen = List<String>.from(_selectedDisplayIds);
    await showDialog<void>(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setDialogState) => AlertDialog(
          title: const Text('Select Displays'),
          content: SizedBox(
            width: 360,
            child: ListView(
              shrinkWrap: true,
              children: displays.map((d) {
                final checked = chosen.contains(d.id);
                return CheckboxListTile(
                  value: checked,
                  title: Text(d.name.isNotEmpty ? d.name : d.id),
                  subtitle: d.name.isNotEmpty && d.name != d.id
                      ? Text(d.id)
                      : null,
                  onChanged: (v) {
                    setDialogState(() {
                      if (v == true) {
                        if (!chosen.contains(d.id)) chosen.add(d.id);
                      } else if (chosen.length > 1) {
                        chosen.remove(d.id);
                      }
                    });
                  },
                );
              }).toList(),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(ctx).pop(),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () {
                Navigator.of(ctx).pop();
                if (chosen.isNotEmpty) _setSelectedDisplays(chosen);
              },
              child: const Text('Apply'),
            ),
          ],
        ),
      ),
    );
  }

  Future<void> _openFullscreen(String displayId) async {
    await SystemChrome.setPreferredOrientations([
      DeviceOrientation.landscapeLeft,
      DeviceOrientation.landscapeRight,
    ]);
    await SystemChrome.setEnabledSystemUIMode(SystemUiMode.immersiveSticky);
    if (!mounted) return;
    try {
      await Navigator.of(context, rootNavigator: true).push(
        MaterialPageRoute<void>(
          fullscreenDialog: true,
          builder: (ctx) {
            return Focus(
              autofocus: true,
              onKeyEvent: _handleKeyEvent,
              child: Consumer(
                builder: (ctx, ref, _) {
                  final focused =
                      ref.watch(cloverSessionProvider).systemUiFocused;
                  return Scaffold(
                    backgroundColor: Colors.black,
                    body: SafeArea(
                      child: ValueListenableBuilder<int>(
                        valueListenable: _frameTick,
                        builder: (ctx, _, _) {
                          final streamState = _streams[displayId];
                          final fps = streamState?.fps ?? 0.0;
                          final frame = streamState?.latestFrame;
                          return Stack(
                            fit: StackFit.expand,
                            children: [
                              _buildFrameWidget(ctx, displayId),
                              Positioned(
                                top: 12,
                                left: 16,
                                child: Container(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 10,
                                    vertical: 6,
                                  ),
                                  decoration: BoxDecoration(
                                    color: Colors.black54,
                                    borderRadius: BorderRadius.circular(8),
                                  ),
                                  child: Text(
                                    frame != null
                                        ? '${frame.width}x${frame.height} • ${fps.toStringAsFixed(1)} FPS'
                                        : '${fps.toStringAsFixed(1)} FPS',
                                    style: const TextStyle(color: Colors.white),
                                  ),
                                ),
                              ),
                              Positioned(
                                top: 8,
                                right: 12,
                                child: Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    FilterChip(
                                      selected: focused,
                                      backgroundColor: Colors.black54,
                                      selectedColor: Colors.white24,
                                      labelStyle: const TextStyle(
                                        color: Colors.white,
                                      ),
                                      checkmarkColor: Colors.white,
                                      label: Text(
                                        focused ? 'Focused' : 'Unfocused',
                                      ),
                                      onSelected: (val) => _setFocus(val),
                                    ),
                                    const SizedBox(width: 8),
                                    IconButton.filledTonal(
                                      style: IconButton.styleFrom(
                                        backgroundColor: Colors.black54,
                                        foregroundColor: Colors.white,
                                      ),
                                      tooltip: 'Exit Fullscreen',
                                      icon: const Icon(Icons.fullscreen_exit),
                                      onPressed: () => Navigator.of(ctx).pop(),
                                    ),
                                  ],
                                ),
                              ),
                              Positioned(
                                left: 20,
                                bottom: 20,
                                child: _buildDPad(transparent: true),
                              ),
                              Positioned(
                                right: 20,
                                bottom: 20,
                                child: ConstrainedBox(
                                  constraints: const BoxConstraints(
                                    maxWidth: 280,
                                  ),
                                  child: _buildActionCluster(transparent: true),
                                ),
                              ),
                            ],
                          );
                        },
                      ),
                    ),
                  );
                },
              ),
            );
          },
        ),
      );
    } finally {
      await SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
      await SystemChrome.setPreferredOrientations(const []);
    }
  }

  Widget _buildDisplaySection(
    BuildContext context,
    List<ComponentSummary> displays,
    bool focused, {
    required bool isWide,
  }) {
    final theme = Theme.of(context);
    final activeIds = _selectedDisplayIds
        .where((id) => displays.any((d) => d.id == id))
        .toList();

    final Widget viewportArea;
    if (activeIds.length > 1) {
      viewportArea = Dashboard<String>(
        controller: _dashboardController,
        slotAspectRatio: 1.35,
        breakpoints: {0.0: 4, 600.0: 8},
        dragStartGesture: DragStartGesture.tap,
        itemBuilder: (context, item) {
          final disp = displays.where((d) => d.id == item.id).firstOrNull;
          final label = disp != null && disp.name.isNotEmpty
              ? disp.name
              : item.id;
          return ValueListenableBuilder<int>(
            valueListenable: _frameTick,
            builder: (context, _, _) => _buildViewport(
              context: context,
              displayId: item.id,
              focused: focused,
              onFullscreen: () => _openFullscreen(item.id),
              titleOverlay: label,
            ),
          );
        },
      );
    } else {
      final primaryId = activeIds.isNotEmpty ? activeIds.first : null;
      viewportArea = _buildViewport(
        context: context,
        displayId: primaryId,
        focused: focused,
        height: isWide ? null : 260,
        onFullscreen: primaryId != null
            ? () => _openFullscreen(primaryId)
            : null,
      );
    }

    final selectorBar = Row(
      children: [
        if (activeIds.length <= 1) ...[
          const Icon(Icons.monitor, size: 18),
          const SizedBox(width: 8),
          if (displays.isNotEmpty)
            Expanded(
              child: DropdownButtonFormField<String>(
                isExpanded: true,
                initialValue: activeIds.isNotEmpty
                    ? activeIds.first
                    : displays.first.id,
                decoration: const InputDecoration(
                  labelText: 'Display',
                  border: OutlineInputBorder(),
                  isDense: true,
                ),
                items: displays
                    .map(
                      (d) => DropdownMenuItem(
                        value: d.id,
                        child: Text(
                          d.name.isNotEmpty && d.name != d.id
                              ? '${d.name} (${d.id})'
                              : d.id,
                          overflow: TextOverflow.ellipsis,
                          maxLines: 1,
                        ),
                      ),
                    )
                    .toList(),
                onChanged: (val) {
                  if (val != null) _setSelectedDisplays([val]);
                },
              ),
            )
          else
            Expanded(
              child: Text(
                'No display components registered on this instance',
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
            ),
        ] else
          const Spacer(),
        if (displays.length > 1) ...[
          const SizedBox(width: 8),
          OutlinedButton.icon(
            onPressed: () => _openDisplayPickerDialog(displays),
            icon: const Icon(Icons.grid_view, size: 18),
            label: Text(
              activeIds.length > 1
                  ? 'Displays (${activeIds.length})'
                  : 'Multi-View',
            ),
          ),
        ],
      ],
    );

    if (isWide) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Expanded(child: viewportArea),
          const SizedBox(height: 12),
          selectorBar,
        ],
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (activeIds.length > 1)
          SizedBox(height: 360, child: viewportArea)
        else
          viewportArea,
        const SizedBox(height: 12),
        selectorBar,
      ],
    );
  }

  Widget _buildControlsCard(BuildContext context, bool focused) {
    final theme = Theme.of(context);
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(20),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                const Icon(Icons.gamepad),
                const SizedBox(width: 8),
                Text('Controls', style: theme.textTheme.titleMedium),
                const Spacer(),
                FilterChip(
                  selected: focused,
                  avatar: Icon(
                    focused
                        ? Icons.center_focus_strong
                        : Icons.center_focus_weak,
                    size: 18,
                  ),
                  label: Text(focused ? 'Focused' : 'Unfocused'),
                  onSelected: (val) => _setFocus(val),
                ),
              ],
            ),
            const SizedBox(height: 16),
            Center(child: _buildDPad()),
            const SizedBox(height: 16),
            Center(child: _buildActionCluster()),
            const SizedBox(height: 14),
            Center(
              child: Text(
                'Keys: WASD/Arrows • E/Enter Primary • Q/\\ Secondary • ;/Bksp Back • H/Tab Home • F Fullscreen',
                textAlign: TextAlign.center,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final session = ref.watch(cloverSessionProvider);
    final focused = session.systemUiFocused;
    ref.listen<bool>(dashboardEditModeProvider, (prev, next) {
      _dashboardController.isEditing.value = next;
      if (prev == true && !next) {
        _persistRemoteLayout();
      }
    });

    final displays = session.modules
        .expand((m) => m.componentDetails)
        .where((c) => c.componentKind.contains('Display'))
        .toList();

    final activeDisplayCount = _selectedDisplayIds
        .where((id) => displays.any((d) => d.id == id))
        .length;
    final hasDashboard = activeDisplayCount > 1;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        ref
            .read(remoteDashboardAvailableProvider.notifier)
            .setAvailable(hasDashboard);
      }
    });

    if (displays.isNotEmpty && _selectedDisplayIds.isEmpty) {
      final defaultDisplay = displays.firstWhere(
        (d) =>
            d.id.contains('internal') ||
            d.name.toLowerCase().contains('internal'),
        orElse: () => displays.first,
      );
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _selectedDisplayIds.isEmpty) {
          _setSelectedDisplays([defaultDisplay.id]);
        }
      });
    }

    return Focus(
      focusNode: _keyboardFocusNode,
      autofocus: true,
      onKeyEvent: _handleKeyEvent,
      child: GestureDetector(
        behavior: HitTestBehavior.translucent,
        onTap: () => _keyboardFocusNode.requestFocus(),
        child: LayoutBuilder(
          builder: (context, constraints) {
            final isWide = constraints.maxWidth >= 840;
            if (isWide) {
              return Padding(
                padding: const EdgeInsets.all(16),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Expanded(
                      flex: 3,
                      child: _buildDisplaySection(
                        context,
                        displays,
                        focused,
                        isWide: true,
                      ),
                    ),
                    const SizedBox(width: 16),
                    SizedBox(
                      width: 340,
                      child: SingleChildScrollView(
                        child: _buildControlsCard(context, focused),
                      ),
                    ),
                  ],
                ),
              );
            }

            return ListView(
              padding: const EdgeInsets.all(16),
              children: [
                _buildDisplaySection(context, displays, focused, isWide: false),
                const SizedBox(height: 16),
                _buildControlsCard(context, focused),
              ],
            );
          },
        ),
      ),
    );
  }
}
