import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:spanner/features/wizard/components/shell.dart';
import 'package:spanner/services/clover_state.dart';
import 'package:spanner/src/rust/frb_api.dart';
import 'package:spanner/src/rust/models.dart';

/// A single gesture/output entry configured inside a `FusionDomain`.
class FusionGestureEntry {
  final String id;
  final String stateLabel;
  final String targetId;
  final String prettyName;
  final List<String> components;
  final double sensitivity;
  final double deadzone;
  final Map<String, dynamic>? baseline;

  const FusionGestureEntry({
    required this.id,
    required this.stateLabel,
    required this.targetId,
    required this.prettyName,
    this.components = const [],
    this.sensitivity = 1.0,
    this.deadzone = 0.05,
    this.baseline,
  });

  bool get isCalibrated => baseline != null;

  FusionGestureEntry copyWith({
    String? stateLabel,
    String? targetId,
    String? prettyName,
    List<String>? components,
    double? sensitivity,
    double? deadzone,
    Map<String, dynamic>? baseline,
  }) {
    return FusionGestureEntry(
      id: id,
      stateLabel: stateLabel ?? this.stateLabel,
      targetId: targetId ?? this.targetId,
      prettyName: prettyName ?? this.prettyName,
      components: components ?? this.components,
      sensitivity: sensitivity ?? this.sensitivity,
      deadzone: deadzone ?? this.deadzone,
      baseline: baseline ?? this.baseline,
    );
  }

  Map<String, dynamic> toJson() => {
    'id': id,
    'state_label': stateLabel,
    'target_id': targetId,
    'pretty_name': prettyName,
    'components': components,
    'sensitivity': sensitivity,
    'deadzone': deadzone,
    if (baseline != null) 'baseline': baseline,
  };

  factory FusionGestureEntry.fromJson(Map<String, dynamic> json) {
    return FusionGestureEntry(
      id: (json['id'] ?? json['target_id'] ?? 'entry').toString(),
      stateLabel: (json['state_label'] ?? 'NEUTRAL').toString(),
      targetId: (json['target_id'] ?? 'com.reboot-codes.clover.CORE.neutral')
          .toString(),
      prettyName: (json['pretty_name'] ?? json['target_id'] ?? 'Gesture')
          .toString(),
      components: (json['components'] is List)
          ? (json['components'] as List).map((e) => e.toString()).toList()
          : const [],
      sensitivity: (json['sensitivity'] as num?)?.toDouble() ?? 1.0,
      deadzone: (json['deadzone'] as num?)?.toDouble() ?? 0.05,
      baseline: json['baseline'] is Map<String, dynamic>
          ? json['baseline'] as Map<String, dynamic>
          : null,
    );
  }
}

/// A configurable `FusionDomain` (e.g., Emotions -> Gestures, Audio -> LEDs).
class FusionDomainEntry {
  final String id;
  final String name;
  final String targetKind; // 'gestures' or 'indicators'
  final List<FusionGestureEntry> gestures;

  const FusionDomainEntry({
    required this.id,
    required this.name,
    this.targetKind = 'gestures',
    this.gestures = const [],
  });

  FusionDomainEntry copyWith({
    String? name,
    String? targetKind,
    List<FusionGestureEntry>? gestures,
  }) {
    return FusionDomainEntry(
      id: id,
      name: name ?? this.name,
      targetKind: targetKind ?? this.targetKind,
      gestures: gestures ?? this.gestures,
    );
  }

  Map<String, dynamic> toJson() => {
    'id': id,
    'name': name,
    'target_kind': targetKind,
    'gestures': gestures.map((g) => g.toJson()).toList(),
  };

  factory FusionDomainEntry.fromJson(Map<String, dynamic> json) {
    final rawGestures = json['gestures'];
    final parsedGestures = (rawGestures is List)
        ? rawGestures
              .whereType<Map<String, dynamic>>()
              .map(FusionGestureEntry.fromJson)
              .toList()
        : <FusionGestureEntry>[];
    return FusionDomainEntry(
      id: (json['id'] ?? 'emotions').toString(),
      name: (json['name'] ?? 'Emotions').toString(),
      targetKind: (json['target_kind'] ?? 'gestures').toString(),
      gestures: parsedGestures,
    );
  }
}

