import 'dart:io' show Platform;

import 'package:flutter/services.dart';
import 'package:local_notifier/local_notifier.dart';
import 'package:tray_manager/tray_manager.dart';
import 'package:window_manager/window_manager.dart';

/// Cross-platform connection persistence & mesh notification manager:
/// - **Desktop**: system tray icon (`tray_manager`), minimize-to-tray on close
///   when connected, and `local_notifier` alerts for mesh events.
/// - **Android**: silent low-importance `ForegroundService` keeping the Zenoh
///   session alive, plus `MethodChannel` mesh alert notifications.
class ConnectionPersistenceService with TrayListener, WindowListener {
  ConnectionPersistenceService._();
  static final ConnectionPersistenceService instance =
      ConnectionPersistenceService._();

  static const MethodChannel _androidChannel = MethodChannel(
    'com.reboot_codes.clover.spanner/persistence',
  );

  bool _initialized = false;
  bool _connected = false;
  String? _instanceId;
  VoidCallback? _onDisconnect;

  static bool get isDesktop =>
      Platform.isLinux || Platform.isWindows || Platform.isMacOS;

  Future<void> init({VoidCallback? onDisconnect}) async {
    _onDisconnect = onDisconnect;
    if (_initialized) return;
    _initialized = true;

    if (isDesktop) {
      trayManager.addListener(this);
      windowManager.addListener(this);
      await localNotifier.setup(appName: 'Spanner');
      try {
        await trayManager.setIcon('assets/tray_icon.png');
      } catch (_) {}
      if (!Platform.isLinux) {
        try {
          await trayManager.setToolTip('Spanner • Offline');
        } catch (_) {}
      }
      try {
        await _rebuildTrayMenu();
      } catch (_) {}
    }
  }

  Future<void> updateConnectionState({
    required bool connected,
    String? instanceId,
  }) async {
    _connected = connected;
    _instanceId = instanceId;

    if (isDesktop && _initialized) {
      await windowManager.setPreventClose(connected);
      final label = connected ? (instanceId ?? 'Connected') : 'Offline';
      if (!Platform.isLinux) {
        try {
          await trayManager.setToolTip('Spanner • $label');
        } catch (_) {}
      }
      try {
        await _rebuildTrayMenu();
      } catch (_) {}
    } else if (Platform.isAndroid) {
      try {
        if (connected) {
          await _androidChannel.invokeMethod('startForegroundService', {
            'instanceId': instanceId ?? 'CloverHub',
          });
        } else {
          await _androidChannel.invokeMethod('stopForegroundService');
        }
      } catch (_) {}
    }
  }

  Future<void> notifyMeshEvent({
    required String title,
    required String body,
  }) async {
    if (isDesktop && _initialized) {
      final notification = LocalNotification(title: title, body: body);
      notification.onClick = () {
        windowManager.show();
        windowManager.focus();
      };
      await notification.show();
    } else if (Platform.isAndroid) {
      try {
        await _androidChannel.invokeMethod('showNotification', {
          'title': title,
          'body': body,
        });
      } catch (_) {}
    }
  }

  Future<void> _rebuildTrayMenu() async {
    final statusLabel = _connected
        ? 'Connected: ${_instanceId ?? 'CloverHub'}'
        : 'Status: Offline';
    await trayManager.setContextMenu(
      Menu(
        items: [
          MenuItem(
            key: 'show',
            label: 'Show Spanner',
            onClick: (_) {
              windowManager.show();
              windowManager.focus();
            },
          ),
          MenuItem.separator(),
          MenuItem(key: 'status', label: statusLabel, disabled: true),
          if (_connected)
            MenuItem(
              key: 'disconnect',
              label: 'Disconnect',
              onClick: (_) => _onDisconnect?.call(),
            ),
          MenuItem.separator(),
          MenuItem(
            key: 'quit',
            label: 'Quit',
            onClick: (_) {
              windowManager.setPreventClose(false).then((_) => windowManager.close());
            },
          ),
        ],
      ),
    );
  }

  @override
  void onTrayIconMouseDown() {
    windowManager.show();
    windowManager.focus();
  }

  @override
  void onTrayIconRightMouseDown() {
    trayManager.popUpContextMenu();
  }

  @override
  void onWindowClose() async {
    if (_connected) {
      await windowManager.hide();
    } else {
      await windowManager.destroy();
    }
  }
}
