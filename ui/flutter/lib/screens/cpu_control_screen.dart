part of '../main.dart';

class CpuControlScreen extends StatefulWidget {
  const CpuControlScreen({required this.onBack, super.key});
  final VoidCallback onBack;

  @override
  State<CpuControlScreen> createState() => _CpuControlScreenState();
}

class _CpuControlScreenState extends State<CpuControlScreen> {
  Timer? _toastTimer;
  bool _toastVisible = false;
  String _toastTag = '';
  String _toastMessage = '';
  IconData _toastIcon = Icons.info_outline;
  Color _toastAccent = const Color(0xFF67C2FF);

  @override
  void initState() {
    super.initState();
    DashBackend.instance.refresh();
  }

  @override
  void dispose() {
    _toastTimer?.cancel();
    super.dispose();
  }

  void _showGlassToast(
    String tag,
    String message,
    IconData icon,
    Color accent,
  ) {
    _toastTimer?.cancel();
    setState(() {
      _toastTag = tag;
      _toastMessage = message;
      _toastIcon = icon;
      _toastAccent = accent;
      _toastVisible = true;
    });
    _toastTimer = Timer(const Duration(milliseconds: 2400), () {
      if (mounted) {
        setState(() => _toastVisible = false);
      }
    });
  }

  String _freq(int value) {
    if (value <= 0) return '—';
    if (value >= 1000000) return '${(value / 1000000).toStringAsFixed(2)} GHz';
    return '${(value / 1000).toStringAsFixed(0)} MHz';
  }

  String _mask(int value) {
    if (value < 0) return 'Unknown';
    return '0x${(value & 0xFF).toRadixString(16).padLeft(2, '0').toUpperCase()}';
  }

  void _applyCorePreset(String name, List<int> onlineCores, Color accent) {
    DashHaptics.confirm();
    final DashBackend backend = DashBackend.instance;
    backend.setCpuManualMode(true);
    for (int i = 1; i <= 7; i++) {
      backend.setCpuCoreOnline(i, onlineCores.contains(i));
    }
    _showGlassToast(
      'CORE PRESET APPLIED',
      '$name (${onlineCores.length} Cores Active)',
      Icons.memory_rounded,
      accent,
    );
  }

