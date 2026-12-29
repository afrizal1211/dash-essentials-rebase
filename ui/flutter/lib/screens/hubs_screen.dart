part of '../main.dart';

class HubsScreen extends StatelessWidget {
  const HubsScreen({required this.onOpen, super.key});

  final ValueChanged<DashScreen> onOpen;

  @override
  Widget build(BuildContext context) {
    return _BackendSnapshotBuilder(
      builder: (DashBackendSnapshot snapshot) {
        final DashBackend backend = DashBackend.instance;
        final String battery = snapshot.batteryCapacity >= 0
            ? '${snapshot.batteryCapacity}%'
            : '—';
        final int onlineCores = _dashOnlineCoreCount(snapshot);
        final String cores = snapshot.ready ? '$onlineCores / 8' : '—';
        final int liveGpuFreq = backend.extendedValue(46) >= 0
            ? backend.extendedValue(46)
            : 0;
        final int rawMinFreq = backend.extendedValue(47) >= 0
            ? backend.extendedValue(47)
            : 338;
        final int rawMaxFreq = backend.extendedValue(48) >= 0
            ? backend.extendedValue(48)
            : 1612;
        final int rawUncap = backend.extendedValue(52);
        final int activePerf = snapshot.performanceProfile >= 0
            ? snapshot.performanceProfile
            : 0;
        final bool isBeast =
            (rawUncap == 1 && rawMinFreq == 1612 && rawMaxFreq == 1612) ||
            activePerf == 3;
        final String gpuLabel = liveGpuFreq >= 338
            ? '$liveGpuFreq MHz'
            : (isBeast ? '1612 MHz' : '$rawMaxFreq MHz');
        final String displayMode = switch (snapshot.displayColor) {
          0 => 'Original PRO',
          1 => 'Vivid',
          2 => 'Saturated',
          _ => 'OEM Control',
        };
        final String touchMode = _dashTouchLabel(snapshot.touchState);
        final int zramDiskMb = backend.extendedValue(39) > 0
            ? backend.extendedValue(39)
            : 8192;
        final String memory = '${(zramDiskMb / 1024).toStringAsFixed(1)} GB';
        final String cpuSummary = snapshot.ready
            ? '$cores · Core topology and clock ranges'
            : 'Core topology and clock ranges';
        final String chargingSummary = battery == '—'
            ? 'Charging controls and power statistics'
            : '$battery · Charging controls and power stats';

        return DashScrollPage(
          children: <Widget>[
            const DashHeader(
              title: 'Control Hubs',
              subtitle: 'Performance, display and system controls',
            ),
            const SizedBox(height: 11),
            _HubReveal(
              child: _HubProfileHero(
                profile: _dashPerformanceLabel(activePerf),
                snapshot: snapshot,
                battery: battery,
                cores: cores,
                gpu: gpuLabel,
                gpuAccent: const Color(0xFFFF5252),
                onBattery: () => onOpen(DashScreen.charging),
                onCpu: () => onOpen(DashScreen.cpuControl),
                onGpu: () => onOpen(DashScreen.maliGpu),
              ),
            ),
            const SizedBox(height: 12),
            _HubReveal(
              duration: 420,
              child: _HubCategoryCard(
                title: 'Performance',
                subtitle: 'Compute, graphics and system policy',
                icon: Icons.speed_rounded,
                accent: const Color(0xFF67C2FF),
                child: Column(
                  children: <Widget>[
                    _HubControlRow(
                      title: 'CPU Core & Frequency',
                      subtitle: cpuSummary,
                      icon: Icons.memory_rounded,
                      accent: const Color(0xFF67C2FF),
                      onTap: () => onOpen(DashScreen.cpuControl),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      emphasized: true,
                      title: 'Mali GPU & GED',
                      subtitle: 'Clocks, boost and power policy',
                      value: gpuLabel,
                      icon: Icons.sports_esports_rounded,
                      accent: const Color(0xFFFF5252),
                      onTap: () => onOpen(DashScreen.maliGpu),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      title: 'Advanced Configuration',
                      subtitle: 'Governors, scheduler & device tuning',
                      icon: Icons.tune_rounded,
                      accent: const Color(0xFFFFB84D),
                      onTap: () => onOpen(DashScreen.advancedConfiguration),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      title: 'Memory DVFS & UFS',
                      subtitle: 'DRAM & storage ranges and exact locks',
                      icon: Icons.storage_rounded,
                      accent: const Color(0xFFB087FF),
                      onTap: () => onOpen(DashScreen.subsystemClocks),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      title: 'MediaTek Control',
                      subtitle: 'GPU core pin, voltage, thermal and DDR',
                      icon: Icons.developer_board_rounded,
                      accent: const Color(0xFFFFB84D),
                      onTap: () => onOpen(DashScreen.mtkControl),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      title: 'Per-App Controls',
                      subtitle:
                          'Set individual touch, refresh rate, CPU and GPU controls for each app.',
                      wrapSubtitle: true,
                      icon: Icons.apps_rounded,
                      accent: const Color(0xFFB087FF),
                      onTap: () => onOpen(DashScreen.perAppControls),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      title: 'DexOpt Scheduler',
                      subtitle:
                          'Rebuild app dex code on a schedule while the screen is off and charging.',
                      wrapSubtitle: true,
                      icon: Icons.schedule_rounded,
                      accent: const Color(0xFF4DD0E1),
                      onTap: () => onOpen(DashScreen.dexopt),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      title: 'Conditional Profiles',
                      subtitle:
                          'Profiles for while the device is charging or the screen is off, above the global profile.',
                      wrapSubtitle: true,
                      icon: Icons.layers_rounded,
                      accent: const Color(0xFFFFB74D),
                      onTap: () => onOpen(DashScreen.conditional),
                    ),
                  ],
                ),
              ),
            ),
            const SizedBox(height: 12),
            _HubReveal(
              duration: 500,
              child: _HubCategoryCard(
                title: 'Display & Input',
                subtitle: 'Touch response, color and canvas',
                icon: Icons.touch_app_rounded,
                accent: const Color(0xFFB087FF),
                child: Column(
                  children: <Widget>[
                    _HubControlRow(
                      title: 'Touch Response',
                      subtitle: '$touchMode · Sampling and instant boost',
                      icon: Icons.swipe_rounded,
                      accent: const Color(0xFF41C98A),
                      onTap: () => onOpen(DashScreen.touchBoost),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      title: 'Display Studio',
                      subtitle: '$displayMode · Color and HDR tuning',
                      icon: Icons.palette_rounded,
                      accent: const Color(0xFFB087FF),
                      onTap: () => onOpen(DashScreen.displayStudio),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      title: 'System Colors',
                      subtitle: 'Material You palettes for Android & apps',
                      icon: Icons.color_lens_rounded,
                      accent: const Color(0xFFB087FF),
                      onTap: () => onOpen(DashScreen.systemColors),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      title: 'Resolution',
                      subtitle: '1.5K · Canvas, density and refresh rate',
                      icon: Icons.grid_view_rounded,
                      accent: const Color(0xFFFFBE63),
                      onTap: () => onOpen(DashScreen.resolution),
                    ),
                  ],
                ),
              ),
            ),
            const SizedBox(height: 12),
            _HubReveal(
              duration: 580,
              child: _HubCategoryCard(
                title: 'Power & Memory',
                subtitle: 'Charging and memory management',
                icon: Icons.battery_saver_rounded,
                accent: const Color(0xFF41C98A),
                child: Column(
                  children: <Widget>[
                    _HubControlRow(
                      title: 'Charging',
                      subtitle: chargingSummary,
                      icon: Icons.battery_charging_full_rounded,
                      accent: const Color(0xFF41C98A),
                      onTap: () => onOpen(DashScreen.charging),
                    ),
                    const _HubControlDivider(),
                    _HubControlRow(
                      title: 'ZRAM & Swap Manager',
                      subtitle: '$memory · Compression and swap policy',
                      icon: Icons.storage_rounded,
                      accent: const Color(0xFF67C2FF),
                      onTap: () => onOpen(DashScreen.zramSwap),
                    ),
                  ],
                ),
              ),
            ),
            const SizedBox(height: 12),
            _HubReveal(
              duration: 640,
              child: SurfaceCard(
                padding: const EdgeInsets.all(11),
                child: _HubControlRow(
                  title: 'Diagnostics',
                  subtitle: 'Sensors and hardware health',
                  value: snapshot.serviceStatusLabel,
                  icon: Icons.monitor_heart_rounded,
                  accent: const Color(0xFF74E6C6),
                  onTap: () => onOpen(DashScreen.diagnostics),
                ),
              ),
            ),
            const SizedBox(height: 12),
            _HubReveal(
              duration: 700,
              child: SurfaceCard(
                padding: const EdgeInsets.all(11),
                child: _HubControlRow(
                  title: 'Health & Logs',
                  subtitle: 'Why a control did not take effect',
                  icon: Icons.receipt_long_rounded,
                  accent: const Color(0xFF74E6C6),
                  onTap: () => onOpen(DashScreen.healthLogs),
                ),
              ),
            ),
            const SizedBox(height: 12),
          ],
        );
      },
    );
  }
}