/// Splits a gesture RFQDN like `com.reboot-codes.clover.CORE.happy` into
/// `(repoOrBase, shortId)` by matching known repo IDs or the leading RFQDN prefix,
/// preferring the repo's pretty `name` when available.
({String repo, String shortId}) formatGestureMetadata(
  String gestureId,
  List<FrbRepoEntry> repos,
) {
  for (final r in repos) {
    final prefix = '${r.id}.';
    if (gestureId.toLowerCase().startsWith(prefix.toLowerCase())) {
      final pretty = (r.name != null && r.name!.trim().isNotEmpty)
          ? r.name!.trim()
          : r.id;
      return (repo: pretty, shortId: gestureId.substring(prefix.length));
    }
  }
  final lastDot = gestureId.lastIndexOf('.');
  if (lastDot > 0 && lastDot < gestureId.length - 1) {
    final basePrefix = gestureId.substring(0, lastDot);
    for (final r in repos) {
      if (r.id.toLowerCase() == basePrefix.toLowerCase() ||
          basePrefix.toLowerCase().endsWith('.${r.id.toLowerCase()}')) {
        final pretty = (r.name != null && r.name!.trim().isNotEmpty)
            ? r.name!.trim()
            : r.id;
        return (repo: pretty, shortId: gestureId.substring(lastDot + 1));
      }
    }
    return (
      repo: basePrefix,
      shortId: gestureId.substring(lastDot + 1),
    );
  }
  return (repo: 'local', shortId: gestureId);
}

/// Shared state across the 5-page SensorFusion setup wizard series.
class SensorFusionWizardState {
  final bool loading;
  final bool saving;
  final String? statusMessage;
  final List<FusionDomainEntry> domains;
  final String selectedDomainId;
  final String? selectedGestureId;
  final List<ModuleSummary> modules;
  final List<GestureCatalogItem> availableGestures;
  final List<FrbRepoEntry> repos;
  final Map<String, dynamic> latestAlertsByComponent;

  const SensorFusionWizardState({
    this.loading = false,
    this.saving = false,
    this.statusMessage,
    this.domains = const [
      FusionDomainEntry(
        id: 'emotions',
        name: 'Emotions',
        targetKind: 'gestures',
        gestures: [
          FusionGestureEntry(
            id: 'neutral',
            stateLabel: 'NEUTRAL',
            targetId: 'com.reboot-codes.clover.CORE.neutral',
            prettyName: 'Neutral',
          ),
        ],
      ),
    ],
    this.selectedDomainId = 'emotions',
    this.selectedGestureId,
    this.modules = const [],
    this.availableGestures = const [],
    this.repos = const [],
    this.latestAlertsByComponent = const {},
  });

  FusionDomainEntry? get activeDomain {
    for (final d in domains) {
      if (d.id == selectedDomainId) return d;
    }
    return domains.isNotEmpty ? domains.first : null;
  }

  FusionGestureEntry? get activeGesture {
    final d = activeDomain;
    if (d == null) return null;
    for (final g in d.gestures) {
      if (g.id == selectedGestureId) return g;
    }
    return d.gestures.isNotEmpty ? d.gestures.first : null;
  }

  SensorFusionWizardState copyWith({
    bool? loading,
    bool? saving,
    String? statusMessage,
    bool clearStatus = false,
    List<FusionDomainEntry>? domains,
    String? selectedDomainId,
    String? selectedGestureId,
    List<ModuleSummary>? modules,
    List<GestureCatalogItem>? availableGestures,
    List<FrbRepoEntry>? repos,
    Map<String, dynamic>? latestAlertsByComponent,
  }) {
    return SensorFusionWizardState(
      loading: loading ?? this.loading,
      saving: saving ?? this.saving,
      statusMessage: clearStatus ? null : (statusMessage ?? this.statusMessage),
      domains: domains ?? this.domains,
      selectedDomainId: selectedDomainId ?? this.selectedDomainId,
      selectedGestureId: selectedGestureId ?? this.selectedGestureId,
      modules: modules ?? this.modules,
      availableGestures: availableGestures ?? this.availableGestures,
      repos: repos ?? this.repos,
      latestAlertsByComponent:
          latestAlertsByComponent ?? this.latestAlertsByComponent,
    );
  }
}

class SensorFusionWizardNotifier extends Notifier<SensorFusionWizardState> {
  StreamSubscription<ComponentAlertEvent>? _alertSub;
  bool _loadedOnce = false;

  @override
  SensorFusionWizardState build() {
    ref.onDispose(() {
      _alertSub?.cancel();
    });
    return const SensorFusionWizardState();
  }

  Future<void> ensureLoaded() async {
    if (_loadedOnce) return;
    _loadedOnce = true;
    await loadInstanceData();
  }

