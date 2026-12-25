import 'dart:convert';

import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/models.dart';

/// Renders tailored hardware/simulated emulation controls for a [ComponentSummary].
class ComponentEmulatorCard extends ConsumerStatefulWidget {
  final String moduleId;
  final int componentIndex;
  final ComponentSummary component;

  const ComponentEmulatorCard({
    super.key,
    required this.moduleId,
    required this.componentIndex,
    required this.component,
  });

  @override
  ConsumerState<ComponentEmulatorCard> createState() =>
      _ComponentEmulatorCardState();
}

class _ComponentEmulatorCardState extends ConsumerState<ComponentEmulatorCard> {
  bool _binaryOn = false;
  double _dimmer = 0;
  double _r = 255;
  double _g = 255;
  double _b = 255;

  double _dof1 = 0;
  double _dof2 = 0;
  double _dof3 = 0;

  double _freqHz = 440;
  double _volume = 50;

  Future<void> _send(ComponentTargetInput target) async {
    await ref.read(cloverSessionProvider.notifier).sendComponentTarget(
          moduleId: widget.moduleId,
          componentId: widget.componentIndex,
          target: target,
        );
  }

  IconData _iconForKind(String kind) {
    switch (kind) {
      case 'IndicatorComponent':
        return Icons.lightbulb_outline;
      case 'MovementComponent':
        return Icons.precision_manufacturing_outlined;
      case 'AudioOutputComponent':
        return Icons.volume_up_outlined;
      case 'AudioInputComponent':
        return Icons.mic_none;
      case 'SensorComponent':
        return Icons.sensors;
      case 'CameraComponent':
        return Icons.videocam_outlined;
      case 'PhysicalDisplayComponent':
      case 'VirtualDisplayComponent':
        return Icons.monitor_outlined;
      default:
        return Icons.extension_outlined;
    }
  }

