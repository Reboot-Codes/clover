import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

/// Parsed `clover-hub://pair` onboarding URI.
class PairingUri {
  final String instanceId;
  final String primaryApiKey;
  final List<String> endpoints;
  final String? instanceName;

  const PairingUri({
    required this.instanceId,
    required this.primaryApiKey,
    required this.endpoints,
    this.instanceName,
  });

  /// Parses `clover-hub://pair?v=1&instance_id=...&key=...&endpoint=...&name=...`.
  static PairingUri? tryParse(String raw) {
    final uri = Uri.tryParse(raw.trim());
    if (uri == null || uri.scheme != 'clover-hub' || uri.host != 'pair') {
      return null;
    }
    final qp = uri.queryParametersAll;
    final instanceId = qp['instance_id']?.firstOrNull?.trim() ?? '';
    final key = qp['key']?.firstOrNull?.trim() ?? '';
    if (instanceId.isEmpty || key.isEmpty) {
      return null;
    }
    final endpoints = (qp['endpoint'] ?? const <String>[])
        .map((e) => e.trim())
        .where((e) => e.isNotEmpty)
        .toList();
    final name = qp['name']?.firstOrNull?.trim();
    return PairingUri(
      instanceId: instanceId,
      primaryApiKey: key,
      endpoints: endpoints,
      instanceName: (name == null || name.isEmpty) ? null : name,
    );
  }
}

/// Locally persisted CloverHub instance entry shown on the landing screen.
class SavedInstance {
  final String instanceId;
  final String label;
  final List<String> endpoints;
  final String? authId;
  final String? apiKey;

  const SavedInstance({
    required this.instanceId,
    required this.label,
    required this.endpoints,
    this.authId,
    this.apiKey,
  });

  factory SavedInstance.fromJson(Map<String, dynamic> json) => SavedInstance(
        instanceId: json['instanceId'] as String,
        label: (json['label'] as String?) ?? (json['instanceId'] as String),
        endpoints: (json['endpoints'] as List<dynamic>? ?? const [])
            .map((e) => e.toString())
            .toList(),
        authId: json['authId'] as String?,
        apiKey: json['apiKey'] as String?,
      );

  Map<String, dynamic> toJson() => {
        'instanceId': instanceId,
        'label': label,
        'endpoints': endpoints,
        if (authId != null) 'authId': authId,
        if (apiKey != null) 'apiKey': apiKey,
      };
}

/// Manages locally saved CloverHub instances in [SharedPreferences].
class SavedInstancesNotifier extends AsyncNotifier<List<SavedInstance>> {
  static const _prefsKey = 'clover_saved_instances_v1';

  @override
  Future<List<SavedInstance>> build() async {
    final prefs = await SharedPreferences.getInstance();
    final raw = prefs.getString(_prefsKey);
    if (raw == null || raw.isEmpty) return const [];
    final decoded = jsonDecode(raw) as List<dynamic>;
    return decoded
        .map((e) => SavedInstance.fromJson(e as Map<String, dynamic>))
        .toList();
  }

  /// Inserts or updates a saved instance by [SavedInstance.instanceId].
  Future<void> saveInstance(SavedInstance instance) async {
    final current = [...(state.value ?? const <SavedInstance>[])];
    final idx = current.indexWhere((i) => i.instanceId == instance.instanceId);
    if (idx >= 0) {
      current[idx] = instance;
    } else {
      current.add(instance);
    }
    state = AsyncData(current);
    final prefs = await SharedPreferences.getInstance();
    await prefs.setString(
      _prefsKey,
      jsonEncode(current.map((e) => e.toJson()).toList()),
    );
  }

  /// Removes a saved instance by [instanceId].
  Future<void> removeInstance(String instanceId) async {
    final current = [...(state.value ?? const <SavedInstance>[])]
      ..removeWhere((i) => i.instanceId == instanceId);
    state = AsyncData(current);
    final prefs = await SharedPreferences.getInstance();
    await prefs.setString(
      _prefsKey,
      jsonEncode(current.map((e) => e.toJson()).toList()),
    );
  }
}