class _HubReveal extends StatelessWidget {
  const _HubReveal({required this.child, this.duration = 340});

  final Widget child;
  final int duration;

  @override
  Widget build(BuildContext context) {
    final moving =
        DashMotionViewportScope.inFlightOf(context) ||
        !TickerMode.valuesOf(context).enabled;
    return TweenAnimationBuilder<double>(
      tween: Tween<double>(begin: moving ? 1 : 0, end: 1),
      // A sliding page is already being revealed by the finger. Never keep
      // its content transparent behind a muted first-visit arrival ticker.
      duration: moving
          ? Duration.zero
          : DashInteractionSettings.motionDuration(duration),
      curve: DashInteractionSettings.transitionCurve,
      child: child,
      builder: (BuildContext context, double value, Widget? child) {
        return Opacity(
          opacity: value,
          child: Transform.translate(
            offset: Offset(0, (1 - value) * 10),
            child: child,
          ),
        );
      },
    );
  }
}

class _HubProfileHero extends StatelessWidget {
  const _HubProfileHero({
    required this.profile,
    required this.snapshot,
    required this.battery,
    required this.cores,
    required this.gpu,
    required this.gpuAccent,
    required this.onBattery,
    required this.onCpu,
    required this.onGpu,
  });
  final String profile;
  final DashBackendSnapshot snapshot;
  final String battery;
  final String cores;
  final String gpu;
  final Color gpuAccent;
  final VoidCallback onBattery;
  final VoidCallback onCpu;
  final VoidCallback onGpu;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return SurfaceCard(
      accent: colors.primary,
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  'HARDWARE CONTROLS',
                  style: TextStyle(
                    fontSize: 10,
                    fontWeight: FontWeight.w800,
                    letterSpacing: 1,
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ),
              const SizedBox(width: 10),
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 120),
                child: _HomeLiveBadge(snapshot: snapshot),
              ),
            ],
          ),
          const SizedBox(height: 10),
          const HubHeadline(),
          const SizedBox(height: 16),
          Row(
            children: [
              Expanded(
                child: _HubMetric(
                  label: 'BATTERY',
                  value: battery,
                  icon: Icons.battery_5_bar_rounded,
                  accent: const Color(0xFF41C98A),
                  onTap: onBattery,
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: _HubMetric(
                  label: 'CPU',
                  value: cores,
                  icon: Icons.memory_rounded,
                  accent: const Color(0xFF67C2FF),
                  onTap: onCpu,
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: _HubMetric(
                  label: 'GPU',
                  value: gpu,
                  icon: Icons.sports_esports_rounded,
                  accent: gpuAccent,
                  onTap: onGpu,
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _HubMetric extends StatelessWidget {
  const _HubMetric({
    required this.label,
    required this.value,
    required this.icon,
    required this.accent,
    required this.onTap,
  });

  final String label;
  final String value;
  final IconData icon;
  final Color accent;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return PressScale(
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 8),
        decoration: BoxDecoration(
          color: colors.surface.withValues(alpha: 0.50),
          borderRadius: BorderRadius.circular(13),
          border: Border.all(
            color: DashSurfaceLines.inset(colors),
            width: 0.85,
          ),
        ),
        child: Row(
          children: <Widget>[
            Icon(icon, size: 15, color: accent),
            const SizedBox(width: 6),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Text(
                    label,
                    maxLines: 1,
                    style: TextStyle(
                      fontSize: 8,
                      height: 1,
                      fontWeight: FontWeight.w800,
                      letterSpacing: 0.42,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(height: 4),
                  Text(
                    value,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      fontSize: 11.5,
                      height: 1,
                      fontWeight: FontWeight.w800,
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _HubCategoryCard extends StatelessWidget {
  const _HubCategoryCard({
    required this.title,
    required this.subtitle,
    required this.icon,
    required this.accent,
    required this.child,
  });

  final String title;
  final String subtitle;
  final IconData icon;
  final Color accent;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return SurfaceCard(
      padding: const EdgeInsets.all(11),
      accent: accent,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Padding(
            padding: const EdgeInsets.fromLTRB(2, 1, 2, 10),
            child: Row(
              children: <Widget>[
                Container(
                  width: 31,
                  height: 31,
                  decoration: BoxDecoration(
                    color: accent.withValues(alpha: 0.11),
                    borderRadius: BorderRadius.circular(11),
                  ),
                  child: Icon(icon, size: 17, color: accent),
                ),
                const SizedBox(width: 9),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Text(
                        title,
                        style: const TextStyle(
                          fontSize: 15.5,
                          fontWeight: FontWeight.w800,
                          letterSpacing: -0.22,
                        ),
                      ),
                      const SizedBox(height: 1),
                      Text(
                        subtitle,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 10.5,
                          color: colors.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
          child,
        ],
      ),
    );
  }
}

class _HubControlDivider extends StatelessWidget {
  const _HubControlDivider();

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(left: 52),
      child: Divider(
        height: 1,
        thickness: 0.8,
        color: DashSurfaceLines.divider(Theme.of(context).colorScheme),
      ),
    );
  }
}

class _HubControlRow extends StatelessWidget {
  const _HubControlRow({
    required this.title,
    required this.subtitle,
    required this.icon,
    required this.accent,
    required this.onTap,
    this.value,
    this.emphasized = false,
    this.wrapSubtitle = false,
  });

  final String title;
  final String subtitle;
  final String? value;
  final IconData icon;
  final Color accent;
  final VoidCallback onTap;
  final bool emphasized;
  final bool wrapSubtitle;

  @override
  Widget build(BuildContext context) {
    final ThemeData theme = Theme.of(context);
    final ColorScheme colors = theme.colorScheme;
    final bool dark = theme.brightness == Brightness.dark;

    return PressScale(
      onTap: onTap,
      child: Container(
        constraints: const BoxConstraints(minHeight: 62),
        padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 7),
        decoration: BoxDecoration(
          gradient: emphasized
              ? LinearGradient(
                  begin: Alignment.centerLeft,
                  end: Alignment.centerRight,
                  colors: <Color>[
                    accent.withValues(alpha: dark ? 0.095 : 0.060),
                    accent.withValues(alpha: 0.012),
                  ],
                )
              : null,
          borderRadius: BorderRadius.circular(15),
          border: emphasized
              ? Border.all(
                  color: accent.withValues(alpha: dark ? 0.16 : 0.12),
                  width: 0.7,
                )
              : null,
        ),
        child: Row(
          children: <Widget>[
            Container(
              width: 40,
              height: 40,
              decoration: BoxDecoration(
                gradient: LinearGradient(
                  begin: Alignment.topLeft,
                  end: Alignment.bottomRight,
                  colors: <Color>[
                    accent.withValues(alpha: dark ? 0.18 : 0.13),
                    accent.withValues(alpha: dark ? 0.08 : 0.055),
                  ],
                ),
                borderRadius: BorderRadius.circular(14),
                border: Border.all(
                  color: accent.withValues(alpha: dark ? 0.24 : 0.18),
                  width: 0.75,
                ),
              ),
              child: Icon(icon, size: 20, color: accent),
            ),
            const SizedBox(width: 10),
            Expanded(
              child: Column(
                mainAxisAlignment: MainAxisAlignment.center,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Text(
                    title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      fontSize: 13.5,
                      fontWeight: FontWeight.w800,
                      letterSpacing: -0.16,
                    ),
                  ),
                  const SizedBox(height: 2),
                  Text(
                    subtitle,
                    maxLines: wrapSubtitle ? null : 1,
                    overflow: wrapSubtitle
                        ? TextOverflow.visible
                        : TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 10.4,
                      height: 1.12,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
            if (value != null) ...<Widget>[
              const SizedBox(width: 7),
              Container(
                constraints: const BoxConstraints(maxWidth: 78),
                padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 4),
                decoration: BoxDecoration(
                  color: accent.withValues(alpha: dark ? 0.13 : 0.09),
                  borderRadius: BorderRadius.circular(999),
                ),
                child: Text(
                  value!,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 9,
                    fontWeight: FontWeight.w800,
                    color: accent,
                  ),
                ),
              ),
            ],
            const SizedBox(width: 5),
            Icon(
              Icons.chevron_right_rounded,
              size: 20,
              color: colors.onSurfaceVariant.withValues(alpha: 0.65),
            ),
          ],
        ),
      ),
    );
  }
}