  Future<void> loadInstanceData() async {
    final session = ref.read(cloverSessionProvider);
    if (!session.connected) {
      state = state.copyWith(
        loading: false,
        statusMessage: 'Connect to a CloverHub instance to load components.',
      );
      return;
    }

    state = state.copyWith(loading: true, clearStatus: true);

    try {
      final modules = await frbListModules();
      if (!ref.mounted) return;
      final gestures = await frbListGestures();
      if (!ref.mounted) return;
      final repos = await frbListRepos().catchError((_) => <FrbRepoEntry>[]);
      if (!ref.mounted) return;
      final existing = await frbListSensorFusionResponses();
      if (!ref.mounted) return;

      final loadedDomains = <FusionDomainEntry>[];
      for (final item in existing) {
        if (item.id.startsWith('domain:')) {
          final parsed = jsonDecode(item.jsonValue);
          if (parsed is Map<String, dynamic>) {
            loadedDomains.add(FusionDomainEntry.fromJson(parsed));
          }
        }
      }

      _alertSub?.cancel();
      _alertSub = frbSubscribeAlerts().listen((evt) {
        if (!ref.mounted) return;
        try {
          final decoded = jsonDecode(evt.payloadJson);
          if (decoded is Map<String, dynamic>) {
            final parts = evt.keyExpr.split('/');
            final byIdComp =
                (parts.length >= 3 &&
                    parts.last == 'alerts' &&
                    parts[parts.length - 3] == 'by-id')
                ? parts[parts.length - 2]
                : null;
            final compId =
                (byIdComp ??
                        decoded['component_id'] ??
                        decoded['componentId'] ??
                        'unknown')
                    .toString();
            final nextAlerts = Map<String, dynamic>.from(
              state.latestAlertsByComponent,
            );
            nextAlerts[compId] = decoded;
            state = state.copyWith(latestAlertsByComponent: nextAlerts);
          }
        } catch (_) {}
      });

      final domains = loadedDomains.isEmpty ? state.domains : loadedDomains;
      state = state.copyWith(
        loading: false,
        domains: domains,
        selectedDomainId: domains.first.id,
        modules: modules,
        availableGestures: gestures,
        repos: repos,
      );
    } catch (e) {
      if (!ref.mounted) return;
      state = state.copyWith(
        loading: false,
        statusMessage: 'Failed to load SensorFusion setup data: $e',
      );
    }
  }

  void selectDomain(String domainId) {
    state = state.copyWith(selectedDomainId: domainId, clearStatus: true);
  }

  void addDomain({required String name, required String targetKind}) {
    final slug = name
        .trim()
        .toLowerCase()
        .replaceAll(RegExp(r'[^a-z0-9]+'), '_')
        .replaceAll(RegExp(r'^_+|_+$'), '');
    final id = slug.isEmpty
        ? 'domain_${DateTime.now().millisecondsSinceEpoch}'
        : slug;
    if (state.domains.any((d) => d.id == id)) return;
    final next = [
      ...state.domains,
      FusionDomainEntry(id: id, name: name.trim(), targetKind: targetKind),
    ];
    state = state.copyWith(domains: next, selectedDomainId: id);
  }

  Future<void> deleteDomain(String domainId) async {
    final next = state.domains.where((d) => d.id != domainId).toList();
    final nextSelected = next.isNotEmpty ? next.first.id : '';
    state = state.copyWith(domains: next, selectedDomainId: nextSelected);
    try {
      await frbRemoveSensorFusionResponse(id: 'domain:$domainId');
    } catch (_) {}
  }

  void selectGesture(String gestureId) {
    state = state.copyWith(selectedGestureId: gestureId, clearStatus: true);
  }

  void addGestureToActiveDomain({
    required String stateLabel,
    required String targetId,
    required String prettyName,
  }) {
    final domain = state.activeDomain;
    if (domain == null) return;
    final entryId =
        '${targetId}_${DateTime.now().millisecondsSinceEpoch % 100000}';
    final entry = FusionGestureEntry(
      id: entryId,
      stateLabel: stateLabel.toUpperCase(),
      targetId: targetId,
      prettyName: prettyName.isEmpty ? targetId : prettyName,
    );
    _replaceDomain(domain.copyWith(gestures: [...domain.gestures, entry]));
    state = state.copyWith(selectedGestureId: entryId);
  }

  void deleteGestureFromActiveDomain(String gestureId) {
    final domain = state.activeDomain;
    if (domain == null) return;
    _replaceDomain(
      domain.copyWith(
        gestures: domain.gestures.where((g) => g.id != gestureId).toList(),
      ),
    );
  }

  void toggleComponentForActiveGesture(String compId, bool enabled) {
    final g = state.activeGesture;
    if (g == null) return;
    final nextComps = Set<String>.from(g.components);
    if (enabled) {
      nextComps.add(compId);
    } else {
      nextComps.remove(compId);
    }
    _replaceActiveGesture(g.copyWith(components: nextComps.toList()));
  }

  void setActiveGestureSensitivity(double v) {
    final g = state.activeGesture;
    if (g != null) _replaceActiveGesture(g.copyWith(sensitivity: v));
  }

  void setActiveGestureDeadzone(double v) {
    final g = state.activeGesture;
    if (g != null) _replaceActiveGesture(g.copyWith(deadzone: v));
  }