/// Riverpod provider for locally persisted CloverHub instances.
final savedInstancesProvider =
    AsyncNotifierProvider<SavedInstancesNotifier, List<SavedInstance>>(
  SavedInstancesNotifier.new,
);

/// Immutable snapshot of the active CarbonSteel Zenoh session and live telemetry.
class CloverSessionState {
  final bool connected;
  final bool connecting;
  final String? instanceId;
  final List<String> endpoints;
  final String? authId;
  final String? apiKey;
  final String? error;
  final List<InstanceStatus> hosts;
  final List<ModuleSummary> modules;
  final FrbPortsSummary? ports;
  final List<GestureCatalogItem> gestures;
  final FrbActiveGesturesState? activeGestures;
  final List<AppSummary> apps;
  final List<FrbRepoEntry> repos;
  final List<NodeRecord> nodes;
  final ConfirmationRequest? pendingConfirmation;
  final UnhandledUrlEvent? pendingUnhandledUrl;
  final List<CloverLogRecord> logs;
  final List<ComponentAlertEvent> alerts;
  final bool systemUiFocused;

  const CloverSessionState({
    this.connected = false,
    this.connecting = false,
    this.instanceId,
    this.endpoints = const [],
    this.authId,
    this.apiKey,
    this.error,
    this.hosts = const [],
    this.modules = const [],
    this.ports,
    this.gestures = const [],
    this.activeGestures,
    this.apps = const [],
    this.repos = const [],
    this.nodes = const [],
    this.pendingConfirmation,
    this.pendingUnhandledUrl,
    this.logs = const [],
    this.alerts = const [],
    this.systemUiFocused = false,
  });

  /// True when this instance includes Simulated Controls or Debug Displays for SystemUI remote control.
  bool get hasSystemUiRemote => modules.any(
        (m) =>
            m.moduleType == 'com.reboot-codes.clover.simulated-controls' ||
            m.moduleType == 'com.reboot-codes.clover.debug-display',
      );

  CloverSessionState copyWith({
    bool? connected,
    bool? connecting,
    String? instanceId,
    List<String>? endpoints,
    String? authId,
    String? apiKey,
    String? error,
    bool clearError = false,
    List<InstanceStatus>? hosts,
    List<ModuleSummary>? modules,
    FrbPortsSummary? ports,
    List<GestureCatalogItem>? gestures,
    FrbActiveGesturesState? activeGestures,
    List<AppSummary>? apps,
    List<FrbRepoEntry>? repos,
    List<NodeRecord>? nodes,
    ConfirmationRequest? pendingConfirmation,
    bool clearConfirmation = false,
    UnhandledUrlEvent? pendingUnhandledUrl,
    bool clearUnhandledUrl = false,
    List<CloverLogRecord>? logs,
    List<ComponentAlertEvent>? alerts,
    bool? systemUiFocused,
  }) {
    return CloverSessionState(
      connected: connected ?? this.connected,
      connecting: connecting ?? this.connecting,
      instanceId: instanceId ?? this.instanceId,
      endpoints: endpoints ?? this.endpoints,
      authId: authId ?? this.authId,
      apiKey: apiKey ?? this.apiKey,
      error: clearError ? null : (error ?? this.error),
      hosts: hosts ?? this.hosts,
      modules: modules ?? this.modules,
      ports: ports ?? this.ports,
      gestures: gestures ?? this.gestures,
      activeGestures: activeGestures ?? this.activeGestures,
      apps: apps ?? this.apps,
      repos: repos ?? this.repos,
      nodes: nodes ?? this.nodes,
      pendingConfirmation: clearConfirmation
          ? null
          : (pendingConfirmation ?? this.pendingConfirmation),
      pendingUnhandledUrl: clearUnhandledUrl
          ? null
          : (pendingUnhandledUrl ?? this.pendingUnhandledUrl),
      logs: logs ?? this.logs,
      alerts: alerts ?? this.alerts,
      systemUiFocused: systemUiFocused ?? this.systemUiFocused,
    );
  }
}

