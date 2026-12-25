import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

/// Remote control & live display monitor for Clover SystemUI.
///
/// Renders live display frames (`RawRgb` or `Jpeg`) streamed from
/// `.../modman/components/by-id/{display_id}/display/frame` with a rolling FPS
/// badge, a Zenoh-discovered display selector underneath, and a fullscreen mode
/// with transparent overlayed controls. Pressing any navigation/action button
/// automatically grants SystemUI focus while keeping a Focus/Unfocus toggle.
class SystemUiRemoteScreen extends ConsumerStatefulWidget {
  const SystemUiRemoteScreen({super.key});

  @override
  ConsumerState<SystemUiRemoteScreen> createState() =>
      _SystemUiRemoteScreenState();
}

class _SystemUiRemoteScreenState extends ConsumerState<SystemUiRemoteScreen> {
  StreamSubscription<DisplayFrameEvent>? _frameSub;
  DisplayFrameEvent? _latestFrame;
  ui.Image? _rawRgbImage;
  String? _subscribedDisplayId;
  final List<DateTime> _frameTimestamps = <DateTime>[];
  double _fps = 0.0;

  @override
  void dispose() {
    _frameSub?.cancel();
    _rawRgbImage?.dispose();
    super.dispose();
  }

  void _recordFrameFps() {
    final now = DateTime.now();
    _frameTimestamps.add(now);
    final cutoff = now.subtract(const Duration(seconds: 2));
    _frameTimestamps.removeWhere((t) => t.isBefore(cutoff));
    if (_frameTimestamps.length >= 2) {
      final elapsedMs = now.difference(_frameTimestamps.first).inMilliseconds;
      _fps = elapsedMs > 0
          ? ((_frameTimestamps.length - 1) * 1000.0) / elapsedMs
          : 0.0;
    } else {
      _fps = 0.0;
    }
  }

  void _subscribeToDisplay(String displayId) {
    if (_subscribedDisplayId == displayId) return;
    _frameSub?.cancel();
    _rawRgbImage?.dispose();
    _rawRgbImage = null;
    _latestFrame = null;
    _frameTimestamps.clear();
    _fps = 0.0;
    _subscribedDisplayId = displayId;
    _frameSub = frbSubscribeDisplayFrame(displayId: displayId).listen((evt) {
      if (!mounted) return;
      _recordFrameFps();
      if (evt.encoding == FrameEncoding.rawRgb) {
        _decodeRawRgb(evt);
      } else {
        setState(() {
          _latestFrame = evt;
          _rawRgbImage?.dispose();
          _rawRgbImage = null;
        });
      }
    });
  }

  void _decodeRawRgb(DisplayFrameEvent evt) {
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
        setState(() {
          _latestFrame = evt;
          _rawRgbImage?.dispose();
          _rawRgbImage = img;
        });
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

  Widget _buildFrameWidget(BuildContext context) {
    final theme = Theme.of(context);
    final frame = _latestFrame;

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
              _subscribedDisplayId == null
                  ? 'No Zenoh display components discovered'
                  : 'Waiting for frames from "$_subscribedDisplayId"...',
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
    if (_rawRgbImage != null) {
      return RawImage(
        image: _rawRgbImage,
        fit: BoxFit.contain,
        filterQuality: FilterQuality.none,
      );
    }
    return const Center(child: CircularProgressIndicator());
  }

  Widget _buildViewport({
    required BuildContext context,
    required bool focused,
    required double height,
    required VoidCallback onFullscreen,
  }) {
    final theme = Theme.of(context);
    final frame = _latestFrame;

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
          _buildFrameWidget(context),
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
                frame != null
                    ? '${frame.width}x${frame.height} • ${_fps.toStringAsFixed(1)} FPS'
                    : '${_fps.toStringAsFixed(1)} FPS',
                style: theme.textTheme.labelSmall?.copyWith(color: Colors.white),
              ),
            ),
          ),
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
          dpadBtn(Icons.keyboard_arrow_up, 'Up', SystemUiAction.up),
          const SizedBox(height: 6),
          Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              dpadBtn(Icons.keyboard_arrow_left, 'Left', SystemUiAction.left),
              const SizedBox(width: 60),
              dpadBtn(Icons.keyboard_arrow_right, 'Right', SystemUiAction.right),
            ],
          ),
          const SizedBox(height: 6),
          dpadBtn(Icons.keyboard_arrow_down, 'Down', SystemUiAction.down),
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

  Future<void> _openFullscreen() async {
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
            return Consumer(
              builder: (ctx, ref, _) {
                final focused = ref.watch(cloverSessionProvider).systemUiFocused;
                return Scaffold(
                  backgroundColor: Colors.black,
                  body: SafeArea(
                    child: Stack(
                      fit: StackFit.expand,
                      children: [
                        _buildFrameWidget(ctx),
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
                              '${_fps.toStringAsFixed(1)} FPS',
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
                                labelStyle:
                                    const TextStyle(color: Colors.white),
                                checkmarkColor: Colors.white,
                                label: Text(focused ? 'Focused' : 'Unfocused'),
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
                            constraints: const BoxConstraints(maxWidth: 280),
                            child: _buildActionCluster(transparent: true),
                          ),
                        ),
                      ],
                    ),
                  ),
                );
              },
            );
          },
        ),
      );
    } finally {
      await SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
      await SystemChrome.setPreferredOrientations(const []);
    }
  }

  @override
  Widget build(BuildContext context) {
    final session = ref.watch(cloverSessionProvider);
    final theme = Theme.of(context);
    final focused = session.systemUiFocused;

    final displays = session.modules
        .expand((m) => m.componentDetails)
        .where((c) => c.componentKind.contains('Display'))
        .toList();

    if (displays.isNotEmpty && _subscribedDisplayId == null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _subscribeToDisplay(displays.first.id);
      });
    }

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        _buildViewport(
          context: context,
          focused: focused,
          height: 260,
          onFullscreen: _openFullscreen,
        ),
        const SizedBox(height: 12),
        Row(
          children: [
            const Icon(Icons.monitor, size: 18),
            const SizedBox(width: 8),
            if (displays.isNotEmpty)
              Expanded(
                child: DropdownButtonFormField<String>(
                  isExpanded: true,
                  initialValue: displays.any((d) => d.id == _subscribedDisplayId)
                      ? _subscribedDisplayId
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
                    if (val != null) _subscribeToDisplay(val);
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
          ],
        ),
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(20),
            child: Column(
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
                const SizedBox(height: 20),
                LayoutBuilder(
                  builder: (context, constraints) {
                    final dpad = _buildDPad();
                    final actions = _buildActionCluster();
                    if (constraints.maxWidth < 520) {
                      return Column(
                        children: [
                          Center(child: dpad),
                          const SizedBox(height: 20),
                          Center(child: actions),
                        ],
                      );
                    }
                    return Row(
                      mainAxisAlignment: MainAxisAlignment.spaceEvenly,
                      crossAxisAlignment: CrossAxisAlignment.center,
                      children: [
                        dpad,
                        const SizedBox(width: 24),
                        Expanded(child: Center(child: actions)),
                      ],
                    );
                  },
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