  Future<bool> calibrateAndSaveActiveGesture() async {
    final domain = state.activeDomain;
    final g = state.activeGesture;
    if (domain == null || g == null) return false;

    final snapshot = <String, dynamic>{};
    for (final compId in g.components) {
      if (state.latestAlertsByComponent.containsKey(compId)) {
        snapshot[compId] = state.latestAlertsByComponent[compId];
      }
    }
    _replaceActiveGesture(g.copyWith(baseline: snapshot));
    await saveActiveDomain();
    return true;
  }

  Future<void> saveActiveDomain() async {
    final domain = state.activeDomain;
    if (domain == null) return;
    state = state.copyWith(saving: true, clearStatus: true);
    try {
      await frbUpsertSensorFusionResponse(
        id: 'domain:${domain.id}',
        jsonValue: jsonEncode(domain.toJson()),
      );
      if (!ref.mounted) return;
      state = state.copyWith(
        saving: false,
        statusMessage: 'Saved domain "${domain.name}".',
      );
    } catch (e) {
      if (!ref.mounted) return;
      state = state.copyWith(
        saving: false,
        statusMessage: 'Failed to save "${domain.name}": $e',
      );
    }
  }

  void _replaceDomain(FusionDomainEntry updated) {
    final next = state.domains
        .map((d) => d.id == updated.id ? updated : d)
        .toList();
    state = state.copyWith(domains: next);
  }

  void _replaceActiveGesture(FusionGestureEntry updated) {
    final domain = state.activeDomain;
    if (domain == null) return;
    final nextGestures = domain.gestures
        .map((g) => g.id == updated.id ? updated : g)
        .toList();
    _replaceDomain(domain.copyWith(gestures: nextGestures));
  }
}

final sensorFusionWizardProvider =
    NotifierProvider.autoDispose<
      SensorFusionWizardNotifier,
      SensorFusionWizardState
    >(SensorFusionWizardNotifier.new);

/// Step 1: Introduction to SensorFusion multi-domain calibration.
class WizardSensorFusionIntro extends ConsumerStatefulWidget {
  const WizardSensorFusionIntro({super.key});

  @override
  ConsumerState<WizardSensorFusionIntro> createState() =>
      _WizardSensorFusionIntroState();
}

class _WizardSensorFusionIntroState
    extends ConsumerState<WizardSensorFusionIntro> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      ref.read(wizardProvider.notifier).setStepValid(true);
      ref.read(sensorFusionWizardProvider.notifier).ensureLoaded();
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.all(24.0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('SensorFusion Setup', style: theme.textTheme.headlineMedium),
          const SizedBox(height: 12),
          Text(
            'SensorFusion maps live Alerting Components (such as VL53L5CX ToF depth maps, touch pads, IMU, and microphones) into continuous gesture and indicator intensities across one or more domains.',
            style: theme.textTheme.bodyLarge,
          ),
          const SizedBox(height: 20),
          const ListTile(
            leading: Icon(Icons.layers),
            title: Text('1. Manage Domains'),
            subtitle: Text(
              'Add, delete, or pick domains (e.g., Emotions -> Gestures, Audio -> LEDs).',
            ),
          ),
          const ListTile(
            leading: Icon(Icons.animation),
            title: Text('2. Select Gestures'),
            subtitle: Text(
              'Search and filter gestures from your synced repositories.',
            ),
          ),
          const ListTile(
            leading: Icon(Icons.sensors),
            title: Text('3. Select Alerting Components'),
            subtitle: Text(
              'Filter and bind the sensors that drive each gesture.',
            ),
          ),
          const ListTile(
            leading: Icon(Icons.tune),
            title: Text('4. Calibrate Live'),
            subtitle: Text(
              'Get into position while watching live sensor updates, then calibrate.',
            ),
          ),
        ],
      ),
    );
  }
}

/// Step 2: Manage the list of SensorFusion Domains (add, delete, select).
class WizardSensorFusionDomains extends ConsumerStatefulWidget {
  const WizardSensorFusionDomains({super.key});

  @override
  ConsumerState<WizardSensorFusionDomains> createState() =>
      _WizardSensorFusionDomainsState();
}

