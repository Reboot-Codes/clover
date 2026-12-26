import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:spanner/components/pairing_qr_scanner.dart';
import 'package:spanner/components/window_controls.dart';
import 'package:spanner/services/clover_state.dart';

/// Action card metadata shown on [LandingPage].
class WelcomeAction {
  final IconData icon;
  final String label;
  final String description;
  final String path;
  final bool enabled;

  const WelcomeAction({
    required this.icon,
    required this.label,
    required this.description,
    required this.path,
    this.enabled = true,
  });
}

const List<WelcomeAction> defaultWelcomeActions = [
  WelcomeAction(
    icon: Icons.add_box,
    label: "Build",
    description: "Build a new Clover instance (coming soon).",
    path: "/wizard",
    enabled: false,
  ),
  WelcomeAction(
    icon: Icons.cloud,
    label: "Repo Management",
    description: "View and edit known repositories (coming soon).",
    path: "/repo_manager",
    enabled: false,
  ),
  WelcomeAction(
    icon: Icons.book,
    label: "Docs",
    description: "Read the Clover Manual.",
    path: "/docs",
  ),
];

class SubtleCardButton extends StatelessWidget {
  final Widget child;
  final void Function()? onTap;

  const SubtleCardButton({super.key, required this.child, this.onTap});

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Padding(
      padding: const EdgeInsets.only(bottom: 8.0),
      child: Material(
        color: theme.colorScheme.surfaceContainerLow,
        borderRadius: BorderRadius.circular(8),
        child: onTap != null
            ? InkWell(
                borderRadius: BorderRadius.circular(8),
                onTap: onTap,
                child: Padding(
                  padding: const EdgeInsets.all(12.0),
                  child: child,
                ),
              )
            : Padding(padding: const EdgeInsets.all(12.0), child: child),
      ),
    );
  }
}

