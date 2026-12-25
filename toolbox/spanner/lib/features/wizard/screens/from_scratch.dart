import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class WizardFromScratch extends ConsumerWidget {
  const WizardFromScratch({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    return Container(
      padding: .only(left: 16, right: 16, top: 16),
      child: Column(
        crossAxisAlignment: .start,
        children: [
          Text(
            "Building a Clover Instance",
            style: Theme.of(context).textTheme.titleLarge,
          ),
        ],
      ),
    );
  }
}
