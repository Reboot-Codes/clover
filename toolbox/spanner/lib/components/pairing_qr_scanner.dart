import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:mobile_scanner/mobile_scanner.dart';
import 'package:spanner/services/clover_state.dart';

/// Opens a dialog to pair with a CloverHub instance by scanning a
/// `clover-hub://pair` QR code (on mobile/macOS) or pasting a URI / API key.
Future<void> showPairingQrDialog(
  BuildContext context,
  WidgetRef ref, {
  bool navigateOnSuccess = false,
}) {
  return showDialog<void>(
    context: context,
    builder: (ctx) => _PairingQrDialog(
      navigateOnSuccess: navigateOnSuccess,
    ),
  );
}

class _PairingQrDialog extends ConsumerStatefulWidget {
  final bool navigateOnSuccess;

  const _PairingQrDialog({required this.navigateOnSuccess});

  @override
  ConsumerState<_PairingQrDialog> createState() => _PairingQrDialogState();
}

class _PairingQrDialogState extends ConsumerState<_PairingQrDialog> {
  final TextEditingController _inputCtrl = TextEditingController();
  bool _busy = false;
  bool _handledScan = false;
  String? _error;

  bool get _supportsCameraScanner =>
      !kIsWeb && (Platform.isAndroid || Platform.isIOS || Platform.isMacOS);

  @override
  void dispose() {
    _inputCtrl.dispose();
    super.dispose();
  }

  Future<void> _submitInput(String raw) async {
    final trimmed = raw.trim();
    if (trimmed.isEmpty || _busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });

    bool ok = false;
    try {
      final notifier = ref.read(cloverSessionProvider.notifier);
      if (trimmed.startsWith('clover-hub://pair')) {
        ok = await notifier.connectAndPairFromUri(trimmed);
      } else if (ref.read(cloverSessionProvider).connected) {
        final rec = await notifier.pairWithInstance(trimmed);
        ok = rec != null;
      } else {
        if (mounted) {
          setState(() {
            _busy = false;
            _error = 'Paste a full clover-hub://pair?... URI when not yet connected.';
          });
        }
        return;
      }
    } catch (e) {
      if (mounted) {
        setState(() {
          _busy = false;
          _handledScan = false;
          _error = e.toString();
        });
      }
      return;
    }

    if (!mounted) return;
    if (ok) {
      final router = GoRouter.of(context);
      final instanceId = ref.read(cloverSessionProvider).instanceId;
      Navigator.of(context).pop();
      if (widget.navigateOnSuccess &&
          instanceId != null &&
          instanceId.isNotEmpty) {
        router.go('/configurator/$instanceId');
      } else {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: Text('Paired with CloverHub ACL credentials')),
        );
      }
    } else {
      setState(() {
        _busy = false;
        _handledScan = false;
        _error = ref.read(cloverSessionProvider).error ?? 'Pairing failed';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Pair with CloverHub'),
      content: SizedBox(
        width: 360,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (_supportsCameraScanner) ...[
              SizedBox(
                height: 220,
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(8),
                  child: MobileScanner(
                    onDetect: (capture) {
                      if (_handledScan || _busy) return;
                      for (final barcode in capture.barcodes) {
                        final raw = barcode.rawValue;
                        if (raw != null && raw.startsWith('clover-hub://pair')) {
                          _handledScan = true;
                          _inputCtrl.text = raw;
                          _submitInput(raw);
                          break;
                        }
                      }
                    },
                  ),
                ),
              ),
              const SizedBox(height: 12),
            ],
            TextField(
              controller: _inputCtrl,
              decoration: InputDecoration(
                labelText: 'clover-hub://pair URI or Primary API Key',
                hintText: 'clover-hub://pair?v=1&instance_id=...',
                border: const OutlineInputBorder(),
                errorText: _error,
              ),
              onSubmitted: _submitInput,
            ),
            if (_busy) ...[
              const SizedBox(height: 12),
              const LinearProgressIndicator(),
            ],
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: _busy ? null : () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: _busy ? null : () => _submitInput(_inputCtrl.text),
          child: const Text('Pair'),
        ),
      ],
    );
  }
}
