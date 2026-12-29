part of '../main.dart';

class HomeScreen extends StatelessWidget {
  const HomeScreen({
    required this.onOpen,
    required this.onHubs,
    required this.onSupport,
    super.key,
  });

  final ValueChanged<DashScreen> onOpen;
  final VoidCallback onHubs;
  final VoidCallback onSupport;

  @override
  Widget build(BuildContext context) {
    return DashScrollPage(
      children: <Widget>[
        const DashHeader(
          title: 'Dash Essential',
          subtitle: 'Precision you can feel.',
          large: false,
        ),
        const SizedBox(height: 10),
        _HomePulseHero(onOpen: onOpen),
        const SizedBox(height: 14),
        const SectionLabel('Live hardware'),
        const SizedBox(height: 8),
        _LiveOverviewGrid(onOpen: onOpen),
        const SizedBox(height: 14),
        const SectionLabel('Quick controls'),
        const SizedBox(height: 8),
        _HomeQuickActions(onOpen: onOpen),
        const SizedBox(height: 14),
        _ControlCenterPortal(onTap: onHubs),
        const SizedBox(height: 14),
        const SectionLabel('Useful shortcuts'),
        const SizedBox(height: 8),
        _HomeShortcutPanel(onOpen: onOpen, onSupport: onSupport),
        const SizedBox(height: 12),
      ],
    );
  }
}

class _HomePulseHero extends StatelessWidget {
  const _HomePulseHero({required this.onOpen});

  final ValueChanged<DashScreen> onOpen;

