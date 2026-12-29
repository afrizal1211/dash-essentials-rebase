part of '../main.dart';

class AdvancedConfigurationScreen extends StatefulWidget {
  const AdvancedConfigurationScreen({required this.onBack, super.key});

  final VoidCallback onBack;

  @override
  State<AdvancedConfigurationScreen> createState() =>
      _AdvancedConfigurationScreenState();
}

class _AdvancedConfigurationScreenState
    extends State<AdvancedConfigurationScreen> {
  @override
  void initState() {
    super.initState();
    DashBackend.instance.refresh();
  }

  @override
  Widget build(BuildContext context) {
    const List<_ChoiceOption> cpuGovernors = <_ChoiceOption>[
      _ChoiceOption(0, 'sugov_ext'),
      _ChoiceOption(1, 'conservative'),
      _ChoiceOption(2, 'powersave'),
      _ChoiceOption(3, 'performance'),
      _ChoiceOption(4, 'schedutil'),
    ];

    const List<_ChoiceOption> schedulers = <_ChoiceOption>[
      _ChoiceOption(0, 'none'),
      _ChoiceOption(1, 'mq-deadline'),
      _ChoiceOption(2, 'kyber'),
      _ChoiceOption(3, 'bfq'),
    ];

    return _BackendSnapshotBuilder(
      builder: (DashBackendSnapshot snapshot) {
        final DashBackend backend = DashBackend.instance;
        final int drift0 = backend.extendedValue(14);
        final int drift4 = backend.extendedValue(15);
        final int drift7 = backend.extendedValue(16);
        final int ioDrift = backend.extendedValue(18);

        return DashScrollPage(
          children: <Widget>[
            DetailHeader(
              title: 'Advanced Configuration',
              onBack: widget.onBack,
            ),
            const SizedBox(height: 4),
            Text(
              'Processor governors, graphics scaling, and storage queue policies',
              style: TextStyle(
                fontSize: 13.5,
                color: Theme.of(context).colorScheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 10),
            const HeroCard(
              icon: Icons.tune_rounded,
              accent: Color(0xFFFF9F68),
              title: 'Persistent System Tuning',
              subtitle:
                  'Settings are saved securely and automatically maintained in the background',
            ),
            const SizedBox(height: 12),
            const SectionLabel('CPU governors'),
            const SizedBox(height: 8),
            _ChoiceCard(
              title: 'Efficiency cluster',
              subtitle: 'Efficiency cores (Cores 0–3)',
              icon: Icons.memory_rounded,
              accent: const Color(0xFF46CFA1),
              selectedCode: snapshot.cpuGovernor0,
              options: cpuGovernors,
              enabled: snapshot.controlsAvailable && !snapshot.busy,
              onSelected: (int code) => backend.setCpuGovernor(0, code),
            ),
            const SizedBox(height: 9),
            _ChoiceCard(
              title: 'Performance cluster',
              subtitle: 'Performance cores (Cores 4–6)',
              icon: Icons.memory_rounded,
              accent: const Color(0xFFB087FF),
              selectedCode: snapshot.cpuGovernor4,
              options: cpuGovernors,
              enabled: snapshot.controlsAvailable && !snapshot.busy,
              onSelected: (int code) => backend.setCpuGovernor(4, code),
            ),
            const SizedBox(height: 9),
            _ChoiceCard(
              title: 'Prime cluster',
              subtitle: 'Prime core (Core 7)',
              icon: Icons.memory_rounded,
              accent: const Color(0xFFFF9F68),
              selectedCode: snapshot.cpuGovernor7,
              options: cpuGovernors,
              enabled: snapshot.controlsAvailable && !snapshot.busy,
              onSelected: (int code) => backend.setCpuGovernor(7, code),
            ),
            const SizedBox(height: 9),
            SurfaceCard(
              child: Column(
                children: <Widget>[
                  _PersistenceStatusRow(
                    label: 'Efficiency governor persistence',
                    state: drift0,
                  ),
                  const Divider(height: 14),
                  _PersistenceStatusRow(
                    label: 'Performance governor persistence',
                    state: drift4,
                  ),
                  const Divider(height: 14),
                  _PersistenceStatusRow(
                    label: 'Prime governor persistence',
                    state: drift7,
                  ),
                ],
              ),
            ),
            const SizedBox(height: 12),
            const SectionLabel('Storage scheduler'),
            const SizedBox(height: 8),
            _ChoiceCard(
              title: 'UFS storage scheduler',
              subtitle: 'Queue policy across every detected UFS LUN',
              icon: Icons.storage_rounded,
              accent: Theme.of(context).colorScheme.primary,
              selectedCode: snapshot.ufsScheduler,
              options: schedulers,
              enabled: snapshot.controlsAvailable && !snapshot.busy,
              onSelected: backend.setUfsScheduler,
            ),
            const SizedBox(height: 9),
            SurfaceCard(
              child: _PersistenceStatusRow(
                label: 'UFS scheduler persistence',
                state: ioDrift,
              ),
            ),
          ],
        );
      },
    );
  }
}