  Widget _buildIndicatorControls() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: const Text('Binary State'),
          value: _binaryOn,
          onChanged: (v) {
            setState(() => _binaryOn = v);
            _send(ComponentTargetInput.indicatorBinary(v));
          },
        ),
        Row(
          children: [
            const SizedBox(width: 72, child: Text('Dimmer')),
            Expanded(
              child: Slider(
                value: _dimmer,
                min: 0,
                max: 255,
                divisions: 25,
                label: _dimmer.round().toString(),
                onChanged: (v) => setState(() => _dimmer = v),
                onChangeEnd: (v) =>
                    _send(ComponentTargetInput.indicatorDimmer(v.round())),
              ),
            ),
            SizedBox(width: 36, child: Text('${_dimmer.round()}')),
          ],
        ),
        const SizedBox(height: 4),
        Row(
          children: [
            const SizedBox(width: 72, child: Text('RGB')),
            Expanded(
              child: Wrap(
                spacing: 8,
                runSpacing: 4,
                children: [
                  _rgbSwatch('Red', 255, 0, 0, Colors.red),
                  _rgbSwatch('Green', 0, 255, 0, Colors.green),
                  _rgbSwatch('Blue', 0, 0, 255, Colors.blue),
                  _rgbSwatch('White', 255, 255, 255, Colors.white),
                  _rgbSwatch('Off', 0, 0, 0, Colors.black87),
                ],
              ),
            ),
          ],
        ),
        _colorSlider('R', _r, Colors.red, (v) => setState(() => _r = v)),
        _colorSlider('G', _g, Colors.green, (v) => setState(() => _g = v)),
        _colorSlider('B', _b, Colors.blue, (v) => setState(() => _b = v)),
      ],
    );
  }

  Widget _rgbSwatch(String label, int r, int g, int b, Color color) {
    return ActionChip(
      avatar: CircleAvatar(backgroundColor: color, radius: 7),
      label: Text(label),
      onPressed: () {
        setState(() {
          _r = r.toDouble();
          _g = g.toDouble();
          _b = b.toDouble();
        });
        _send(ComponentTargetInput.indicatorRgb(r: r, g: g, b: b));
      },
    );
  }

  Widget _colorSlider(
    String channel,
    double value,
    Color activeColor,
    ValueChanged<double> onChanged,
  ) {
    return Row(
      children: [
        SizedBox(width: 24, child: Text(channel)),
        Expanded(
          child: Slider(
            value: value,
            min: 0,
            max: 255,
            activeColor: activeColor,
            onChanged: onChanged,
            onChangeEnd: (_) => _send(
              ComponentTargetInput.indicatorRgb(
                r: _r.round(),
                g: _g.round(),
                b: _b.round(),
              ),
            ),
          ),
        ),
        SizedBox(width: 36, child: Text('${value.round()}')),
      ],
    );
  }

  Widget _buildMovementControls() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _axisSlider('X / DOF 1', _dof1, (v) => setState(() => _dof1 = v), () {
          _send(ComponentTargetInput.movementOneDof(_dof1.round()));
        }),
        _axisSlider('Y / DOF 2', _dof2, (v) => setState(() => _dof2 = v), () {
          _send(
            ComponentTargetInput.movementTwoDof(_dof1.round(), _dof2.round()),
          );
        }),
        _axisSlider('Z / DOF 3', _dof3, (v) => setState(() => _dof3 = v), () {
          _send(
            ComponentTargetInput.movementThreeDof(
              _dof1.round(),
              _dof2.round(),
              _dof3.round(),
            ),
          );
        }),
        Align(
          alignment: Alignment.centerRight,
          child: OutlinedButton.icon(
            onPressed: () {
              setState(() {
                _dof1 = 0;
                _dof2 = 0;
                _dof3 = 0;
              });
              _send(const ComponentTargetInput.movementThreeDof(0, 0, 0));
            },
            icon: const Icon(Icons.center_focus_strong, size: 16),
            label: const Text('Center (0)'),
          ),
        ),
      ],
    );
  }

  Widget _axisSlider(
    String label,
    double value,
    ValueChanged<double> onChanged,
    VoidCallback onEnd,
  ) {
    return Row(
      children: [
        SizedBox(width: 80, child: Text(label)),
        Expanded(
          child: Slider(
            value: value,
            min: 0,
            max: 180000,
            divisions: 36,
            label: '${(value / 1000).toStringAsFixed(0)}°',
            onChanged: onChanged,
            onChangeEnd: (_) => onEnd(),
          ),
        ),
        SizedBox(
          width: 48,
          child: Text('${(value / 1000).toStringAsFixed(0)}°'),
        ),
      ],
    );
  }

  Widget _buildAudioOutputControls() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            const SizedBox(width: 80, child: Text('Freq (Hz)')),
            Expanded(
              child: Slider(
                value: _freqHz,
                min: 100,
                max: 4000,
                divisions: 39,
                onChanged: (v) => setState(() => _freqHz = v),
              ),
            ),
            SizedBox(width: 54, child: Text('${_freqHz.round()} Hz')),
          ],
        ),
        Row(
          children: [
            const SizedBox(width: 80, child: Text('Volume')),
            Expanded(
              child: Slider(
                value: _volume,
                min: 0,
                max: 100,
                divisions: 20,
                onChanged: (v) => setState(() => _volume = v),
              ),
            ),
            SizedBox(width: 54, child: Text('${_volume.round()}%')),
          ],
        ),
        Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: [
            OutlinedButton.icon(
              onPressed: () => _send(const ComponentTargetInput.speakerSilence()),
              icon: const Icon(Icons.volume_off, size: 16),
              label: const Text('Silence'),
            ),
            const SizedBox(width: 8),
            FilledButton.icon(
              onPressed: () => _send(
                ComponentTargetInput.speakerTone(
                  freqHz: _freqHz.round(),
                  volume: _volume.round(),
                ),
              ),
              icon: const Icon(Icons.music_note, size: 16),
              label: const Text('Play Tone'),
            ),
          ],
        ),
      ],
    );
  }

  Widget _buildDisplayInfo() {
    Map<String, dynamic>? parsed;
    try {
      if (widget.component.detailsJson.isNotEmpty) {
        parsed = jsonDecode(widget.component.detailsJson) as Map<String, dynamic>;
      }
    } catch (_) {}
    final inner = parsed?['PhysicalDisplayComponent'] ??
        parsed?['VirtualDisplayComponent'];
    final res = inner?['resolution'];
    final fps = inner?['target_fps'];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (res != null)
          Text('Resolution: ${res['width']} × ${res['height']} px'),
        if (fps != null) Text('Target FPS: $fps'),
        const SizedBox(height: 4),
        const Text(
          'Display stream is driven by SystemUI Renderer.',
          style: TextStyle(color: Colors.grey, fontSize: 12),
        ),
      ],
    );
  }

  Widget _buildSensorInfo() {
    return Row(
      children: [
        const Expanded(
          child: Text(
            'Inbound sensor/input component. Emulate an input trigger:',
            style: TextStyle(color: Colors.grey, fontSize: 12),
          ),
        ),
        FilledButton.tonal(
          onPressed: () {
            ref.read(cloverSessionProvider.notifier).publishComponentAlert(
                  widget.component.id,
                  jsonEncode({
                    'component_id': widget.componentIndex,
                    'alert': {'Digital': true},
                  }),
                );
          },
          child: const Text('Pulse Trigger'),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.component;
    Widget body;
    switch (c.componentKind) {
      case 'IndicatorComponent':
        body = _buildIndicatorControls();
        break;
      case 'MovementComponent':
        body = _buildMovementControls();
        break;
      case 'AudioOutputComponent':
        body = _buildAudioOutputControls();
        break;
      case 'PhysicalDisplayComponent':
      case 'VirtualDisplayComponent':
        body = _buildDisplayInfo();
        break;
      case 'SensorComponent':
        body = _buildSensorInfo();
        break;
      default:
        body = Text(
          'Component type: ${c.componentKind}',
          style: const TextStyle(color: Colors.grey),
        );
    }

    return Card(
      margin: const EdgeInsets.only(bottom: 12),
      child: Padding(
        padding: const EdgeInsets.all(14),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(_iconForKind(c.componentKind)),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        c.name.isNotEmpty ? c.name : c.id,
                        style: const TextStyle(fontWeight: FontWeight.bold),
                      ),
                      Text(
                        '${c.id} • ${c.componentKind}${c.location.isNotEmpty ? ' • ${c.location}' : ''}',
                        style: const TextStyle(fontSize: 12, color: Colors.grey),
                      ),
                    ],
                  ),
                ),
                Chip(label: Text(c.critical ? 'Critical' : 'Optional')),
              ],
            ),
            const Divider(),
            body,
          ],
        ),
      ),
    );
  }
}