  @override
  Widget build(BuildContext context) {
    final ThemeData theme = Theme.of(context);
    final ColorScheme colors = theme.colorScheme;
    final bool isDark = theme.brightness == Brightness.dark;

    return _BackendSnapshotBuilder(
      builder: (DashBackendSnapshot s) {
        final DashBackend backend = DashBackend.instance;
        final int manual = backend.extendedValue(34);
        final int writeAck = backend.extendedValue(35);
        final int savedMask = backend.extendedValue(36);
        final int coreCtlNodes = backend.extendedValue(37);
        final int frequencyWriteAck = backend.extendedValue(74);
        final bool canWrite = s.controlsAvailable && !s.busy;

        int clusterCurrentMhz(Iterable<int> cores) {
          int current = -1;
          for (final int cpu in cores) {
            if (s.cpuOnline(cpu) && s.cpuFreqKhz[cpu] > 0) {
              final int mhz = s.cpuFreqKhz[cpu] ~/ 1000;
              if (mhz > current) current = mhz;
            }
          }
          return current;
        }

        int efficiencyOnline = 0;
        for (int c = 0; c <= 3; c++) {
          if (s.cpuOnline(c)) efficiencyOnline++;
        }
        int performanceOnline = 0;
        for (int c = 4; c <= 6; c++) {
          if (s.cpuOnline(c)) performanceOnline++;
        }
        int primeOnline = s.cpuOnline(7) ? 1 : 0;
        final int totalOnline =
            efficiencyOnline + performanceOnline + primeOnline;

        return Stack(
          children: <Widget>[
            DashScrollPage(
              children: <Widget>[
                DetailHeader(
                  title: 'CPU Core & Frequency',
                  onBack: widget.onBack,
                ),
                const SizedBox(height: 4),
                Text(
                  'Per-cluster frequency ranges, exact locks, and processor core control',
                  style: TextStyle(
                    fontSize: 13.5,
                    color: colors.onSurfaceVariant,
                  ),
                ),
                const SizedBox(height: 12),

                // 1. HERO CARD WITH LIVE CORE STATUS
                SurfaceCard(
                  child: Container(
                    decoration: BoxDecoration(
                      borderRadius: BorderRadius.circular(16),
                      gradient: LinearGradient(
                        begin: Alignment.topLeft,
                        end: Alignment.bottomRight,
                        colors: isDark
                            ? <Color>[
                                const Color(0xFF1E293B),
                                const Color(0xFF0F172A),
                              ]
                            : <Color>[
                                const Color(0xFFEFF6FF),
                                const Color(0xFFDBEAFE),
                              ],
                      ),
                    ),
                    padding: const EdgeInsets.all(16),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        Row(
                          children: [
                            Expanded(
                              child: Text(
                                'CPU TOPOLOGY',
                                style: TextStyle(
                                  fontSize: 9,
                                  letterSpacing: 1,
                                  fontWeight: FontWeight.w700,
                                  color: colors.onSurfaceVariant,
                                ),
                              ),
                            ),
                            const SizedBox(width: 12),
                            ConstrainedBox(
                              constraints: const BoxConstraints(maxWidth: 120),
                              child: _HomeLiveBadge(snapshot: s),
                            ),
                          ],
                        ),
                        const SizedBox(height: 14),
                        Row(
                          children: <Widget>[
                            Container(
                              padding: const EdgeInsets.all(8),
                              decoration: BoxDecoration(
                                color: const Color(
                                  0xFF38BDF8,
                                ).withValues(alpha: 0.15),
                                borderRadius: BorderRadius.circular(10),
                              ),
                              child: const Icon(
                                Icons.memory_rounded,
                                color: Color(0xFF38BDF8),
                                size: 20,
                              ),
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: <Widget>[
                                  FittedBox(
                                    fit: BoxFit.scaleDown,
                                    alignment: Alignment.centerLeft,
                                    child: Text(
                                      'Dimensity 9500s CPU',
                                      style: TextStyle(
                                        fontSize: 14.5,
                                        fontWeight: FontWeight.w800,
                                        color: colors.onSurface,
                                      ),
                                    ),
                                  ),
                                  const SizedBox(height: 2),
                                  Text(
                                    '$totalOnline / 8 cores online',
                                    style: TextStyle(
                                      fontSize: 11,
                                      fontWeight: FontWeight.w500,
                                      color: colors.onSurfaceVariant,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ],
                        ),
                        const SizedBox(height: 16),
                        Row(
                          children: <Widget>[
                            _buildHeroStat(
                              label: 'EFFICIENCY (4C)',
                              val: '$efficiencyOnline / 4 Online',
                              accent: const Color(0xFF4EA8DE),
                              sub: '4× Cortex-A725',
                            ),
                            const SizedBox(width: 8),
                            _buildHeroStat(
                              label: 'PERFORMANCE (3C)',
                              val: '$performanceOnline / 3 Online',
                              accent: const Color(0xFFA066FF),
                              sub: '3× Cortex-A725',
                            ),
                            const SizedBox(width: 8),
                            _buildHeroStat(
                              label: 'PRIME (1C)',
                              val: '$primeOnline / 1 Online',
                              accent: const Color(0xFFFF8E3C),
                              sub: '1× Cortex-A725',
                            ),
                          ],
                        ),
                      ],
                    ),
                  ),
                ),
                const SizedBox(height: 12),

                Text(
                  'CPU FREQUENCY CONTROL',
                  style: TextStyle(
                    fontSize: 11,
                    fontWeight: FontWeight.w800,
                    letterSpacing: 0.6,
                    color: colors.onSurfaceVariant,
                  ),
                ),
                const SizedBox(height: 9),
                _CpuFrequencyCard(
                  policy: 0,
                  title: 'Efficiency Cluster',
                  subtitle: '4× Cortex-A725 · Cores 0–3 · 256KB L2',
                  accent: const Color(0xFF4EA8DE),
                  currentMhz: clusterCurrentMhz(const <int>[0, 1, 2, 3]),
                  targetMinMhz: backend.cpuTargetMinFrequency(0),
                  targetMaxMhz: backend.cpuTargetMaxFrequency(0),
                  liveMinMhz: backend.cpuLiveMinFrequency(0),
                  liveMaxMhz: backend.cpuLiveMaxFrequency(0),
                  availableMhz: backend.cpuAvailableFrequencies(0),
                  governorCode: s.cpuGovernor0,
                  writeAck: frequencyWriteAck,
                  drift: backend.cpuFrequencyDrift(0),
                  enabled: canWrite,
                  onFeedback: _showGlassToast,
                ),
                const SizedBox(height: 9),
                _CpuFrequencyCard(
                  policy: 4,
                  title: 'Performance Cluster',
                  subtitle: '3× Cortex-A725 · Cores 4–6 · 512KB L2',
                  accent: const Color(0xFFA066FF),
                  currentMhz: clusterCurrentMhz(const <int>[4, 5, 6]),
                  targetMinMhz: backend.cpuTargetMinFrequency(4),
                  targetMaxMhz: backend.cpuTargetMaxFrequency(4),
                  liveMinMhz: backend.cpuLiveMinFrequency(4),
                  liveMaxMhz: backend.cpuLiveMaxFrequency(4),
                  availableMhz: backend.cpuAvailableFrequencies(4),
                  governorCode: s.cpuGovernor4,
                  writeAck: frequencyWriteAck,
                  drift: backend.cpuFrequencyDrift(4),
                  enabled: canWrite,
                  onFeedback: _showGlassToast,
                ),
                const SizedBox(height: 9),
                _CpuFrequencyCard(
                  policy: 7,
                  title: 'Prime Core',
                  subtitle: '1× Cortex-A725 · Core 7 · 1MB L2',
                  accent: const Color(0xFFFF8E3C),
                  currentMhz: clusterCurrentMhz(const <int>[7]),
                  targetMinMhz: backend.cpuTargetMinFrequency(7),
                  targetMaxMhz: backend.cpuTargetMaxFrequency(7),
                  liveMinMhz: backend.cpuLiveMinFrequency(7),
                  liveMaxMhz: backend.cpuLiveMaxFrequency(7),
                  availableMhz: backend.cpuAvailableFrequencies(7),
                  governorCode: s.cpuGovernor7,
                  writeAck: frequencyWriteAck,
                  drift: backend.cpuFrequencyDrift(7),
                  enabled: canWrite,
                  onFeedback: _showGlassToast,
                ),
                const SizedBox(height: 10),
                const SurfaceCard(
                  child: _InfoBlock(
                    title: 'How to use CPU frequency control',
                    text:
                        'Choose Dynamic Range to set the minimum and maximum, or Exact Lock to make both limits the same. Drag to a supported clock and tap Apply. Live Limits always shows the range currently enforced by the kernel. Each card shows the current governor live; governor selection remains in Advanced Configuration. OEM Reset clears the saved target and returns that cluster to ROM-managed limits.',
                  ),
                ),
                const SizedBox(height: 12),

                // 2. MANUAL MASTER SWITCH
                _SwitchCard(
                  icon: Icons.tune_rounded,
                  accent: const Color(0xFF67C2FF),
                  title: 'Manual core control',
                  subtitle: manual == 1
                      ? 'Manual hotplug active · cores stay at toggled states'
                      : 'Enable to manually power on/off individual processor cores',
                  value: manual == 1,
                  enabled: canWrite,
                  stateKnown: manual >= 0,
                  onChanged: (bool val) {
                    DashHaptics.toggle(val);
                    return backend.setCpuManualMode(val);
                  },
                ),
                const SizedBox(height: 12),

                // 3. QUICK CORE PRESETS
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      'QUICK CORE CONFIGURATIONS',
                      style: TextStyle(
                        fontSize: 11,
                        fontWeight: FontWeight.w800,
                        letterSpacing: 0.6,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                    const SizedBox(height: 10),
                    Row(
                      children: <Widget>[
                        Expanded(
                          child: _buildQuickCoreButton(
                            isDark: isDark,
                            colors: colors,
                            title: 'All Cores On',
                            subtitle: '8/8 Cores Online',
                            icon: Icons.flash_on_rounded,
                            accent: const Color(0xFF00E676),
                            onTap: () => _applyCorePreset(
                              'All 8 Cores Online',
                              <int>[0, 1, 2, 3, 4, 5, 6, 7],
                              const Color(0xFF00E676),
                            ),
                          ),
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: _buildQuickCoreButton(
                            isDark: isDark,
                            colors: colors,
                            title: 'Balanced',
                            subtitle: '7/8 · Prime Core Off',
                            icon: Icons.balance_rounded,
                            accent: const Color(0xFF4EA8DE),
                            onTap: () => _applyCorePreset(
                              'Balanced 7-Core Mode',
                              <int>[0, 1, 2, 3, 4, 5, 6],
                              const Color(0xFF4EA8DE),
                            ),
                          ),
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: _buildQuickCoreButton(
                            isDark: isDark,
                            colors: colors,
                            title: 'Power Saver',
                            subtitle: 'Efficiency Cores 0–3',
                            icon: Icons.eco_rounded,
                            accent: const Color(0xFF35C997),
                            onTap: () => _applyCorePreset(
                              'Eco 4-Core Mode',
                              <int>[0, 1, 2, 3],
                              const Color(0xFF35C997),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
                const SizedBox(height: 12),

                // 4. EFFICIENCY CLUSTER (CORES 0-3)
                SurfaceCard(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Row(
                        children: <Widget>[
                          Container(
                            width: 10,
                            height: 10,
                            decoration: const BoxDecoration(
                              color: Color(0xFF4EA8DE),
                              shape: BoxShape.circle,
                            ),
                          ),
                          const SizedBox(width: 8),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: <Widget>[
                                Text(
                                  'Efficiency Cluster',
                                  style: TextStyle(
                                    fontSize: 14,
                                    fontWeight: FontWeight.w800,
                                    color: colors.onSurface,
                                  ),
                                ),
                                Text(
                                  '4× Cortex-A725 · Cores 0–3 · $efficiencyOnline/4 Online',
                                  style: TextStyle(
                                    fontSize: 11,
                                    color: colors.onSurfaceVariant,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                      const Divider(height: 1),
                      const SizedBox(height: 6),
                      for (int cpu = 0; cpu <= 3; cpu++) ...<Widget>[
                        _CpuStatusRow(
                          cpu: cpu,
                          online: s.cpuOnline(cpu),
                          frequency: s.cpuOnline(cpu)
                              ? _freq(s.cpuFreqKhz[cpu])
                              : 'Off',
                          accent: const Color(0xFF4EA8DE),
                          clusterTag: cpu == 0 ? 'MASTER' : 'EFFICIENCY',
                          toggleEnabled: cpu != 0 && manual == 1 && canWrite,
                          onChanged: cpu == 0
                              ? null
                              : (bool online) {
                                  DashHaptics.toggle(online);
                                  backend.setCpuCoreOnline(cpu, online);
                                },
                        ),
                        if (cpu != 3) const Divider(height: 10),
                      ],
                    ],
                  ),
                ),
                const SizedBox(height: 12),

                // 5. PERFORMANCE CLUSTER (CORES 4-6)
                SurfaceCard(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Row(
                        children: <Widget>[
                          Container(
                            width: 10,
                            height: 10,
                            decoration: const BoxDecoration(
                              color: Color(0xFFA066FF),
                              shape: BoxShape.circle,
                            ),
                          ),
                          const SizedBox(width: 8),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: <Widget>[
                                Text(
                                  'Performance Cluster',
                                  style: TextStyle(
                                    fontSize: 14,
                                    fontWeight: FontWeight.w800,
                                    color: colors.onSurface,
                                  ),
                                ),
                                Text(
                                  '3× Cortex-A725 · Cores 4–6 · $performanceOnline/3 Online',
                                  style: TextStyle(
                                    fontSize: 11,
                                    color: colors.onSurfaceVariant,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                      const Divider(height: 1),
                      const SizedBox(height: 6),
                      for (int cpu = 4; cpu <= 6; cpu++) ...<Widget>[
                        _CpuStatusRow(
                          cpu: cpu,
                          online: s.cpuOnline(cpu),
                          frequency: s.cpuOnline(cpu)
                              ? _freq(s.cpuFreqKhz[cpu])
                              : 'Off',
                          accent: const Color(0xFFA066FF),
                          clusterTag: 'PERFORMANCE',
                          toggleEnabled: manual == 1 && canWrite,
                          onChanged: (bool online) {
                            DashHaptics.toggle(online);
                            backend.setCpuCoreOnline(cpu, online);
                          },
                        ),
                        if (cpu != 6) const Divider(height: 10),
                      ],
                    ],
                  ),
                ),
                const SizedBox(height: 12),

                // 6. PRIME SUPERCORE (CORE 7)
                SurfaceCard(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Row(
                        children: <Widget>[
                          Container(
                            width: 10,
                            height: 10,
                            decoration: const BoxDecoration(
                              color: Color(0xFFFF8E3C),
                              shape: BoxShape.circle,
                            ),
                          ),
                          const SizedBox(width: 8),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: <Widget>[
                                Text(
                                  'Prime Core',
                                  style: TextStyle(
                                    fontSize: 14,
                                    fontWeight: FontWeight.w800,
                                    color: colors.onSurface,
                                  ),
                                ),
                                Text(
                                  '1× Cortex-A725 · Core 7 · $primeOnline/1 Online',
                                  style: TextStyle(
                                    fontSize: 11,
                                    color: colors.onSurfaceVariant,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                      const Divider(height: 1),
                      const SizedBox(height: 6),
                      _CpuStatusRow(
                        cpu: 7,
                        online: s.cpuOnline(7),
                        frequency: s.cpuOnline(7)
                            ? _freq(s.cpuFreqKhz[7])
                            : 'Off',
                        accent: const Color(0xFFFF8E3C),
                        clusterTag: 'PRIME',
                        toggleEnabled: manual == 1 && canWrite,
                        onChanged: (bool online) {
                          DashHaptics.toggle(online);
                          backend.setCpuCoreOnline(7, online);
                        },
                      ),
                    ],
                  ),
                ),
                const SizedBox(height: 12),

                // 7. DIAGNOSTICS & SAFETY
                SurfaceCard(
                  child: Column(
                    children: <Widget>[
                      _DiagnosticRow(
                        label: 'Control Mode',
                        good: manual == 1,
                        detail: manual == 1
                            ? 'Manual hotplug control'
                            : 'Automatic balance',
                      ),
                      const Divider(height: 14),
                      _DiagnosticRow(
                        label: 'Frequency Target',
                        good: frequencyWriteAck != 0,
                        detail: frequencyWriteAck == 1
                            ? 'Last request verified'
                            : frequencyWriteAck == 0
                            ? 'Last request failed'
                            : 'No request yet',
                      ),
                      const Divider(height: 14),
                      _DiagnosticRow(
                        label: 'Core State',
                        good: writeAck == 1,
                        detail: writeAck == 1
                            ? 'Applied'
                            : writeAck == 0
                            ? 'Failed'
                            : 'Checking...',
                      ),
                      const Divider(height: 14),
                      _DiagnosticRow(
                        label: 'Active Core Mask',
                        good: savedMask >= 0,
                        detail: _mask(savedMask),
                      ),
                      const Divider(height: 14),
                      _DiagnosticRow(
                        label: 'Processor Clusters',
                        good: coreCtlNodes >= 0,
                        detail: coreCtlNodes >= 0
                            ? '$coreCtlNodes clusters active'
                            : 'Unknown',
                      ),
                    ],
                  ),
                ),
                const SizedBox(height: 12),
                const SurfaceCard(
                  child: _InfoBlock(
                    title: 'Processor Core Safety',
                    text:
                        'Primary core (CPU0) remains permanently active to ensure kernel and essential background services run smoothly. Core states persist across device reboots.',
                  ),
                ),
                const SizedBox(height: 80),
              ],
            ),

            DashFeedbackOverlay(
              tag: _toastTag,
              message: _toastMessage,
              icon: _toastIcon,
              accent: _toastAccent,
              visible: _toastVisible,
              duration: DashInteractionSettings.motionDuration(260),
            ),
          ],
        );
      },
    );
  }

  Widget _buildHeroStat({
    required String label,
    required String val,
    required Color accent,
    required String sub,
  }) {
    return Expanded(
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
        decoration: BoxDecoration(
          color: accent.withValues(alpha: 0.08),
          borderRadius: BorderRadius.circular(10),
          border: Border.all(color: accent.withValues(alpha: 0.2)),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Row(
              children: <Widget>[
                Container(
                  width: 5,
                  height: 5,
                  decoration: BoxDecoration(
                    color: accent,
                    shape: BoxShape.circle,
                  ),
                ),
                const SizedBox(width: 4),
                Expanded(
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: Alignment.centerLeft,
                    child: Text(
                      label,
                      style: TextStyle(
                        fontSize: 9,
                        fontWeight: FontWeight.w800,
                        color: accent,
                        letterSpacing: 0.4,
                      ),
                    ),
                  ),
                ),
              ],
            ),
            const SizedBox(height: 3),
            Text(
              val,
              style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w900),
            ),
            const SizedBox(height: 1),
            Text(
              sub,
              style: TextStyle(
                fontSize: 8.5,
                fontWeight: FontWeight.w600,
                color: accent.withValues(alpha: 0.9),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildQuickCoreButton({
    required bool isDark,
    required ColorScheme colors,
    required String title,
    required String subtitle,
    required IconData icon,
    required Color accent,
    required VoidCallback onTap,
  }) {
    return Material(
      color: Colors.transparent,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(12),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 10),
          decoration: BoxDecoration(
            color: accent.withValues(alpha: isDark ? 0.12 : 0.08),
            borderRadius: BorderRadius.circular(12),
            border: Border.all(color: accent.withValues(alpha: 0.3)),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Icon(icon, size: 18, color: accent),
              const SizedBox(height: 6),
              Text(
                title,
                style: TextStyle(
                  fontSize: 12,
                  fontWeight: FontWeight.w800,
                  color: colors.onSurface,
                ),
              ),
              const SizedBox(height: 2),
              Text(
                subtitle,
                style: TextStyle(
                  fontSize: 9.5,
                  fontWeight: FontWeight.w500,
                  color: colors.onSurfaceVariant,
                ),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _CpuFrequencyCard extends StatefulWidget {
  const _CpuFrequencyCard({
    required this.policy,
    required this.title,
    required this.subtitle,
    required this.accent,
    required this.currentMhz,
    required this.targetMinMhz,
    required this.targetMaxMhz,
    required this.liveMinMhz,
    required this.liveMaxMhz,
    required this.availableMhz,
    required this.governorCode,
    required this.writeAck,
    required this.drift,
    required this.enabled,
    required this.onFeedback,
  });

  final int policy;
  final String title;
  final String subtitle;
  final Color accent;
  final int currentMhz;
  final int targetMinMhz;
  final int targetMaxMhz;
  final int liveMinMhz;
  final int liveMaxMhz;
  final List<int> availableMhz;
  final int governorCode;
  final int writeAck;
  final int drift;
  final bool enabled;
  final void Function(String, String, IconData, Color) onFeedback;

  @override
  State<_CpuFrequencyCard> createState() => _CpuFrequencyCardState();
}

class _CpuFrequencyCardState extends State<_CpuFrequencyCard> {
  int _minimumMhz = -1;
  int _maximumMhz = -1;
  bool _exactLock = false;
  bool _dirty = false;

  @override
  void initState() {
    super.initState();
    _syncFromBackend(force: true);
  }

  @override
  void didUpdateWidget(covariant _CpuFrequencyCard oldWidget) {
    super.didUpdateWidget(oldWidget);
    _syncFromBackend();
  }

  int _nearestAvailable(int requested) {
    final List<int> available = widget.availableMhz;
    if (available.isEmpty) return -1;
    if (requested <= 0) return available.first;

    int nearest = available.first;
    int distance = (nearest - requested).abs();
    for (final int frequency in available.skip(1)) {
      final int nextDistance = (frequency - requested).abs();
      if (nextDistance < distance) {
        nearest = frequency;
        distance = nextDistance;
      }
    }
    return nearest;
  }

  void _syncFromBackend({bool force = false}) {
    if (widget.availableMhz.isEmpty || (_dirty && !force)) return;

    final bool custom = widget.targetMinMhz > 0 && widget.targetMaxMhz > 0;
    final int requestedMin = custom ? widget.targetMinMhz : widget.liveMinMhz;
    final int requestedMax = custom ? widget.targetMaxMhz : widget.liveMaxMhz;
    _minimumMhz = _nearestAvailable(requestedMin);
    _maximumMhz = _nearestAvailable(requestedMax);

    if (_minimumMhz > _maximumMhz) {
      final int swap = _minimumMhz;
      _minimumMhz = _maximumMhz;
      _maximumMhz = swap;
    }
    _exactLock = custom && _minimumMhz == _maximumMhz;
  }

  int _frequencyIndex(int frequency) {
    final int exact = widget.availableMhz.indexOf(frequency);
    if (exact >= 0) return exact;
    return widget.availableMhz.indexOf(_nearestAvailable(frequency));
  }

  String _frequencyLabel(int mhz) {
    if (mhz <= 0) return '—';
    if (mhz >= 1000) {
      final int hundredths = (mhz * 100) ~/ 1000;
      final String value = (hundredths / 100).toStringAsFixed(
        hundredths % 10 == 0 ? 1 : 2,
      );
      return '$value GHz';
    }
    return '$mhz MHz';
  }

  String _governorLabel() => switch (widget.governorCode) {
    0 => 'sugov_ext',
    1 => 'conservative',
    2 => 'powersave',
    3 => 'performance',
    4 => 'schedutil',
    _ => 'Detecting',
  };

  void _setExactLock(bool lock) {
    if (_exactLock == lock || widget.availableMhz.isEmpty) return;
    DashHaptics.segment();
    setState(() {
      _exactLock = lock;
      if (lock) {
        final int target = _maximumMhz > 0
            ? _maximumMhz
            : widget.availableMhz.last;
        _minimumMhz = target;
        _maximumMhz = target;
      } else if (_minimumMhz == _maximumMhz) {
        _minimumMhz = widget.availableMhz.first;
      }
      _dirty = true;
    });
  }

  void _apply() {
    if (!widget.enabled ||
        widget.availableMhz.isEmpty ||
        _minimumMhz <= 0 ||
        _maximumMhz <= 0) {
      DashHaptics.reject();
      return;
    }

    final bool accepted = DashBackend.instance.setCpuClusterFreqRange(
      widget.policy,
      _minimumMhz,
      _maximumMhz,
    );
    if (!accepted) {
      DashHaptics.reject();
      return;
    }

    DashHaptics.confirm();
    setState(() => _dirty = false);
    widget.onFeedback(
      _exactLock ? 'EXACT LOCK REQUESTED' : 'FREQUENCY RANGE REQUESTED',
      _exactLock
          ? '${widget.title} · ${_frequencyLabel(_maximumMhz)}'
          : '${widget.title} · ${_frequencyLabel(_minimumMhz)} – ${_frequencyLabel(_maximumMhz)}',
      _exactLock ? Icons.lock_rounded : Icons.tune_rounded,
      widget.accent,
    );
  }

  void _reset() {
    if (!widget.enabled) {
      DashHaptics.reject();
      return;
    }

    final bool accepted = DashBackend.instance.resetCpuClusterFreqRange(
      widget.policy,
    );
    if (!accepted) {
      DashHaptics.reject();
      return;
    }

    DashHaptics.confirm();
    setState(() {
      _dirty = false;
      _exactLock = false;
      if (widget.availableMhz.isNotEmpty) {
        _minimumMhz = widget.availableMhz.first;
        _maximumMhz = widget.availableMhz.last;
      }
    });
    widget.onFeedback(
      'OEM RANGE REQUESTED',
      '${widget.title} returned to OEM-managed limits',
      Icons.restart_alt_rounded,
      widget.accent,
    );
  }

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    final bool custom = widget.targetMinMhz > 0 && widget.targetMaxMhz > 0;
    final bool tableReady = widget.availableMhz.isNotEmpty;
    final int maxIndex = tableReady ? widget.availableMhz.length - 1 : 0;
    final int minIndex = tableReady
        ? _frequencyIndex(_minimumMhz).clamp(0, maxIndex)
        : 0;
    final int selectedMaxIndex = tableReady
        ? _frequencyIndex(_maximumMhz).clamp(0, maxIndex)
        : 0;
    final String stateLabel = _dirty
        ? 'EDITING'
        : !custom
        ? 'OEM'
        : widget.targetMinMhz == widget.targetMaxMhz
        ? 'LOCKED'
        : 'RANGE';
    final String verification = !custom
        ? 'OEM managed'
        : widget.drift == 0
        ? 'Target verified'
        : widget.writeAck == 0
        ? 'Write not verified'
        : 'Saved target · live limit differs';

    return SurfaceCard(
      padding: const EdgeInsets.fromLTRB(14, 13, 14, 14),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Row(
            children: <Widget>[
              Container(
                width: 9,
                height: 9,
                decoration: BoxDecoration(
                  color: widget.accent,
                  shape: BoxShape.circle,
                  boxShadow: <BoxShadow>[
                    BoxShadow(
                      color: widget.accent.withValues(alpha: 0.45),
                      blurRadius: 8,
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 9),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      widget.title,
                      style: const TextStyle(
                        fontSize: 14.5,
                        fontWeight: FontWeight.w800,
                      ),
                    ),
                    const SizedBox(height: 1),
                    Text(
                      widget.subtitle,
                      style: TextStyle(
                        fontSize: 10.8,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
              StatusPill(label: stateLabel, accent: widget.accent),
            ],
          ),
          const SizedBox(height: 12),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
            decoration: BoxDecoration(
              color: widget.accent.withValues(alpha: 0.075),
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: widget.accent.withValues(alpha: 0.22)),
            ),
            child: Row(
              children: <Widget>[
                Expanded(
                  child: _CpuFrequencyMetric(
                    label: 'CURRENT',
                    value: _frequencyLabel(widget.currentMhz),
                    accent: widget.accent,
                  ),
                ),
                Container(
                  width: 1,
                  height: 35,
                  color: colors.outline.withValues(alpha: 0.28),
                ),
                Expanded(
                  child: _CpuFrequencyMetric(
                    label: 'LIVE LIMITS',
                    value:
                        '${_frequencyLabel(widget.liveMinMhz)} – ${_frequencyLabel(widget.liveMaxMhz)}',
                    accent: widget.accent,
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(height: 11),
          Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  'Live governor: ${_governorLabel()}',
                  style: TextStyle(
                    fontSize: 10.8,
                    fontWeight: FontWeight.w600,
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ),
              Text(
                tableReady
                    ? '${widget.availableMhz.length} supported clocks'
                    : 'Reading clock table',
                style: TextStyle(
                  fontSize: 10.2,
                  color: colors.onSurfaceVariant,
                ),
              ),
            ],
          ),
          const SizedBox(height: 10),
          Row(
            children: <Widget>[
              Expanded(
                child: _CpuModeButton(
                  label: 'Dynamic Range',
                  icon: Icons.swap_horiz_rounded,
                  selected: !_exactLock,
                  accent: widget.accent,
                  enabled: widget.enabled && tableReady,
                  onTap: () => _setExactLock(false),
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: _CpuModeButton(
                  label: 'Exact Lock',
                  icon: Icons.lock_rounded,
                  selected: _exactLock,
                  accent: widget.accent,
                  enabled: widget.enabled && tableReady,
                  onTap: () => _setExactLock(true),
                ),
              ),
            ],
          ),
          const SizedBox(height: 12),
          AnimatedSwitcher(
            duration: const Duration(milliseconds: 220),
            switchInCurve: Curves.easeOutCubic,
            switchOutCurve: Curves.easeInCubic,
            child: !tableReady
                ? SizedBox(
                    key: const ValueKey<String>('loading'),
                    height: 54,
                    child: Center(
                      child: Text(
                        'Waiting for the kernel frequency table…',
                        style: TextStyle(color: colors.onSurfaceVariant),
                      ),
                    ),
                  )
                : _exactLock
                ? Column(
                    key: const ValueKey<String>('lock'),
                    children: <Widget>[
                      _CpuRangeLabels(
                        leftLabel: 'LOCK TARGET',
                        leftValue: _frequencyLabel(_maximumMhz),
                        rightLabel: 'MIN = MAX',
                        rightValue: '${_maximumMhz} MHz',
                        accent: widget.accent,
                      ),
                      Slider(
                        value: selectedMaxIndex.toDouble(),
                        min: 0,
                        max: maxIndex.toDouble(),
                        divisions: maxIndex > 0 ? maxIndex : null,
                        label: _frequencyLabel(_maximumMhz),
                        activeColor: widget.accent,
                        onChangeStart: widget.enabled
                            ? (_) => DashHaptics.segment()
                            : null,
                        onChanged: widget.enabled
                            ? (double value) {
                                final int target =
                                    widget.availableMhz[value.round()];
                                if (target == _maximumMhz) return;
                                setState(() {
                                  _minimumMhz = target;
                                  _maximumMhz = target;
                                  _dirty = true;
                                });
                                DashHaptics.frequentSegment();
                              }
                            : null,
                        onChangeEnd: widget.enabled
                            ? (_) => DashHaptics.confirm()
                            : null,
                      ),
                    ],
                  )
                : Column(
                    key: const ValueKey<String>('range'),
                    children: <Widget>[
                      _CpuRangeLabels(
                        leftLabel: 'MINIMUM',
                        leftValue: _frequencyLabel(_minimumMhz),
                        rightLabel: 'MAXIMUM',
                        rightValue: _frequencyLabel(_maximumMhz),
                        accent: widget.accent,
                      ),
                      RangeSlider(
                        values: RangeValues(
                          minIndex.toDouble(),
                          selectedMaxIndex.toDouble(),
                        ),
                        min: 0,
                        max: maxIndex.toDouble(),
                        divisions: maxIndex > 0 ? maxIndex : null,
                        labels: RangeLabels(
                          _frequencyLabel(_minimumMhz),
                          _frequencyLabel(_maximumMhz),
                        ),
                        activeColor: widget.accent,
                        onChangeStart: widget.enabled
                            ? (_) => DashHaptics.segment()
                            : null,
                        onChanged: widget.enabled
                            ? (RangeValues values) {
                                final int minimum =
                                    widget.availableMhz[values.start.round()];
                                final int maximum =
                                    widget.availableMhz[values.end.round()];
                                if (minimum == _minimumMhz &&
                                    maximum == _maximumMhz) {
                                  return;
                                }
                                setState(() {
                                  _minimumMhz = minimum;
                                  _maximumMhz = maximum;
                                  _dirty = true;
                                });
                                DashHaptics.frequentSegment();
                              }
                            : null,
                        onChangeEnd: widget.enabled
                            ? (_) => DashHaptics.confirm()
                            : null,
                      ),
                    ],
                  ),
          ),
          Row(
            children: [
              Icon(
                widget.drift == 1 ? Icons.sync_rounded : Icons.verified_rounded,
                size: 14,
                color: widget.drift == 1
                    ? colors.onSurfaceVariant
                    : widget.accent,
              ),
              const SizedBox(width: 6),
              Expanded(
                child: Text(
                  verification,
                  style: TextStyle(
                    fontSize: 10.5,
                    height: 1.4,
                    fontWeight: FontWeight.w600,
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 8),
          Align(
            alignment: Alignment.centerRight,
            child: Wrap(
              spacing: 8,
              runSpacing: 6,
              children: [
                TextButton.icon(
                  onPressed: widget.enabled ? _reset : null,
                  icon: const Icon(Icons.restart_alt_rounded, size: 17),
                  label: const Text('OEM Reset'),
                ),
                FilledButton.tonalIcon(
                  onPressed: widget.enabled && tableReady && _dirty
                      ? _apply
                      : null,
                  icon: Icon(
                    _exactLock ? Icons.lock_rounded : Icons.check_rounded,
                    size: 17,
                  ),
                  label: const Text('Apply'),
                  style: FilledButton.styleFrom(
                    foregroundColor: widget.accent,
                    padding: const EdgeInsets.symmetric(
                      horizontal: 12,
                      vertical: 9,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _CpuFrequencyMetric extends StatelessWidget {
  const _CpuFrequencyMetric({
    required this.label,
    required this.value,
    required this.accent,
  });

  final String label;
  final String value;
  final Color accent;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.center,
      children: <Widget>[
        Text(
          label,
          style: TextStyle(
            fontSize: 9,
            fontWeight: FontWeight.w800,
            letterSpacing: 0.5,
            color: accent,
          ),
        ),
        const SizedBox(height: 3),
        FittedBox(
          fit: BoxFit.scaleDown,
          child: Text(
            value,
            maxLines: 1,
            style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w800),
          ),
        ),
      ],
    );
  }
}

class _CpuModeButton extends StatelessWidget {
  const _CpuModeButton({
    required this.label,
    required this.icon,
    required this.selected,
    required this.accent,
    required this.enabled,
    required this.onTap,
  });

  final String label;
  final IconData icon;
  final bool selected;
  final Color accent;
  final bool enabled;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    return Material(
      color: Colors.transparent,
      child: InkWell(
        onTap: enabled ? onTap : null,
        borderRadius: BorderRadius.circular(11),
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOutCubic,
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
          decoration: BoxDecoration(
            color: selected
                ? accent.withValues(alpha: 0.13)
                : colors.surfaceContainer.withValues(alpha: 0.4),
            borderRadius: BorderRadius.circular(11),
            border: Border.all(
              color: selected
                  ? accent.withValues(alpha: 0.52)
                  : colors.outline.withValues(alpha: 0.42),
            ),
          ),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: <Widget>[
              Icon(
                icon,
                size: 16,
                color: selected ? accent : colors.onSurfaceVariant,
              ),
              const SizedBox(width: 6),
              Flexible(
                child: Text(
                  label,
                  softWrap: true,
                  style: TextStyle(
                    fontSize: 11.5,
                    fontWeight: FontWeight.w700,
                    color: selected ? accent : colors.onSurfaceVariant,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _CpuRangeLabels extends StatelessWidget {
  const _CpuRangeLabels({
    required this.leftLabel,
    required this.leftValue,
    required this.rightLabel,
    required this.rightValue,
    required this.accent,
  });

  final String leftLabel;
  final String leftValue;
  final String rightLabel;
  final String rightValue;
  final Color accent;

  @override
  Widget build(BuildContext context) {
    Widget item(String label, String value, CrossAxisAlignment alignment) {
      return Column(
        crossAxisAlignment: alignment,
        children: <Widget>[
          Text(
            label,
            style: TextStyle(
              fontSize: 9.3,
              fontWeight: FontWeight.w800,
              letterSpacing: 0.45,
              color: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
          ),
          const SizedBox(height: 2),
          Text(
            value,
            style: TextStyle(
              fontSize: 13.5,
              fontWeight: FontWeight.w800,
              color: accent,
            ),
          ),
        ],
      );
    }

    return Row(
      children: <Widget>[
        Expanded(child: item(leftLabel, leftValue, CrossAxisAlignment.start)),
        const SizedBox(width: 12),
        Expanded(child: item(rightLabel, rightValue, CrossAxisAlignment.end)),
      ],
    );
  }
}