class _WizardSensorFusionDomainsState
    extends ConsumerState<WizardSensorFusionDomains> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      ref.read(wizardProvider.notifier).setStepValid(true);
      ref.read(sensorFusionWizardProvider.notifier).ensureLoaded();
    });
  }

  Future<void> _showAddDomainDialog() async {
    final nameCtrl = TextEditingController();
    var targetKind = 'gestures';
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setDialogState) => AlertDialog(
          title: const Text('Add SensorFusion Domain'),
          content: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              TextField(
                controller: nameCtrl,
                decoration: const InputDecoration(
                  labelText: 'Domain Name',
                  hintText: 'e.g. Emotions, Audio LEDs',
                ),
              ),
              const SizedBox(height: 12),
              DropdownButtonFormField<String>(
                initialValue: targetKind,
                decoration: const InputDecoration(labelText: 'Output Kind'),
                items: const [
                  DropdownMenuItem(value: 'gestures', child: Text('Gestures')),
                  DropdownMenuItem(
                    value: 'indicators',
                    child: Text('Indicators / LEDs'),
                  ),
                ],
                onChanged: (v) {
                  if (v != null) setDialogState(() => targetKind = v);
                },
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(ctx).pop(false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(ctx).pop(true),
              child: const Text('Add'),
            ),
          ],
        ),
      ),
    );
    if (confirmed == true && nameCtrl.text.trim().isNotEmpty) {
      ref
          .read(sensorFusionWizardProvider.notifier)
          .addDomain(name: nameCtrl.text, targetKind: targetKind);
    }
    nameCtrl.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final sfState = ref.watch(sensorFusionWizardProvider);
    final notifier = ref.read(sensorFusionWizardProvider.notifier);

    return Padding(
      padding: const EdgeInsets.all(24.0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'SensorFusion Domains',
                      style: theme.textTheme.headlineSmall,
                    ),
                    const SizedBox(height: 4),
                    Text(
                      'Select a domain to configure its gestures, or add/delete domains.',
                      style: theme.textTheme.bodyMedium?.copyWith(
                        color: theme.colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
              FilledButton.tonalIcon(
                onPressed: _showAddDomainDialog,
                icon: const Icon(Icons.add),
                label: const Text('Add Domain'),
              ),
            ],
          ),
          const SizedBox(height: 16),
          Expanded(
            child: sfState.domains.isEmpty
                ? const Center(
                    child: Text('No domains configured. Add one to begin.'),
                  )
                : ListView.separated(
                    itemCount: sfState.domains.length,
                    separatorBuilder: (_, _) => const Divider(height: 1),
                    itemBuilder: (context, index) {
                      final domain = sfState.domains[index];
                      final selected = domain.id == sfState.selectedDomainId;
                      return ListTile(
                        selected: selected,
                        leading: Icon(
                          domain.targetKind == 'indicators'
                              ? Icons.lightbulb_outline
                              : Icons.animation,
                        ),
                        title: Text(domain.name),
                        subtitle: Text(
                          '${domain.targetKind} • ${domain.gestures.length} gesture(s)',
                        ),
                        trailing: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            IconButton(
                              tooltip: 'Delete domain',
                              icon: const Icon(Icons.delete_outline),
                              onPressed: () => notifier.deleteDomain(domain.id),
                            ),
                            FilledButton(
                              onPressed: () {
                                notifier.selectDomain(domain.id);
                                ref.read(wizardProvider.notifier).nextStep();
                              },
                              child: const Text('Configure'),
                            ),
                          ],
                        ),
                        onTap: () => notifier.selectDomain(domain.id),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}

/// Step 3: Modifiable list of gestures/outputs inside the selected domain,
/// with searchable & filterable gesture picker showing repo + short ID metadata.
class WizardSensorFusionGestures extends ConsumerStatefulWidget {
  const WizardSensorFusionGestures({super.key});

  @override
  ConsumerState<WizardSensorFusionGestures> createState() =>
      _WizardSensorFusionGesturesState();
}

class _WizardSensorFusionGesturesState
    extends ConsumerState<WizardSensorFusionGestures> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      ref.read(wizardProvider.notifier).setStepValid(true);
      ref.read(sensorFusionWizardProvider.notifier).ensureLoaded();
    });
  }

  Future<void> _showAddGestureDialog(SensorFusionWizardState sfState) async {
    final catalog = sfState.availableGestures;
    var search = '';
    var repoFilter = 'All';
    var animFilter = 'All';
    var selectedTarget = catalog.isNotEmpty
        ? catalog.first.id
        : 'com.reboot-codes.clover.CORE.neutral';
    final stateCtrl = TextEditingController(
      text: catalog.isNotEmpty ? catalog.first.name.toUpperCase() : 'NEUTRAL',
    );
    final prettyCtrl = TextEditingController(
      text: catalog.isNotEmpty ? catalog.first.name : 'Neutral',
    );

    final allRepos = <String>{
      'All',
      ...catalog.map((g) => formatGestureMetadata(g.id, sfState.repos).repo),
    }.toList();
    final allAnims = <String>{
      'All',
      ...catalog.map((g) => g.animType).where((a) => a.isNotEmpty),
    }.toList();

    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setDialogState) {
          final filtered = catalog.where((g) {
            final meta = formatGestureMetadata(g.id, sfState.repos);
            if (repoFilter != 'All' && meta.repo != repoFilter) return false;
            if (animFilter != 'All' && g.animType != animFilter) return false;
            if (search.isNotEmpty) {
              final q = search.toLowerCase();
              return g.name.toLowerCase().contains(q) ||
                  g.id.toLowerCase().contains(q) ||
                  meta.shortId.toLowerCase().contains(q);
            }
            return true;
          }).toList();

          return AlertDialog(
            title: const Text('Select Gesture / Output'),
            content: SizedBox(
              width: 520,
              height: 440,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  TextField(
                    decoration: const InputDecoration(
                      prefixIcon: Icon(Icons.search),
                      labelText: 'Search gestures by name or ID',
                      isDense: true,
                    ),
                    onChanged: (v) => setDialogState(() => search = v),
                  ),
                  const SizedBox(height: 8),
                  Row(
                    children: [
                      Expanded(
                        child: DropdownButtonFormField<String>(
                          initialValue: repoFilter,
                          isExpanded: true,
                          decoration: const InputDecoration(
                            labelText: 'Repo',
                            isDense: true,
                          ),
                          items: allRepos
                              .map(
                                (r) => DropdownMenuItem(
                                  value: r,
                                  child: Text(
                                    r,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                ),
                              )
                              .toList(),
                          onChanged: (v) {
                            if (v != null) setDialogState(() => repoFilter = v);
                          },
                        ),
                      ),
                      const SizedBox(width: 8),
                      Expanded(
                        child: DropdownButtonFormField<String>(
                          initialValue: animFilter,
                          isExpanded: true,
                          decoration: const InputDecoration(
                            labelText: 'Animation Type',
                            isDense: true,
                          ),
                          items: allAnims
                              .map(
                                (a) =>
                                    DropdownMenuItem(value: a, child: Text(a)),
                              )
                              .toList(),
                          onChanged: (v) {
                            if (v != null) setDialogState(() => animFilter = v);
                          },
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 8),
                  Expanded(
                    child: filtered.isEmpty
                        ? const Center(
                            child: Text(
                              'No gestures match the current filters.',
                            ),
                          )
                        : ListView.separated(
                            itemCount: filtered.length,
                            separatorBuilder: (_, _) =>
                                const Divider(height: 1),
                            itemBuilder: (ctx, i) {
                              final g = filtered[i];
                              final meta = formatGestureMetadata(
                                g.id,
                                sfState.repos,
                              );
                              final isSelected = g.id == selectedTarget;
                              return ListTile(
                                dense: true,
                                selected: isSelected,
                                title: Text(g.name),
                                subtitle: Text(
                                  '${meta.repo} • ${meta.shortId} (${g.animType}, ${g.durationMs.toInt()}ms)',
                                ),
                                trailing: isSelected
                                    ? const Icon(Icons.check_circle)
                                    : null,
                                onTap: () {
                                  setDialogState(() {
                                    selectedTarget = g.id;
                                    prettyCtrl.text = g.name;
                                    stateCtrl.text = g.name.toUpperCase();
                                  });
                                },
                              );
                            },
                          ),
                  ),
                  const SizedBox(height: 8),
                  Row(
                    children: [
                      Expanded(
                        child: TextField(
                          controller: stateCtrl,
                          decoration: const InputDecoration(
                            labelText: 'State Label',
                            isDense: true,
                          ),
                        ),
                      ),
                      const SizedBox(width: 8),
                      Expanded(
                        child: TextField(
                          controller: prettyCtrl,
                          decoration: const InputDecoration(
                            labelText: 'Pretty Name',
                            isDense: true,
                          ),
                        ),
                      ),
                    ],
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
                child: const Text('Add & Select Sensors'),
              ),
            ],
          );
        },
      ),
    );

    if (confirmed == true) {
      ref
          .read(sensorFusionWizardProvider.notifier)
          .addGestureToActiveDomain(
            stateLabel: stateCtrl.text.trim(),
            targetId: selectedTarget,
            prettyName: prettyCtrl.text.trim(),
          );
      if (mounted) {
        ref.read(wizardProvider.notifier).nextStep();
      }
    }
    stateCtrl.dispose();
    prettyCtrl.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final sfState = ref.watch(sensorFusionWizardProvider);
    final notifier = ref.read(sensorFusionWizardProvider.notifier);
    final domain = sfState.activeDomain;

    return Padding(
      padding: const EdgeInsets.all(24.0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Gestures in "${domain?.name ?? 'Domain'}"',
                      style: theme.textTheme.headlineSmall,
                    ),
                    const SizedBox(height: 4),
                    Text(
                      'Add, remove, or calibrate gestures. Hit Back to return to the domain list.',
                      style: theme.textTheme.bodyMedium?.copyWith(
                        color: theme.colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
              FilledButton.tonalIcon(
                onPressed: domain == null
                    ? null
                    : () => _showAddGestureDialog(sfState),
                icon: const Icon(Icons.add),
                label: const Text('Add Gesture'),
              ),
            ],
          ),
          const SizedBox(height: 16),
          Expanded(
            child: domain == null || domain.gestures.isEmpty
                ? const Center(
                    child: Text('No gestures configured in this domain yet.'),
                  )
                : ListView.separated(
                    itemCount: domain.gestures.length,
                    separatorBuilder: (_, _) => const Divider(height: 1),
                    itemBuilder: (context, index) {
                      final g = domain.gestures[index];
                      final meta = formatGestureMetadata(
                        g.targetId,
                        sfState.repos,
                      );
                      return ListTile(
                        leading: Icon(
                          g.isCalibrated
                              ? Icons.check_circle
                              : Icons.radio_button_unchecked,
                          color: g.isCalibrated ? Colors.green : Colors.grey,
                        ),
                        title: Text('${g.prettyName} (${g.stateLabel})'),
                        subtitle: Text(
                          '${meta.repo} • ${meta.shortId} • ${g.components.length} sensor(s) • ${g.isCalibrated ? 'Calibrated' : 'Not calibrated'}',
                        ),
                        trailing: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            IconButton(
                              tooltip: 'Sensors & Calibrate',
                              icon: const Icon(Icons.tune),
                              onPressed: () {
                                notifier.selectGesture(g.id);
                                ref.read(wizardProvider.notifier).nextStep();
                              },
                            ),
                            IconButton(
                              tooltip: 'Delete gesture',
                              icon: const Icon(Icons.delete_outline),
                              onPressed: () =>
                                  notifier.deleteGestureFromActiveDomain(g.id),
                            ),
                          ],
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

/// Step 4: Dedicated Component Selection with search & kind filters for the active gesture.
class WizardSensorFusionComponents extends ConsumerStatefulWidget {
  const WizardSensorFusionComponents({super.key});

  @override
  ConsumerState<WizardSensorFusionComponents> createState() =>
      _WizardSensorFusionComponentsState();
}

class _WizardSensorFusionComponentsState
    extends ConsumerState<WizardSensorFusionComponents> {
  String _search = '';
  String _kindFilter = 'All';

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      ref.read(wizardProvider.notifier).setStepValid(true);
      ref.read(sensorFusionWizardProvider.notifier).ensureLoaded();
    });
  }

  List<ComponentSummary> _alertingComponents(List<ModuleSummary> modules) {
    final result = <ComponentSummary>[];
    for (final m in modules) {
      for (final c in m.componentDetails) {
        if (c.componentKind == 'SensorComponent' ||
            c.componentKind == 'AudioInputComponent' ||
            c.componentKind == 'CameraComponent') {
          result.add(c);
        }
      }
    }
    return result;
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final sfState = ref.watch(sensorFusionWizardProvider);
    final notifier = ref.read(sensorFusionWizardProvider.notifier);
    final gesture = sfState.activeGesture;
    final allComponents = _alertingComponents(sfState.modules);

    final filtered = allComponents.where((c) {
      if (_kindFilter != 'All' && c.componentKind != _kindFilter) return false;
      if (_search.isNotEmpty) {
        final q = _search.toLowerCase();
        return c.name.toLowerCase().contains(q) ||
            c.id.toLowerCase().contains(q) ||
            c.location.toLowerCase().contains(q);
      }
      return true;
    }).toList();

    return Padding(
      padding: const EdgeInsets.all(24.0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Select Sensors for ${gesture?.prettyName ?? 'Gesture'}',
                      style: theme.textTheme.headlineSmall,
                    ),
                    const SizedBox(height: 4),
                    Text(
                      'Filter and choose which Alerting Components drive this gesture.',
                      style: theme.textTheme.bodyMedium?.copyWith(
                        color: theme.colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
              IconButton(
                onPressed: sfState.loading ? null : notifier.loadInstanceData,
                icon: const Icon(Icons.refresh),
                tooltip: 'Reload components',
              ),
            ],
          ),
          const SizedBox(height: 12),
          TextField(
            decoration: const InputDecoration(
              prefixIcon: Icon(Icons.search),
              labelText: 'Search components by name, ID, or location',
              isDense: true,
            ),
            onChanged: (v) => setState(() => _search = v),
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            children:
                [
                  'All',
                  'SensorComponent',
                  'AudioInputComponent',
                  'CameraComponent',
                ].map((kind) {
                  return ChoiceChip(
                    label: Text(
                      kind == 'All' ? 'All' : kind.replaceAll('Component', ''),
                    ),
                    selected: _kindFilter == kind,
                    onSelected: (_) => setState(() => _kindFilter = kind),
                  );
                }).toList(),
          ),
          const SizedBox(height: 12),
          Expanded(
            child: sfState.loading
                ? const Center(child: CircularProgressIndicator())
                : filtered.isEmpty
                ? const Center(
                    child: Text(
                      'No matching Alerting Components found.',
                      textAlign: TextAlign.center,
                    ),
                  )
                : ListView.separated(
                    itemCount: filtered.length,
                    separatorBuilder: (_, _) => const Divider(height: 1),
                    itemBuilder: (context, index) {
                      final comp = filtered[index];
                      final checked =
                          gesture?.components.contains(comp.id) ?? false;
                      final hasLive = sfState.latestAlertsByComponent
                          .containsKey(comp.id);
                      return CheckboxListTile(
                        value: checked,
                        onChanged: gesture == null
                            ? null
                            : (val) => notifier.toggleComponentForActiveGesture(
                                comp.id,
                                val == true,
                              ),
                        title: Text(comp.name),
                        subtitle: Text(
                          '${comp.id} • ${comp.componentKind} • ${comp.location}',
                        ),
                        secondary: Icon(
                          hasLive ? Icons.sensors : Icons.sensors_off,
                          color: hasLive ? Colors.green : Colors.grey,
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

/// Step 5: Dedicated Calibration step showing live updates for the selected sensors.
class WizardSensorFusionBaselines extends ConsumerStatefulWidget {
  const WizardSensorFusionBaselines({super.key});

  @override
  ConsumerState<WizardSensorFusionBaselines> createState() =>
      _WizardSensorFusionBaselinesState();
}

class _WizardSensorFusionBaselinesState
    extends ConsumerState<WizardSensorFusionBaselines> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      ref.read(wizardProvider.notifier).setStepValid(true);
      ref.read(sensorFusionWizardProvider.notifier).ensureLoaded();
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final sfState = ref.watch(sensorFusionWizardProvider);
    final notifier = ref.read(sensorFusionWizardProvider.notifier);
    final gesture = sfState.activeGesture;

    if (gesture == null) {
      return const Center(child: Text('Select a gesture to calibrate.'));
    }

    return Padding(
      padding: const EdgeInsets.all(24.0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Calibrate: ${gesture.prettyName} (${gesture.stateLabel})',
            style: theme.textTheme.headlineSmall,
          ),
          const SizedBox(height: 4),
          Text(
            'Get into position while watching live updates from your selected sensors, then hit Calibrate.',
            style: theme.textTheme.bodyMedium?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
          if (sfState.statusMessage != null) ...[
            const SizedBox(height: 8),
            Text(
              sfState.statusMessage!,
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.primary,
              ),
            ),
          ],
          const SizedBox(height: 12),
          Expanded(
            child: ListView(
              children: [
                Text(
                  'Sensitivity: ${gesture.sensitivity.toStringAsFixed(2)}',
                  style: theme.textTheme.titleSmall,
                ),
                Slider(
                  value: gesture.sensitivity.clamp(0.1, 4.0),
                  min: 0.1,
                  max: 4.0,
                  divisions: 39,
                  onChanged: notifier.setActiveGestureSensitivity,
                ),
                Text(
                  'Deadzone: ${gesture.deadzone.toStringAsFixed(2)}',
                  style: theme.textTheme.titleSmall,
                ),
                Slider(
                  value: gesture.deadzone.clamp(0.0, 0.5),
                  min: 0.0,
                  max: 0.5,
                  divisions: 50,
                  onChanged: notifier.setActiveGestureDeadzone,
                ),
                const Divider(height: 20),
                Text(
                  'Live Sensor Updates (${gesture.components.length} selected)',
                  style: theme.textTheme.titleMedium,
                ),
                const SizedBox(height: 8),
                if (gesture.components.isEmpty)
                  const Text(
                    'No sensors selected for this gesture. Go Back to select sensors.',
                  ),
                ...gesture.components.map((compId) {
                  final live = sfState.latestAlertsByComponent[compId];
                  return Card(
                    child: ListTile(
                      leading: Icon(
                        live != null ? Icons.sensors : Icons.sensors_off,
                        color: live != null ? Colors.green : Colors.grey,
                      ),
                      title: Text(compId),
                      subtitle: Text(
                        live == null
                            ? 'Waiting for live alert...'
                            : jsonEncode(live),
                        maxLines: 3,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                  );
                }),
              ],
            ),
          ),
          const SizedBox(height: 12),
          Row(
            mainAxisAlignment: MainAxisAlignment.end,
            children: [
              FilledButton.icon(
                onPressed: sfState.saving
                    ? null
                    : () async {
                        final ok = await notifier
                            .calibrateAndSaveActiveGesture();
                        if (ok && context.mounted) {
                          ref
                              .read(wizardProvider.notifier)
                              .jumpToStep(WizardStep.sensorFusionGestures);
                        }
                      },
                icon: const Icon(Icons.fiber_manual_record),
                label: Text(
                  sfState.saving
                      ? 'Saving...'
                      : 'Calibrate & Return to Gestures',
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