/// Manages the active CarbonSteel Zenoh connection, queries, commands, and live streams.
class CloverSessionNotifier extends Notifier<CloverSessionState> {
  StreamSubscription<CloverLogRecord>? _logsSub;
  StreamSubscription<ComponentAlertEvent>? _alertsSub;
  StreamSubscription<GestureStatusEvent>? _gestureStatusSub;
  StreamSubscription<DashboardChangeEvent>? _dashboardSub;
  StreamSubscription<SystemUiFocusEvent>? _focusSub;
  StreamSubscription<ConfirmationRequest>? _confirmationSub;
  StreamSubscription<UnhandledUrlEvent>? _unhandledUrlSub;
  Timer? _refreshDebounce;
  final Set<DashboardChangeKind> _pendingRefreshes = <DashboardChangeKind>{};

  @override
  CloverSessionState build() {
    ref.onDispose(() {
      _cancelStreams();
    });
    return const CloverSessionState();
  }

  void _cancelStreams() {
    _refreshDebounce?.cancel();
    _refreshDebounce = null;
    _pendingRefreshes.clear();
    _logsSub?.cancel();
    _alertsSub?.cancel();
    _gestureStatusSub?.cancel();
    _dashboardSub?.cancel();
    _focusSub?.cancel();
    _confirmationSub?.cancel();
    _unhandledUrlSub?.cancel();
    _logsSub = null;
    _alertsSub = null;
    _gestureStatusSub = null;
    _dashboardSub = null;
    _focusSub = null;
    _confirmationSub = null;
    _unhandledUrlSub = null;
  }

  /// Connects to [instanceId] over [endpoints] (empty = Zenoh local scouting)
  /// with optional [authId] / [apiKey] credentials and starts live subscriptions.
  Future<bool> connect({
    required String instanceId,
    List<String> endpoints = const [],
    String? authId,
    String? apiKey,
    bool refresh = true,
  }) async {
    _cancelStreams();
    final saved = ref.read(savedInstancesProvider).value ?? const <SavedInstance>[];
    final match = saved.where((i) => i.instanceId == instanceId).firstOrNull;
    final effectiveAuthId = authId ?? match?.authId;
    final effectiveApiKey = apiKey ?? match?.apiKey;

    state = state.copyWith(
      connecting: true,
      connected: false,
      instanceId: instanceId,
      endpoints: endpoints,
      authId: effectiveAuthId,
      apiKey: effectiveApiKey,
      clearError: true,
    );

    try {
      await frbConnectWithAuth(
        endpoints: endpoints,
        instanceId: instanceId,
        authId: effectiveAuthId,
        apiKey: effectiveApiKey,
      );
      state = state.copyWith(connected: true, connecting: false);
      if (refresh) {
        _startStreams();
        await refreshAll();
      }
      return true;
    } catch (e) {
      state = state.copyWith(
        connected: false,
        connecting: false,
        error: e.toString(),
      );
      return false;
    }
  }

  void _startStreams() {
    _logsSub = frbSubscribeLogs().listen((rec) {
      final updated = [rec, ...state.logs];
      if (updated.length > 250) {
        updated.removeRange(250, updated.length);
      }
      state = state.copyWith(logs: updated);
    });

    _alertsSub = frbSubscribeAlerts().listen((evt) {
      final updated = [evt, ...state.alerts];
      if (updated.length > 100) {
        updated.removeRange(100, updated.length);
      }
      state = state.copyWith(alerts: updated);
    });

    _gestureStatusSub = frbSubscribeGestureStatus().listen((_) {
      refreshGestures();
    });

    _dashboardSub = frbSubscribeDashboardUpdates().listen((evt) {
      _pendingRefreshes.add(evt.kind);
      _refreshDebounce?.cancel();
      _refreshDebounce = Timer(const Duration(milliseconds: 250), () {
        final kinds = Set<DashboardChangeKind>.from(_pendingRefreshes);
        _pendingRefreshes.clear();
        if (kinds.contains(DashboardChangeKind.status)) {
          refreshAll();
          return;
        }
        if (kinds.contains(DashboardChangeKind.modules)) refreshModules();
        if (kinds.contains(DashboardChangeKind.ports)) refreshHostsAndPorts();
        if (kinds.contains(DashboardChangeKind.apps)) refreshApps();
      });
    });

    _focusSub = frbSubscribeSystemUiFocus().listen((evt) {
      state = state.copyWith(systemUiFocused: evt.focused);
    });

    _confirmationSub = frbSubscribeConfirmationRequests().listen((req) {
      state = state.copyWith(pendingConfirmation: req);
    });

    _unhandledUrlSub = frbSubscribeUnhandledUrls().listen((evt) {
      state = state.copyWith(pendingUnhandledUrl: evt);
    });
  }