  @override
  Widget build(BuildContext context) {
    return _BackendSnapshotBuilder(
      builder: (DashBackendSnapshot snapshot) {
        final ThemeData theme = Theme.of(context);
        final ColorScheme colors = theme.colorScheme;
        final bool dark = theme.brightness == Brightness.dark;
        final DashBackend backend = DashBackend.instance;
        final DashAppearanceConfig appearance = DashAppearanceScope.of(context);
        final int activePerf = snapshot.performanceProfile >= 0
            ? snapshot.performanceProfile
            : 0;
        final String profile = _dashPerformanceLabel(activePerf);
        final Color profileAccent = switch (activePerf) {
          2 => const Color(0xFF35C997),
          1 => const Color(0xFFFFB84D),
          3 => const Color(0xFFFF5252),
          _ => const Color(0xFF4EA8DE),
        };
        final IconData profileIcon = switch (activePerf) {
          2 => Icons.eco_rounded,
          1 => Icons.sports_esports_rounded,
          3 => Icons.local_fire_department_rounded,
          _ => Icons.balance_rounded,
        };
        final String profileDescription = switch (activePerf) {
          2 => 'Efficiency-first clocks and reduced power demand',
          1 => 'Unrestricted 338–1612 MHz GPU scaling with GED boost',
          3 => 'GPU locked at the 1612 MHz hardware ceiling',
          _ => 'OEM-balanced performance and efficiency for everyday use',
        };
        final int onlineCores = _dashOnlineCoreCount(snapshot);
        final String battery = snapshot.batteryCapacity >= 0
            ? '${snapshot.batteryCapacity}%'
            : '—';
        final String temperature = snapshot.batteryTempC == null
            ? '—'
            : '${snapshot.batteryTempC!.toStringAsFixed(1)}°C';
        final String touchValue = switch (snapshot.touchState) {
          1 => '240 Hz',
          2 => '480 Hz',
          3 => 'Super',
          _ => 'OEM',
        };
        final String touchDetail = switch (snapshot.touchState) {
          1 || 2 => 'Fixed target',
          3 => '1000 / 500 Hz',
          _ => 'ROM control',
        };
        final int liveGpuFreq = backend.extendedValue(46) >= 338
            ? backend.extendedValue(46)
            : 0;
        final String gpu = liveGpuFreq > 0 ? '$liveGpuFreq MHz' : '—';

        final Widget hero = Stack(
          children: <Widget>[
            if (appearance.heroGlow)
              Positioned.fill(
                child: Container(
                  margin: const EdgeInsets.all(4),
                  decoration: BoxDecoration(
                    borderRadius: BorderRadius.circular(
                      appearance.cardRadius + 5,
                    ),
                    boxShadow: <BoxShadow>[
                      BoxShadow(
                        color: profileAccent.withValues(alpha: 0.17),
                        blurRadius: 31,
                        spreadRadius: -4,
                      ),
                    ],
                  ),
                ),
              ),
            SurfaceCard(
              padding: EdgeInsets.zero,
              accent: profileAccent,
              child: ClipRRect(
                borderRadius: BorderRadius.circular(appearance.cardRadius),
                child: Stack(
                  children: <Widget>[
                    Positioned.fill(
                      child: DecoratedBox(
                        decoration: BoxDecoration(
                          gradient: LinearGradient(
                            begin: Alignment.topLeft,
                            end: Alignment.bottomRight,
                            colors: <Color>[
                              profileAccent.withValues(
                                alpha: dark ? 0.15 : 0.12,
                              ),
                              colors.surface.withValues(
                                alpha: dark ? 0.76 : 0.90,
                              ),
                              const Color(
                                0xFFB087FF,
                              ).withValues(alpha: dark ? 0.06 : 0.045),
                            ],
                            stops: const <double>[0, 0.58, 1],
                          ),
                        ),
                      ),
                    ),
                    Positioned(
                      right: -48,
                      top: -62,
                      width: 150,
                      height: 150,
                      child: DecoratedBox(
                        decoration: BoxDecoration(
                          shape: BoxShape.circle,
                          gradient: RadialGradient(
                            colors: <Color>[
                              profileAccent.withValues(
                                alpha: dark ? 0.15 : 0.12,
                              ),
                              profileAccent.withValues(alpha: 0),
                            ],
                          ),
                        ),
                      ),
                    ),
                    Positioned(
                      left: -38,
                      bottom: -64,
                      width: 132,
                      height: 132,
                      child: DecoratedBox(
                        decoration: BoxDecoration(
                          shape: BoxShape.circle,
                          gradient: RadialGradient(
                            colors: <Color>[
                              colors.secondary.withValues(
                                alpha: dark ? 0.08 : 0.055,
                              ),
                              colors.secondary.withValues(alpha: 0),
                            ],
                          ),
                        ),
                      ),
                    ),
                    Padding(
                      padding: const EdgeInsets.fromLTRB(15, 13, 15, 13),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: <Widget>[
                          Row(
                            children: <Widget>[
                              Container(
                                width: 7,
                                height: 7,
                                decoration: BoxDecoration(
                                  color: profileAccent,
                                  shape: BoxShape.circle,
                                  boxShadow: <BoxShadow>[
                                    BoxShadow(
                                      color: profileAccent.withValues(
                                        alpha: 0.60,
                                      ),
                                      blurRadius: 7,
                                    ),
                                  ],
                                ),
                              ),
                              const SizedBox(width: 7),
                              Expanded(
                                child: Text(
                                  'DEVICE PULSE',
                                  style: TextStyle(
                                    fontSize: 9.4,
                                    fontWeight: FontWeight.w800,
                                    letterSpacing: 1.05,
                                    color: colors.onSurfaceVariant,
                                  ),
                                ),
                              ),
                              const SizedBox(width: 8),
                              ConstrainedBox(
                                constraints: const BoxConstraints(
                                  maxWidth: 120,
                                ),
                                child: _HomeLiveBadge(snapshot: snapshot),
                              ),
                            ],
                          ),
                          const SizedBox(height: 11),
                          Row(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: <Widget>[
                              Expanded(
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: <Widget>[
                                    Text(
                                      profile,
                                      style: const TextStyle(
                                        fontSize: 27,
                                        height: 1,
                                        fontWeight: FontWeight.w900,
                                        letterSpacing: -0.72,
                                      ),
                                    ),
                                    const SizedBox(height: 6),
                                    Text(
                                      profileDescription,
                                      style: TextStyle(
                                        fontSize: 11,
                                        height: 1.28,
                                        fontWeight: FontWeight.w500,
                                        color: colors.onSurfaceVariant,
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                              const SizedBox(width: 10),
                              Container(
                                width: 49,
                                height: 49,
                                decoration: BoxDecoration(
                                  color: profileAccent.withValues(alpha: 0.12),
                                  borderRadius: BorderRadius.circular(17),
                                  border: Border.all(
                                    color: profileAccent.withValues(
                                      alpha: 0.22,
                                    ),
                                  ),
                                ),
                                child: Icon(
                                  profileIcon,
                                  size: 25,
                                  color: profileAccent,
                                ),
                              ),
                            ],
                          ),
                          const SizedBox(height: 12),
                          _HomeCoreVisualizer(
                            snapshot: snapshot,
                            onlineCores: onlineCores,
                            style: appearance.coreVisualizerStyle,
                          ),
                          const SizedBox(height: 10),
                          Row(
                            children: <Widget>[
                              Expanded(
                                child: _HomeHeroMetric(
                                  label: 'BATTERY',
                                  value: battery,
                                  detail: temperature,
                                  icon: Icons.battery_5_bar_rounded,
                                  accent: const Color(0xFF41C98A),
                                  onTap: () => onOpen(DashScreen.charging),
                                ),
                              ),
                              const SizedBox(width: 7),
                              Expanded(
                                child: _HomeHeroMetric(
                                  label: 'MALI GPU',
                                  value: gpu,
                                  detail: liveGpuFreq > 0
                                      ? 'Live clock'
                                      : 'Waiting for GPU',
                                  icon: Icons.sports_esports_rounded,
                                  accent: const Color(0xFFFF5252),
                                  onTap: () => onOpen(DashScreen.maliGpu),
                                ),
                              ),
                              const SizedBox(width: 7),
                              Expanded(
                                child: _HomeHeroMetric(
                                  label: 'TOUCH',
                                  value: touchValue,
                                  detail: touchDetail,
                                  icon: Icons.touch_app_rounded,
                                  accent: const Color(0xFF41C98A),
                                  onTap: () => onOpen(DashScreen.touchBoost),
                                ),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ],
        );

        return TweenAnimationBuilder<double>(
          tween: Tween<double>(begin: 0, end: 1),
          duration: DashInteractionSettings.motionDuration(420),
          curve: DashInteractionSettings.transitionCurve,
          child: hero,
          builder: (BuildContext context, double value, Widget? child) {
            return Opacity(
              opacity: value,
              child: Transform.translate(
                offset: Offset(0, (1 - value) * 12),
                child: child,
              ),
            );
          },
        );
      },
    );
  }
}

class _HomeHeroMetric extends StatelessWidget {
  const _HomeHeroMetric({
    required this.label,
    required this.value,
    required this.detail,
    required this.icon,
    required this.accent,
    required this.onTap,
  });

  final String label;
  final String value;
  final String detail;
  final IconData icon;
  final Color accent;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return PressScale(
      onTap: onTap,
      child: Container(
        constraints: const BoxConstraints(minHeight: 66),
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 7),
        decoration: BoxDecoration(
          color: colors.surface.withValues(alpha: 0.52),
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
                mainAxisAlignment: MainAxisAlignment.center,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Text(
                    label,
                    style: TextStyle(
                      fontSize: 8.5,
                      height: 1.2,
                      fontWeight: FontWeight.w800,
                      letterSpacing: 0.40,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(height: 4),
                  Text(
                    value,
                    style: const TextStyle(
                      fontSize: 14,
                      height: 1.2,
                      fontWeight: FontWeight.w900,
                    ),
                  ),
                  const SizedBox(height: 3),
                  Text(
                    detail,
                    style: TextStyle(
                      fontSize: 10,
                      height: 1.2,
                      color: colors.onSurfaceVariant,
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

class _HomeLiveBadge extends StatelessWidget {
  const _HomeLiveBadge({required this.snapshot});

  final DashBackendSnapshot snapshot;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    final bool online = snapshot.controlsAvailable;
    final Color accent = online
        ? const Color(0xFF41C98A)
        : colors.onSurfaceVariant;

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
      decoration: BoxDecoration(
        color: accent.withValues(alpha: 0.10),
        borderRadius: BorderRadius.circular(999),
        border: Border.all(color: accent.withValues(alpha: 0.24)),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Container(
            width: 6,
            height: 6,
            decoration: BoxDecoration(color: accent, shape: BoxShape.circle),
          ),
          const SizedBox(width: 5),
          Flexible(
            child: Text(
              snapshot.serviceStatusBadgeLabel,
              style: TextStyle(
                fontSize: 8.8,
                fontWeight: FontWeight.w800,
                letterSpacing: 0.48,
                color: accent,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _HomeCoreVisualizer extends StatelessWidget {
  const _HomeCoreVisualizer({
    required this.snapshot,
    required this.onlineCores,
    required this.style,
  });

  final DashBackendSnapshot snapshot;
  final int onlineCores;
  final int style;

  Color _coreColor(int cpu) {
    if (!snapshot.cpuOnline(cpu)) {
      return const Color(0xFF252A31);
    }
    if (cpu == 7) {
      return const Color(0xFFFF8E3C);
    }
    if (cpu >= 4) {
      return const Color(0xFFA066FF);
    }
    return const Color(0xFF4EA8DE);
  }

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    Widget indicator(int cpu) {
      final Color color = _coreColor(cpu);
      final bool online = snapshot.cpuOnline(cpu);

      if (style == 1) {
        return Container(
          width: 9,
          height: 9,
          margin: const EdgeInsets.symmetric(horizontal: 2.4),
          decoration: BoxDecoration(
            color: color,
            shape: BoxShape.circle,
            boxShadow: online
                ? <BoxShadow>[
                    BoxShadow(
                      color: color.withValues(alpha: 0.55),
                      blurRadius: 5,
                    ),
                  ]
                : null,
          ),
        );
      }

      if (style == 2) {
        return Container(
          width: 12,
          height: 9,
          margin: const EdgeInsets.symmetric(horizontal: 0.8),
          color: color,
        );
      }

      return Container(
        width: 8,
        height: 14,
        margin: const EdgeInsets.symmetric(horizontal: 2.3),
        decoration: BoxDecoration(
          color: color,
          borderRadius: BorderRadius.circular(3),
          boxShadow: online
              ? <BoxShadow>[
                  BoxShadow(
                    color: color.withValues(alpha: 0.38),
                    blurRadius: 4,
                  ),
                ]
              : null,
        ),
      );
    }

    Widget indicators = Row(
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[for (int cpu = 0; cpu < 8; cpu++) indicator(cpu)],
    );

    if (style == 2) {
      indicators = ClipRRect(
        borderRadius: BorderRadius.circular(99),
        child: indicators,
      );
    }

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
      decoration: BoxDecoration(
        color: colors.surface.withValues(alpha: 0.45),
        borderRadius: BorderRadius.circular(13),
        border: Border.all(color: DashSurfaceLines.inset(colors), width: 0.85),
      ),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final heading = Row(
            children: <Widget>[
              Text(
                'CPU',
                style: TextStyle(
                  fontSize: 8.6,
                  fontWeight: FontWeight.w800,
                  letterSpacing: 0.72,
                  color: colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(width: 7),
              Expanded(
                child: Text(
                  snapshot.ready
                      ? '$onlineCores / 8 online'
                      : 'Waiting for system',
                  style: const TextStyle(
                    fontSize: 10.3,
                    fontWeight: FontWeight.w700,
                  ),
                ),
              ),
            ],
          );
          if (constraints.maxWidth < 280 ||
              MediaQuery.textScalerOf(context).scale(10) > 12) {
            return Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [heading, const SizedBox(height: 8), indicators],
            );
          }
          return Row(
            children: [
              Expanded(child: heading),
              indicators,
            ],
          );
        },
      ),
    );
  }
}

class _HomeQuickActions extends StatelessWidget {
  const _HomeQuickActions({required this.onOpen});

  final ValueChanged<DashScreen> onOpen;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return SurfaceCard(
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 7),
      child: Row(
        children: <Widget>[
          Expanded(
            child: _HomeQuickAction(
              title: 'Mali GPU',
              subtitle: 'Profiles',
              icon: Icons.sports_esports_rounded,
              accent: const Color(0xFFFF5252),
              onTap: () => onOpen(DashScreen.maliGpu),
            ),
          ),
          Container(
            width: 1,
            height: 42,
            color: DashSurfaceLines.divider(colors),
          ),
          Expanded(
            child: _HomeQuickAction(
              title: 'Touch',
              subtitle: 'Response',
              icon: Icons.touch_app_rounded,
              accent: const Color(0xFF41C98A),
              onTap: () => onOpen(DashScreen.touchBoost),
            ),
          ),
          Container(
            width: 1,
            height: 42,
            color: DashSurfaceLines.divider(colors),
          ),
          Expanded(
            child: _HomeQuickAction(
              title: 'CPU',
              subtitle: 'Cores & MHz',
              icon: Icons.memory_rounded,
              accent: const Color(0xFF67C2FF),
              onTap: () => onOpen(DashScreen.cpuControl),
            ),
          ),
        ],
      ),
    );
  }
}

class _HomeQuickAction extends StatelessWidget {
  const _HomeQuickAction({
    required this.title,
    required this.subtitle,
    required this.icon,
    required this.accent,
    required this.onTap,
  });

  final String title;
  final String subtitle;
  final IconData icon;
  final Color accent;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return PressScale(
      onTap: onTap,
      child: Container(
        height: 61,
        padding: const EdgeInsets.symmetric(horizontal: 7),
        decoration: BoxDecoration(borderRadius: BorderRadius.circular(15)),
        child: Row(
          mainAxisAlignment: MainAxisAlignment.center,
          children: <Widget>[
            IconTile(icon: icon, accent: accent, size: 31),
            const SizedBox(width: 7),
            Flexible(
              child: Column(
                mainAxisAlignment: MainAxisAlignment.center,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Text(
                    title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      fontSize: 11.3,
                      fontWeight: FontWeight.w800,
                    ),
                  ),
                  const SizedBox(height: 1),
                  Text(
                    subtitle,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 8.8,
                      color: colors.onSurfaceVariant,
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

class _HomeShortcutPanel extends StatelessWidget {
  const _HomeShortcutPanel({required this.onOpen, required this.onSupport});

  final ValueChanged<DashScreen> onOpen;
  final VoidCallback onSupport;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    Widget divider() => Padding(
      padding: const EdgeInsets.only(left: 47),
      child: Divider(
        height: 1,
        thickness: 0.8,
        color: DashSurfaceLines.divider(colors),
      ),
    );

    return SurfaceCard(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 5),
      child: Column(
        children: <Widget>[
          _HomeShortcutRow(
            title: 'Diagnostics',
            subtitle: 'Live sensors and hardware health',
            icon: Icons.monitor_heart_rounded,
            accent: const Color(0xFF74E6C6),
            onTap: () => onOpen(DashScreen.diagnostics),
          ),
          divider(),
          _HomeShortcutRow(
            title: 'Health & Logs',
            subtitle: 'Why a control did not take effect',
            icon: Icons.receipt_long_rounded,
            accent: const Color(0xFF74E6C6),
            onTap: () => onOpen(DashScreen.healthLogs),
          ),
          divider(),
          _HomeShortcutRow(
            title: 'Resolution',
            subtitle: 'Canvas size, density and refresh details',
            icon: Icons.aspect_ratio_rounded,
            accent: const Color(0xFFFFBE63),
            onTap: () => onOpen(DashScreen.resolution),
          ),
          divider(),
          _HomeShortcutRow(
            title: 'Community & Support',
            subtitle: 'Project source, help and device community',
            icon: Icons.forum_outlined,
            accent: const Color(0xFF67C2FF),
            onTap: onSupport,
          ),
        ],
      ),
    );
  }
}

class _HomeShortcutRow extends StatelessWidget {
  const _HomeShortcutRow({
    required this.title,
    required this.subtitle,
    required this.icon,
    required this.accent,
    required this.onTap,
  });

  final String title;
  final String subtitle;
  final IconData icon;
  final Color accent;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return PressScale(
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 3, vertical: 6),
        decoration: BoxDecoration(borderRadius: BorderRadius.circular(15)),
        child: Row(
          children: <Widget>[
            Container(
              width: 38,
              height: 38,
              decoration: BoxDecoration(
                color: accent.withValues(alpha: 0.10),
                borderRadius: BorderRadius.circular(13),
              ),
              child: Icon(icon, size: 19, color: accent),
            ),
            const SizedBox(width: 10),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Text(
                    title,
                    style: const TextStyle(
                      fontSize: 13,
                      fontWeight: FontWeight.w800,
                    ),
                  ),
                  const SizedBox(height: 2),
                  Text(
                    subtitle,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 10.2,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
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

/// Who made this, and who made what it is made of. The upstream project, the
/// line it was ported along, this port, and the community that tests it.
class _CreditsCard extends StatelessWidget {
  const _CreditsCard();

  static const List<List<String>> _credits = <List<String>>[
    <String>[
      'NEESCHAL-3',
      'Rodin Essential, the upstream project this app is a port of',
    ],
    <String>[
      'Saan',
      'The SaanOS line of the port that carried the daemon to the next device',
    ],
    <String>['afrizal1211', 'This port to the MediaTek MT6991 dash platform'],
    <String>[
      '@PocoX8ProMaxID',
      'The Telegram community that tests every build on real hardware',
    ],
  ];

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    final bool isDark = Theme.of(context).brightness == Brightness.dark;

    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: isDark
            ? const Color(0xFF141416).withValues(alpha: 0.85)
            : Colors.white.withValues(alpha: 0.85),
        borderRadius: BorderRadius.circular(18),
        border: Border.all(
          color: colors.outline.withValues(alpha: 0.16),
          width: 1.2,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          for (int i = 0; i < _credits.length; i++) ...<Widget>[
            if (i > 0) const SizedBox(height: 10),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                SizedBox(
                  width: 108,
                  child: Text(
                    _credits[i][0],
                    style: TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.w800,
                      color: colors.primary,
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    _credits[i][1],
                    style: TextStyle(
                      fontSize: 11.5,
                      height: 1.45,
                      fontWeight: FontWeight.w500,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                ),
              ],
            ),
          ],
        ],
      ),
    );
  }
}

class _DisclaimerCard extends StatelessWidget {
  const _DisclaimerCard();

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    final bool isDark = Theme.of(context).brightness == Brightness.dark;

    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: isDark
            ? const Color(0xFF141416).withValues(alpha: 0.85)
            : Colors.white.withValues(alpha: 0.85),
        borderRadius: BorderRadius.circular(18),
        border: Border.all(
          color: const Color(0xFFFFB84D).withValues(alpha: 0.22),
          width: 1.2,
        ),
        boxShadow: <BoxShadow>[
          BoxShadow(
            color: Colors.black.withValues(alpha: isDark ? 0.25 : 0.04),
            blurRadius: 16,
            offset: const Offset(0, 4),
          ),
        ],
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Row(
            children: <Widget>[
              Container(
                width: 32,
                height: 32,
                decoration: BoxDecoration(
                  color: const Color(0xFFFFB84D).withValues(alpha: 0.14),
                  borderRadius: BorderRadius.circular(10),
                ),
                child: const Icon(
                  Icons.shield_outlined,
                  size: 18,
                  color: Color(0xFFFFB84D),
                ),
              ),
              const SizedBox(width: 10),
              const Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      'Kernel & Hardware Disclaimer',
                      style: TextStyle(
                        fontSize: 13,
                        fontWeight: FontWeight.w800,
                        letterSpacing: 0.2,
                      ),
                    ),
                    SizedBox(height: 1),
                    Text(
                      'Direct native hardware parameter tuning',
                      style: TextStyle(
                        fontSize: 10.5,
                        fontWeight: FontWeight.w600,
                        color: Color(0xFFFFB84D),
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
          const SizedBox(height: 10),
          Text(
            'Dash Essential provides direct kernel hardware tuning, MediaTek Mali GPU frequency locks, independent CPU frequency and topology control, and AIDL display calibrations via native ROM system interfaces. GPU modes never change CPU settings. Gaming Dynamic and Extreme Beast intentionally override only the vendor GPU cooling cap; sustained high clocks can cause severe heat, battery drain, instability, or hardware damage.',
            style: TextStyle(
              fontSize: 11.2,
              height: 1.45,
              color: colors.onSurfaceVariant.withValues(alpha: 0.9),
            ),
          ),
        ],
      ),
    );
  }
}

class _LiveOverviewGrid extends StatelessWidget {
  const _LiveOverviewGrid({required this.onOpen});

  final ValueChanged<DashScreen> onOpen;

  @override
  Widget build(BuildContext context) {
    return _BackendSnapshotBuilder(
      builder: (DashBackendSnapshot snapshot) {
        final DashBackend backend = DashBackend.instance;
        final int onlineCores = _dashOnlineCoreCount(snapshot);

        final gpuMhz = backend.extendedValue(46);
        final gpuValue = snapshot.ready && gpuMhz >= 338 ? '$gpuMhz MHz' : '—';
        final gpuSubtitle = snapshot.ready
            ? 'Live graphics clock'
            : 'Waiting for GPU';

        final String coreValue = snapshot.ready ? '$onlineCores / 8' : '—';
        final String coreSubtitle = backend.extendedValue(34) == 1
            ? 'Manual control'
            : 'Auto balance';

        final String display = switch (snapshot.displayColor) {
          0 => 'Original PRO',
          1 => 'Vivid',
          2 => 'Saturated',
          _ => 'OEM',
        };

        final String touch = _dashTouchLabel(snapshot.touchState);

        final int zramDiskMb = backend.extendedValue(39) > 0
            ? backend.extendedValue(39)
            : 8192;
        final int zramUsedMb = backend.extendedValue(42) >= 0
            ? backend.extendedValue(42)
            : 0;
        final int zramAlgCode = backend.extendedValue(44);
        final String zramAlg = switch (zramAlgCode) {
          1 => 'ZSTD',
          2 => 'LZO-RLE',
          3 => 'LZO',
          _ => 'LZ4',
        };

        final String memoryVal = '${(zramDiskMb / 1024).toStringAsFixed(1)} GB';
        final String memorySub = zramUsedMb > 0
            ? '${zramUsedMb}M used · $zramAlg'
            : 'ZRAM Pool · $zramAlg';

        final ColorScheme colors = Theme.of(context).colorScheme;

        return SurfaceCard(
          padding: EdgeInsets.zero,
          child: Column(
            children: <Widget>[
              Row(
                children: <Widget>[
                  Expanded(
                    child: _OverviewCard(
                      eyebrow: 'GPU',
                      value: gpuValue,
                      subtitle: gpuSubtitle,
                      icon: Icons.sports_esports_rounded,
                      accent: const Color(0xFFFF7279),
                      onTap: () => onOpen(DashScreen.maliGpu),
                    ),
                  ),
                  Container(
                    width: 1,
                    height: 54,
                    color: DashSurfaceLines.divider(colors),
                  ),
                  Expanded(
                    child: _OverviewCard(
                      eyebrow: 'CPU',
                      value: coreValue,
                      subtitle: coreSubtitle,
                      icon: Icons.memory_rounded,
                      accent: const Color(0xFF67C2FF),
                      onTap: () => onOpen(DashScreen.cpuControl),
                    ),
                  ),
                ],
              ),
              Divider(
                height: 1,
                thickness: 0.8,
                color: DashSurfaceLines.divider(colors),
              ),
              Row(
                children: <Widget>[
                  Expanded(
                    child: _OverviewCard(
                      eyebrow: 'DISPLAY',
                      value: display,
                      subtitle:
                          snapshot.displayColor < 0 && snapshot.touchState < 1
                          ? 'ROM colours'
                          : touch,
                      icon: Icons.display_settings_rounded,
                      accent: const Color(0xFFB087FF),
                      onTap: () => onOpen(DashScreen.displayStudio),
                    ),
                  ),
                  Container(
                    width: 1,
                    height: 54,
                    color: DashSurfaceLines.divider(colors),
                  ),
                  Expanded(
                    child: _OverviewCard(
                      eyebrow: 'MEMORY',
                      value: memoryVal,
                      subtitle: memorySub,
                      icon: Icons.layers_rounded,
                      accent: const Color(0xFFFFB84D),
                      onTap: () => onOpen(DashScreen.zramSwap),
                    ),
                  ),
                ],
              ),
            ],
          ),
        );
      },
    );
  }
}

class _OverviewCard extends StatelessWidget {
  const _OverviewCard({
    required this.eyebrow,
    required this.value,
    required this.subtitle,
    required this.icon,
    required this.accent,
    this.onTap,
  });

  final String eyebrow;
  final String value;
  final String subtitle;
  final IconData icon;
  final Color accent;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final bool dark = Theme.of(context).brightness == Brightness.dark;
    final ColorScheme colors = Theme.of(context).colorScheme;

    final Widget card = Container(
      constraints: const BoxConstraints(minHeight: 78),
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 11),
      decoration: BoxDecoration(borderRadius: BorderRadius.circular(16)),
      child: Row(
        children: <Widget>[
          Container(
            width: 35,
            height: 35,
            decoration: BoxDecoration(
              color: accent.withValues(alpha: dark ? 0.13 : 0.09),
              borderRadius: BorderRadius.circular(12),
              border: Border.all(
                color: accent.withValues(alpha: dark ? 0.24 : 0.16),
              ),
            ),
            child: Icon(icon, size: 18, color: accent),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              mainAxisAlignment: MainAxisAlignment.center,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Text(
                  eyebrow,
                  style: TextStyle(
                    fontSize: 8.4,
                    height: 1,
                    fontWeight: FontWeight.w800,
                    letterSpacing: 0.78,
                    color: colors.onSurfaceVariant,
                  ),
                ),
                const SizedBox(height: 4),
                Text(
                  value,
                  style: const TextStyle(
                    fontSize: 15,
                    height: 1,
                    fontWeight: FontWeight.w900,
                    letterSpacing: -0.25,
                  ),
                ),
                const SizedBox(height: 3),
                Text(
                  subtitle,
                  style: TextStyle(
                    fontSize: 9.4,
                    height: 1,
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ],
            ),
          ),
          Icon(
            Icons.chevron_right_rounded,
            size: 17,
            color: colors.onSurfaceVariant.withValues(alpha: 0.48),
          ),
        ],
      ),
    );

    if (onTap != null) {
      return PressScale(onTap: onTap!, child: card);
    }

    return card;
  }
}

class _ControlCenterPortal extends StatelessWidget {
  const _ControlCenterPortal({required this.onTap});

  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final bool dark = Theme.of(context).brightness == Brightness.dark;
    final ColorScheme colors = Theme.of(context).colorScheme;
    final Color accent = colors.primary;

    return PressScale(
      onTap: onTap,
      child: SurfaceCard(
        padding: const EdgeInsets.fromLTRB(16, 15, 13, 15),
        child: Row(
          children: <Widget>[
            Container(
              width: 50,
              height: 50,
              decoration: BoxDecoration(
                color: accent.withValues(alpha: dark ? 0.12 : 0.09),
                borderRadius: BorderRadius.circular(17),
                border: Border.all(
                  color: accent.withValues(alpha: dark ? 0.28 : 0.18),
                ),
              ),
              child: Icon(Icons.tune_rounded, color: accent, size: 25),
            ),
            const SizedBox(width: 13),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Row(
                    children: <Widget>[
                      const Expanded(
                        child: Text(
                          'Tune your device',
                          style: TextStyle(
                            fontSize: 16.5,
                            fontWeight: FontWeight.w900,
                            letterSpacing: -0.25,
                          ),
                        ),
                      ),
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 8,
                          vertical: 4,
                        ),
                        decoration: BoxDecoration(
                          color: accent.withValues(alpha: 0.12),
                          borderRadius: BorderRadius.circular(99),
                          border: Border.all(
                            color: accent.withValues(alpha: 0.25),
                          ),
                        ),
                        child: Text(
                          'CONTROL HUBS',
                          style: TextStyle(
                            fontSize: 8.2,
                            fontWeight: FontWeight.w900,
                            letterSpacing: 0.7,
                            color: accent,
                          ),
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 4),
                  Text(
                    'Every performance and hardware control in one place',
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 10.8,
                      height: 1.25,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 10),
            Icon(
              Icons.arrow_forward_ios_rounded,
              size: 16,
              color: colors.onSurfaceVariant,
            ),
          ],
        ),
      ),
    );
  }
}

int _dashOnlineCoreCount(DashBackendSnapshot snapshot) {
  int count = 0;

  for (int cpu = 0; cpu < 8; cpu += 1) {
    if (snapshot.cpuOnline(cpu)) {
      count += 1;
    }
  }

  return count;
}

String _dashPerformanceLabel(int profile) {
  return switch (profile) {
    0 => 'Stock Balanced',
    1 => 'Gaming Dynamic',
    2 => 'Battery Saver',
    3 => 'Extreme Beast',
    _ => 'Stock Balanced',
  };
}

String _dashTouchLabel(int profile) {
  return switch (profile) {
    1 => '240 Hz',
    2 => '480 Hz',
    3 => 'Super Touch',
    _ => 'OEM Control',
  };
}

