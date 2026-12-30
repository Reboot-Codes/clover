import 'dart:io';
import 'package:material_ui/material_ui.dart';
import 'package:window_manager/window_manager.dart';

/// Returns `true` when running on a desktop OS with custom window chrome.
bool isSpannerDesktop() =>
    Platform.isLinux || Platform.isWindows || Platform.isMacOS;

/// Compact `AppBar` wrapper that replaces native OS window decorations on desktop
/// by making the bar draggable via [DragToMoveArea] and sizing controls smaller.
class SpannerAppBar extends StatelessWidget implements PreferredSizeWidget {
  final Widget? leading;
  final Widget? title;
  final List<Widget>? actions;
  final PreferredSizeWidget? bottom;
  final bool automaticallyImplyLeading;

  const SpannerAppBar({
    super.key,
    this.leading,
    this.title,
    this.actions,
    this.bottom,
    this.automaticallyImplyLeading = true,
  });

  @override
  Size get preferredSize => Size.fromHeight(
        (isSpannerDesktop() ? 40.0 : kToolbarHeight) +
            (bottom?.preferredSize.height ?? 0.0),
      );

  @override
  Widget build(BuildContext context) {
    final desktop = isSpannerDesktop();
    return AppBar(
      backgroundColor: Theme.of(context).scaffoldBackgroundColor,
      surfaceTintColor: Colors.transparent,
      toolbarHeight: desktop ? 40.0 : kToolbarHeight,
      automaticallyImplyLeading: automaticallyImplyLeading,
      leading: leading,
      bottom: bottom,
      flexibleSpace:
          desktop ? const DragToMoveArea(child: SizedBox.expand()) : null,
      title: desktop && title != null
          ? DefaultTextStyle.merge(
              style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w600),
              child: title!,
            )
          : title,
      iconTheme: desktop ? const IconThemeData(size: 18) : null,
      actionsIconTheme: desktop ? const IconThemeData(size: 18) : null,
      actions: actions,
    );
  }
}

/// Desktop window minimize / maximize / close controls powered by [windowManager].
class WindowControls extends StatelessWidget {
  const WindowControls({super.key});

  @override
  Widget build(BuildContext context) {
    if (!isSpannerDesktop()) {
      return const SizedBox.shrink();
    }
    const btnConstraints = BoxConstraints.tightFor(width: 32, height: 32);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        const VerticalDivider(width: 12, indent: 10, endIndent: 10),
        IconButton(
          icon: const Icon(Icons.minimize, size: 16),
          tooltip: 'Minimize',
          constraints: btnConstraints,
          padding: EdgeInsets.zero,
          onPressed: () => windowManager.minimize(),
        ),
        IconButton(
          icon: const Icon(Icons.crop_square, size: 15),
          tooltip: 'Maximize / Restore',
          constraints: btnConstraints,
          padding: EdgeInsets.zero,
          onPressed: () async {
            if (await windowManager.isMaximized()) {
              await windowManager.unmaximize();
            } else {
              await windowManager.maximize();
            }
          },
        ),
        Padding(
          padding: const EdgeInsets.only(right: 6.0),
          child: IconButton(
            icon: const Icon(Icons.close, size: 16),
            tooltip: 'Close',
            constraints: btnConstraints,
            padding: EdgeInsets.zero,
            onPressed: () => windowManager.close(),
          ),
        ),
      ],
    );
  }
}