  /// Clears the currently surfaced unhandled `open-url` event.
  void clearUnhandledUrl() {
    state = state.copyWith(clearUnhandledUrl: true);
  }

  /// Disconnects the active Zenoh session and clears stream subscriptions.
  Future<void> disconnect() async {
    _cancelStreams();
    await frbDisconnect();
    state = const CloverSessionState();
  }

  /// Refreshes instance hosts, modules, ports, gestures, and apps.
  Future<void> refreshAll() async {
    if (!state.connected) return;
    await Future.wait([
      refreshHostsAndPorts(),
      refreshModules(),
      refreshGestures(),
      refreshApps(),
    ]);
  }

  /// Queries connected host nodes and bus ports.
  Future<void> refreshHostsAndPorts() async {
    if (!state.connected) return;
    try {
      final hosts = await frbQueryInstanceStatus();
      final ports = await frbListPorts();
      state = state.copyWith(hosts: hosts, ports: ports, clearError: true);
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Queries registered modules and their component trees.
  Future<void> refreshModules() async {
    if (!state.connected) return;
    try {
      final modules = await frbListModules();
      state = state.copyWith(modules: modules, clearError: true);
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Queries the gesture catalog and active priority stacks.
  Future<void> refreshGestures() async {
    if (!state.connected) return;
    try {
      final gestures = await frbListGestures();
      final active = await frbGetActiveGestures();
      state = state.copyWith(
        gestures: gestures,
        activeGestures: active,
        clearError: true,
      );
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Queries installed/running AppDaemon applications.
  Future<void> refreshApps() async {
    if (!state.connected) return;
    try {
      final apps = await frbListApps();
      state = state.copyWith(apps: apps, clearError: true);
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Dispatches a direct component target command to [moduleId]/[componentId].
  Future<void> sendComponentTarget({
    required String moduleId,
    required int componentId,
    required ComponentTargetInput target,
    int transitionMs = 0,
  }) async {
    try {
      await frbSendComponentTarget(
        moduleId: moduleId,
        componentId: componentId,
        target: target,
        transitionMs: transitionMs,
      );
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Broadcasts an emergency stop to all modules on the connected instance.
  Future<void> estopAll() async {
    try {
      await frbEstopAll();
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Submits a pairing PIN for a pending module adoption.
  Future<void> submitModulePin(String moduleId, String pin) async {
    try {
      await frbSubmitModulePin(moduleId: moduleId, pin: pin);
      await refreshModules();
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Sends a gesture lifecycle update (`Begin`, `Pause`, `Resume`, `End`).
  Future<void> sendGestureUpdate(GestureUpdateCommand cmd) async {
    try {
      await frbSendGestureUpdate(cmd: cmd);
      await refreshGestures();
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Publishes a JSON alert payload to a component alert topic (e.g. simulated controls).
  Future<void> publishComponentAlert(String componentId, String alertJson) async {
    try {
      await frbPublishComponentAlert(
        componentId: componentId,
        alertJson: alertJson,
      );
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Sends a semantic SystemUI navigation or focus event directly to
  /// `com/reboot-codes/clover/hub/{instance_id}/renderer/system-ui/input`.
  Future<void> sendSystemUiInput(
    SystemUiAction action, {
    bool pressed = true,
    bool autoFocus = true,
    bool? focus,
  }) async {
    if (focus != null) {
      state = state.copyWith(systemUiFocused: focus);
    } else if (autoFocus && pressed) {
      state = state.copyWith(systemUiFocused: true);
    }
    try {
      await frbSendSystemUiInput(
        action: action,
        pressed: pressed,
        autoFocus: autoFocus,
        focus: focus,
      );
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Controls an AppDaemon application (`Start`, `Stop`, `Restart`).
  Future<void> controlApp(String appId, AppCommand cmd) async {
    try {
      await frbControlApp(appId: appId, cmd: cmd);
      await refreshApps();
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Pairs Spanner with the connected CloverHub instance using [primaryApiKey],
  /// persists the issued ACL credentials locally, and reconnects with them.
  Future<ApiKeyRecord?> pairWithInstance(
    String primaryApiKey, {
    String? id,
    List<String> scopes = const ['*'],
  }) async {
    try {
      final rec = await frbPairWithInstance(
        primaryApiKey: primaryApiKey,
        id: id,
        scopes: scopes,
      );
      final instanceId = state.instanceId;
      if (instanceId != null) {
        final saved = ref.read(savedInstancesProvider).value ?? const <SavedInstance>[];
        final existing = saved.where((i) => i.instanceId == instanceId).firstOrNull;
        await ref.read(savedInstancesProvider.notifier).saveInstance(
              SavedInstance(
                instanceId: instanceId,
                label: existing?.label ?? instanceId,
                endpoints: state.endpoints,
                authId: rec.id,
                apiKey: rec.key,
              ),
            );
        await connect(
          instanceId: instanceId,
          endpoints: state.endpoints,
          authId: rec.id,
          apiKey: rec.key,
        );
      }
      return rec;
    } catch (e) {
      state = state.copyWith(error: e.toString());
      return null;
    }
  }

  /// Parses a `clover-hub://pair` URI, connects directly using the pre-loaded
  /// `primary` ACL credentials, and saves the instance locally.
  Future<bool> connectAndPairFromUri(String rawUri) async {
    try {
      final parsed = PairingUri.tryParse(rawUri);
      if (parsed == null) {
        state = state.copyWith(error: 'Invalid clover-hub://pair URI');
        return false;
      }

      const authId = 'primary';
      final apiKey = parsed.primaryApiKey;

      await ref.read(savedInstancesProvider.notifier).saveInstance(
            SavedInstance(
              instanceId: parsed.instanceId,
              label: parsed.instanceName ?? parsed.instanceId,
              endpoints: parsed.endpoints,
              authId: authId,
              apiKey: apiKey,
            ),
          );

      return await connect(
        instanceId: parsed.instanceId,
        endpoints: parsed.endpoints,
        authId: authId,
        apiKey: apiKey,
      );
    } catch (e) {
      state = state.copyWith(error: e.toString());
      return false;
    }
  }

  /// Approves or denies a pending Warehouse destructive-action confirmation prompt.
  Future<void> respondToConfirmation(String id, bool approved) async {
    state = state.copyWith(clearConfirmation: true);
    try {
      await frbRespondToConfirmation(
        id: id,
        approved: approved,
        responder: state.authId ?? 'spanner',
      );
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Queries configured repositories from Warehouse.
  Future<void> refreshRepos() async {
    if (!state.connected) return;
    try {
      final repos = await frbListRepos();
      state = state.copyWith(repos: repos);
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Adds or updates a repository in Warehouse (`./config.d/patch-repos.json`).
  Future<void> upsertRepo({
    required String id,
    String? name,
    required String src,
    required String branch,
  }) async {
    try {
      await frbUpsertRepo(id: id, name: name, src: src, branch: branch);
      await refreshRepos();
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Removes a repository from Warehouse (triggers dual confirmation).
  Future<void> removeRepo(String id) async {
    try {
      await frbRemoveRepo(id: id);
      await refreshRepos();
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Queries registered host nodes from Warehouse.
  Future<void> refreshNodes() async {
    if (!state.connected) return;
    try {
      final nodes = await frbListNodes();
      state = state.copyWith(nodes: nodes);
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Removes a host node from Warehouse (triggers dual confirmation).
  Future<void> removeNode(String nodeId) async {
    try {
      await frbRemoveNode(nodeId: nodeId);
      await refreshNodes();
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }

  /// Requests a CloverHub service restart over Zenoh.
  Future<void> restartService(String service) async {
    try {
      await frbRestartService(service: service);
    } catch (e) {
      state = state.copyWith(error: e.toString());
    }
  }
}

/// Riverpod provider for the active [CloverSessionNotifier].
final cloverSessionProvider =
    NotifierProvider<CloverSessionNotifier, CloverSessionState>(
  CloverSessionNotifier.new,
);

/// Controls whether the Configurator Overview dashboard grid is in edit mode.
class DashboardEditModeNotifier extends Notifier<bool> {
  @override
  bool build() => false;

  /// Toggles dashboard edit mode on or off.
  void toggle() => state = !state;

  /// Sets dashboard edit mode explicitly.
  void setEditing(bool editing) => state = editing;
}

/// Riverpod provider for Configurator dashboard edit mode.
final dashboardEditModeProvider =
    NotifierProvider<DashboardEditModeNotifier, bool>(
  DashboardEditModeNotifier.new,
);

/// Tracks whether the Remote screen currently renders the multi-display SliverDashboard.
class RemoteDashboardAvailableNotifier extends Notifier<bool> {
  @override
  bool build() => false;

  /// Updates whether the multi-display dashboard is active on Remote.
  void setAvailable(bool available) {
    if (state != available) state = available;
  }
}

/// Riverpod provider indicating if Remote's multi-display dashboard is active.
final remoteDashboardAvailableProvider =
    NotifierProvider<RemoteDashboardAvailableNotifier, bool>(
  RemoteDashboardAvailableNotifier.new,
);

/// Persistent user preferences for Spanner.
class SpannerSettings {
  final String themeMode;
  final String selectedThemeId;
  final String defaultEndpoint;
  final int discoveryTimeoutMs;
  final bool autoScrollLogs;
  final int maxLogLines;
  final List<Map<String, dynamic>>? overviewDashboardLayout;
  final List<Map<String, dynamic>>? remoteDashboardLayout;

  const SpannerSettings({
    this.themeMode = 'system',
    this.selectedThemeId = 'recorp-mint',
    this.defaultEndpoint = 'tcp/localhost:6699',
    this.discoveryTimeoutMs = 1500,
    this.autoScrollLogs = true,
    this.maxLogLines = 250,
    this.overviewDashboardLayout,
    this.remoteDashboardLayout,
  });

  SpannerSettings copyWith({
    String? themeMode,
    String? selectedThemeId,
    String? defaultEndpoint,
    int? discoveryTimeoutMs,
    bool? autoScrollLogs,
    int? maxLogLines,
    List<Map<String, dynamic>>? overviewDashboardLayout,
    List<Map<String, dynamic>>? remoteDashboardLayout,
  }) {
    return SpannerSettings(
      themeMode: themeMode ?? this.themeMode,
      selectedThemeId: selectedThemeId ?? this.selectedThemeId,
      defaultEndpoint: defaultEndpoint ?? this.defaultEndpoint,
      discoveryTimeoutMs: discoveryTimeoutMs ?? this.discoveryTimeoutMs,
      autoScrollLogs: autoScrollLogs ?? this.autoScrollLogs,
      maxLogLines: maxLogLines ?? this.maxLogLines,
      overviewDashboardLayout:
          overviewDashboardLayout ?? this.overviewDashboardLayout,
      remoteDashboardLayout:
          remoteDashboardLayout ?? this.remoteDashboardLayout,
    );
  }

  static List<Map<String, dynamic>>? _decodeLayout(dynamic raw) {
    if (raw is! List) return null;
    return raw
        .whereType<Map>()
        .map((e) => Map<String, dynamic>.from(e))
        .toList();
  }

  factory SpannerSettings.fromJson(Map<String, dynamic> json) =>
      SpannerSettings(
        themeMode: (json['themeMode'] as String?) ?? 'system',
        selectedThemeId: (json['selectedThemeId'] as String?) ?? 'recorp-mint',
        defaultEndpoint:
            (json['defaultEndpoint'] as String?) ?? 'tcp/localhost:6699',
        discoveryTimeoutMs: (json['discoveryTimeoutMs'] as num?)?.toInt() ?? 1500,
        autoScrollLogs: (json['autoScrollLogs'] as bool?) ?? true,
        maxLogLines: (json['maxLogLines'] as num?)?.toInt() ?? 250,
        overviewDashboardLayout: _decodeLayout(json['overviewDashboardLayout']),
        remoteDashboardLayout: _decodeLayout(json['remoteDashboardLayout']),
      );

  Map<String, dynamic> toJson() => {
        'themeMode': themeMode,
        'selectedThemeId': selectedThemeId,
        'defaultEndpoint': defaultEndpoint,
        'discoveryTimeoutMs': discoveryTimeoutMs,
        'autoScrollLogs': autoScrollLogs,
        'maxLogLines': maxLogLines,
        if (overviewDashboardLayout != null)
          'overviewDashboardLayout': overviewDashboardLayout,
        if (remoteDashboardLayout != null)
          'remoteDashboardLayout': remoteDashboardLayout,
      };
}

/// Offline fallback theme presets matching `core/themes/*.json`.
const List<FrbThemePreset> bundledSystemThemes = [
  FrbThemePreset(
    id: 'recorp-mint',
    name: 'ReCorp Mint',
    brightness: 'dark',
    backgroundArgb: 0xFF000000,
    surfaceArgb: 0xFF101820,
    primaryArgb: 0xFF7CCF9E,
    textArgb: 0xFFF2F6FA,
    mutedTextArgb: 0xFF9EAAB8,
    focusBorderArgb: 0xFF7CCF9E,
    dangerArgb: 0xFFFF5A5F,
  ),
  FrbThemePreset(
    id: 'amber-oled',
    name: 'Amber OLED',
    brightness: 'dark',
    backgroundArgb: 0xFF000000,
    surfaceArgb: 0xFF18120A,
    primaryArgb: 0xFFFFB347,
    textArgb: 0xFFFCF5E8,
    mutedTextArgb: 0xFFBAA68A,
    focusBorderArgb: 0xFFFFB347,
    dangerArgb: 0xFFFF5454,
  ),
  FrbThemePreset(
    id: 'cobalt-hud',
    name: 'Cobalt HUD',
    brightness: 'dark',
    backgroundArgb: 0xFF040810,
    surfaceArgb: 0xFF0E182A,
    primaryArgb: 0xFF5AA9FF,
    textArgb: 0xFFEEF5FF,
    mutedTextArgb: 0xFF94A8C4,
    focusBorderArgb: 0xFF5AA9FF,
    dangerArgb: 0xFFFF5C6C,
  ),
  FrbThemePreset(
    id: 'light-lab',
    name: 'Light Lab',
    brightness: 'light',
    backgroundArgb: 0xFFF4F8F6,
    surfaceArgb: 0xFFFFFFFF,
    primaryArgb: 0xFF2D8B5F,
    textArgb: 0xFF121C18,
    mutedTextArgb: 0xFF5C6E66,
    focusBorderArgb: 0xFF2D8B5F,
    dangerArgb: 0xFFD32F2F,
  ),
];

/// Theme presets fetched from Warehouse `core/themes/` when connected, with offline fallback.
final systemThemesProvider = FutureProvider<List<FrbThemePreset>>((ref) async {
  final connected = ref.watch(cloverSessionProvider.select((s) => s.connected));
  if (!connected) return bundledSystemThemes;
  try {
    final remote = await frbListThemes();
    return remote.isNotEmpty ? remote : bundledSystemThemes;
  } catch (_) {
    return bundledSystemThemes;
  }
});

/// Manages persistent [SpannerSettings] in [SharedPreferences].
class SpannerSettingsNotifier extends AsyncNotifier<SpannerSettings> {
  static const _prefsKey = 'clover_spanner_settings_v1';

  @override
  Future<SpannerSettings> build() async {
    final prefs = await SharedPreferences.getInstance();
    final raw = prefs.getString(_prefsKey);
    if (raw == null || raw.isEmpty) return const SpannerSettings();
    return SpannerSettings.fromJson(jsonDecode(raw) as Map<String, dynamic>);
  }

  Future<void> updateSettings(SpannerSettings next) async {
    state = AsyncData(next);
    final prefs = await SharedPreferences.getInstance();
    await prefs.setString(_prefsKey, jsonEncode(next.toJson()));
  }
}

/// Riverpod provider for [SpannerSettings].
final spannerSettingsProvider =
    AsyncNotifierProvider<SpannerSettingsNotifier, SpannerSettings>(
  SpannerSettingsNotifier.new,
);