/// Entrypoint landing screen displaying locally saved instances and quick actions.
class LandingPage extends ConsumerWidget {
  const LandingPage({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final theme = Theme.of(context);
    final bodyFontSize = theme.textTheme.bodyMedium?.fontSize ?? 14.0;
    final iconSize = (theme.iconTheme.size ?? 24.0) * 1.5;
    final savedInstancesAsync = ref.watch(savedInstancesProvider);

    return Scaffold(
      appBar: SpannerAppBar(
        title: const Text("Spanner"),
        actions: [
          Container(
            padding: EdgeInsetsGeometry.only(right: 6.0),
            child: IconButton(
              icon: Icon(Icons.settings_outlined),
              tooltip: "Settings",
              onPressed: () {
                context.push("/settings");
              },
            ),
          ),
          WindowControls(),
        ],
      ),
      body: Padding(
        padding: const EdgeInsets.all(16.0),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              "Welcome to Spanner, the official configuration tool for Clover.",
            ),
            const SizedBox(height: 24),
            Expanded(
              child: LayoutBuilder(
                builder: (context, constraints) {
                  final bool isSmall = constraints.maxWidth < 600;

                  final Widget connectionsCard = SizedBox(
                    width: double.infinity,
                    child: Card(
                      clipBehavior: .hardEdge,
                      child: Padding(
                        padding: const EdgeInsets.all(16.0),
                        child: Column(
                          crossAxisAlignment: .start,
                          mainAxisSize: .min,
                          children: [
                            SubtleCardButton(
                              child: Row(
                                children: [
                                  Expanded(
                                    child: Column(
                                      mainAxisSize: .min,
                                      crossAxisAlignment: .start,
                                      children: [
                                        Row(
                                          children: [
                                            Icon(Icons.star, size: iconSize),
                                            const SizedBox(width: 12),
                                            Expanded(
                                              child: Column(
                                                mainAxisSize: .min,
                                                crossAxisAlignment: .start,
                                                children: [
                                                  Text(
                                                    "Previously Connected",
                                                    style: TextStyle(
                                                      fontWeight: .bold,
                                                      fontSize:
                                                          bodyFontSize * 1.25,
                                                    ),
                                                  ),
                                                  Text(
                                                    "Previously paired instances.",
                                                    style: TextStyle(
                                                      color: Colors.grey,
                                                    ),
                                                  ),
                                                ],
                                              ),
                                            ),
                                          ],
                                        ),
                                      ],
                                    ),
                                  ),
                                  const SizedBox(height: 8),
                                ],
                              ),
                            ),

                            const SizedBox(height: 8),

                            savedInstancesAsync.when(
                              loading: () => const Padding(
                                padding: EdgeInsets.symmetric(vertical: 16.0),
                                child: LinearProgressIndicator(),
                              ),
                              error: (e, _) => Padding(
                                padding: const EdgeInsets.symmetric(
                                  vertical: 16.0,
                                ),
                                child: Text(
                                  "Failed to load saved instances: $e",
                                ),
                              ),
                              data: (savedInstances) {
                                if (savedInstances.isEmpty) {
                                  return const Padding(
                                    padding: EdgeInsets.symmetric(
                                      vertical: 16.0,
                                    ),
                                    child: Text(
                                      "No instances saved yet; connect to an existing instance for it to show up here!",
                                    ),
                                  );
                                }
                                return Column(
                                  mainAxisSize: MainAxisSize.min,
                                  children: savedInstances
                                      .map(
                                        (inst) => SubtleCardButton(
                                          child: Row(
                                            children: [
                                              const Icon(
                                                Icons.devices,
                                                size: 20,
                                              ),
                                              const SizedBox(width: 12),
                                              Expanded(
                                                child: Column(
                                                  crossAxisAlignment:
                                                      CrossAxisAlignment.start,
                                                  children: [
                                                    Text(
                                                      inst.label,
                                                      style: const TextStyle(
                                                        fontWeight:
                                                            FontWeight.w600,
                                                      ),
                                                    ),
                                                    Text(
                                                      inst.endpoints.isEmpty
                                                          ? "${inst.instanceId} (auto-scout)"
                                                          : "${inst.instanceId} • ${inst.endpoints.join(', ')}",
                                                      style: const TextStyle(
                                                        fontSize: 12,
                                                        color: Colors.grey,
                                                      ),
                                                      overflow:
                                                          TextOverflow.ellipsis,
                                                    ),
                                                  ],
                                                ),
                                              ),
                                              IconButton(
                                                icon: const Icon(
                                                  Icons.delete_outline,
                                                  size: 18,
                                                ),
                                                tooltip: "Forget instance",
                                                onPressed: () => ref
                                                    .read(
                                                      savedInstancesProvider
                                                          .notifier,
                                                    )
                                                    .removeInstance(
                                                      inst.instanceId,
                                                    ),
                                              ),
                                              const Icon(
                                                Icons.arrow_forward_ios,
                                                size: 14,
                                              ),
                                            ],
                                          ),
                                          onTap: () async {
                                            await ref
                                                .read(
                                                  cloverSessionProvider
                                                      .notifier,
                                                )
                                                .connect(
                                                  instanceId: inst.instanceId,
                                                  endpoints: inst.endpoints,
                                                );
                                            if (context.mounted) {
                                              context.push(
                                                "/configurator/${inst.instanceId}",
                                              );
                                            }
                                          },
                                        ),
                                      )
                                      .toList(),
                                );
                              },
                            ),

                            const Divider(),

                            SubtleCardButton(
                              child: Row(
                                children: [
                                  Icon(Icons.qr_code_scanner, size: iconSize),
                                  const SizedBox(width: 12),
                                  Expanded(
                                    child: Column(
                                      mainAxisSize: .min,
                                      crossAxisAlignment: .start,
                                      children: [
                                        Text(
                                          "Quick Connect",
                                          style: TextStyle(
                                            fontWeight: .bold,
                                            fontSize: bodyFontSize * 1.25,
                                          ),
                                        ),
                                        const Text(
                                          "Connect using a QR code.",
                                          style: TextStyle(
                                            color: Colors.grey,
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                  const Icon(Icons.arrow_forward_ios, size: 14),
                                ],
                              ),
                              onTap: () => showPairingQrDialog(
                                context,
                                ref,
                                navigateOnSuccess: true,
                              ),
                            ),

                            const SizedBox(height: 8),

                            SubtleCardButton(
                              child: Row(
                                children: [
                                  Icon(Icons.link, size: iconSize * 0.78),
                                  const SizedBox(width: 10),
                                  Expanded(
                                    child: Column(
                                      mainAxisSize: .min,
                                      crossAxisAlignment: .start,
                                      children: [
                                        Text(
                                          "Connect",
                                          style: TextStyle(
                                            fontWeight: .w600,
                                            fontSize: bodyFontSize * 0.95,
                                          ),
                                        ),
                                        Text(
                                          "Specify connection parameters manually",
                                          style: TextStyle(
                                            color: Colors.grey,
                                            fontSize: bodyFontSize * 0.85,
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                  const Icon(Icons.arrow_forward_ios, size: 12),
                                ],
                              ),
                              onTap: () =>
                                  context.push("/wizard?justConnect=true"),
                            ),
                          ],
                        ),
                      ),
                    ),
                  );

                  final Widget additionalActionsList = Column(
                    mainAxisSize: .min,
                    children: defaultWelcomeActions.map((action) {
                      return SizedBox(
                        width: double.infinity,
                        child: Opacity(
                          opacity: action.enabled ? 1.0 : 0.45,
                          child: Card(
                            clipBehavior: .hardEdge,
                            margin: const EdgeInsets.only(bottom: 12.0),
                            child: InkWell(
                              onTap: action.enabled
                                  ? () => context.push(action.path)
                                  : null,
                              child: Padding(
                                padding: const EdgeInsets.all(16.0),
                                child: Row(
                                  children: [
                                    Icon(
                                      action.icon,
                                      size: theme.iconTheme.size ?? 24.0,
                                    ),
                                    const SizedBox(width: 16),
                                    Expanded(
                                      child: Column(
                                        crossAxisAlignment: .start,
                                        mainAxisSize: .min,
                                        children: [
                                          Text(
                                            action.label,
                                            style: const TextStyle(
                                              fontWeight: .bold,
                                            ),
                                          ),
                                          const SizedBox(height: 4),
                                          Text(
                                            action.description,
                                            style: const TextStyle(
                                              color: Colors.grey,
                                            ),
                                          ),
                                        ],
                                      ),
                                    ),
                                    Icon(
                                      action.enabled
                                          ? Icons.chevron_right
                                          : Icons.lock_outline,
                                    ),
                                  ],
                                ),
                              ),
                            ),
                          ),
                        ),
                      );
                    }).toList(),
                  );

                  return SingleChildScrollView(
                    physics: isSmall
                        ? const ClampingScrollPhysics()
                        : const NeverScrollableScrollPhysics(),
                    child: Flex(
                      direction: isSmall ? .vertical : .horizontal,
                      crossAxisAlignment: .start,
                      children: [
                        isSmall
                            ? connectionsCard
                            : Expanded(child: connectionsCard),
                        const SizedBox(width: 24, height: 24),
                        isSmall
                            ? additionalActionsList
                            : Expanded(child: additionalActionsList),
                      ],
                    ),
                  );
                },
              ),
            ),
          ],
        ),
      ),
    );
  }
}
