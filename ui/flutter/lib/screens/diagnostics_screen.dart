part of '../main.dart';

class DiagnosticsScreen extends StatefulWidget {
  const DiagnosticsScreen({required this.onBack, super.key});

  final VoidCallback onBack;

  @override
  State<DiagnosticsScreen> createState() => _DiagnosticsScreenState();
}

class _DiagnosticsScreenState extends State<DiagnosticsScreen> {
  @override
  void initState() {
    super.initState();
    DashBackend.instance.refresh();
  }

  @override
  Widget build(BuildContext context) {
    const Color accent = Color(0xFF74E6C6);

    return _BackendSnapshotBuilder(
      builder: (DashBackendSnapshot snapshot) {
        final DashBackend backend = DashBackend.instance;
        final int phase = backend.extendedValue(0);
        final int perfSupported = backend.extendedValue(11);
        final int perfVerified = backend.extendedValue(12);
        final int perfOk = backend.extendedValue(13);
        final int persistence = backend.extendedValue(26);
        final int displayAck = backend.extendedValue(28);
        final int touchAck = backend.extendedValue(29);

        final List<int> drifts = <int>[
          backend.extendedValue(14),
          backend.extendedValue(15),
          backend.extendedValue(16),
          backend.extendedValue(17),
          backend.extendedValue(18),
        ];

        final List<int> knownDrifts = drifts
            .where((int value) => value >= 0)
            .toList();

        final bool noKnownDrift =
            knownDrifts.isEmpty || knownDrifts.every((int value) => value == 0);

        return DashScrollPage(
          children: <Widget>[
            DetailHeader(title: 'Diagnostics', onBack: widget.onBack),
            const SizedBox(height: 4),
            Text(
              'Real-time hardware status and system health checks',
              style: TextStyle(
                fontSize: 13.5,
                color: Theme.of(context).colorScheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 10),
            HeroCard(
              icon: Icons.monitor_heart_rounded,
              accent: accent,
              title: snapshot.ready && !snapshot.serviceEnabled
                  ? 'Dash Essential Disabled'
                  : snapshot.ready
                  ? 'System Health Normal'
                  : snapshot.connection == DashConnectionState.connecting
                  ? 'Connecting to System Service'
                  : 'System Service Unavailable',
              subtitle: snapshot.ready && !snapshot.serviceEnabled
                  ? 'Hardware control is paused; enable Dash Essential in Settings'
                  : phase == 16
                  ? 'All hardware controllers and telemetry streams active'
                  : 'Waiting for system background service',
            ),
            const SizedBox(height: 9),
            SurfaceCard(
              child: Column(
                children: <Widget>[
                  _DiagnosticRow(
                    label: 'Hardware Controller',
                    good: snapshot.controlsAvailable && phase == 16,
                    detail: snapshot.ready && !snapshot.serviceEnabled
                        ? 'Disabled'
                        : snapshot.ready
                        ? 'Online & Ready'
                        : snapshot.serviceStatusLabel,
                  ),
                  const Divider(height: 14),
                  _DiagnosticRow(
                    label: 'Touch Controller',
                    good: snapshot.touchHal == 1,
                    detail: snapshot.touchHal == 1 ? 'Active' : 'Unavailable',
                  ),
                  const Divider(height: 14),
                  _DiagnosticRow(
                    label: 'Display Engine',
                    good: snapshot.displayHal == 1,
                    detail: snapshot.displayHal == 1 ? 'Active' : 'Unavailable',
                  ),
                  const Divider(height: 14),
                  _DiagnosticRow(
                    label: 'Saved Preferences',
                    good: persistence == 1,
                    detail: persistence == 1 ? 'Loaded' : 'Not loaded',
                  ),
                  const Divider(height: 14),
                  _DiagnosticRow(
                    label: 'System Optimizations',
                    good:
                        perfOk == 1 &&
                        perfSupported > 0 &&
                        perfSupported == perfVerified,
                    detail: perfSupported >= 0
                        ? '$perfVerified / $perfSupported active'
                        : 'Checking...',
                  ),
                  const Divider(height: 14),
                  _DiagnosticRow(
                    label: 'Hardware Sync Check',
                    good: noKnownDrift,
                    detail: noKnownDrift ? 'In sync' : 'Adjusting...',
                  ),
                  const Divider(height: 14),
                  _DiagnosticRow(
                    label: 'Display Bridge',
                    good: displayAck == 1,
                    detail: displayAck == 1
                        ? 'Ready'
                        : displayAck == 0
                        ? 'Failed'
                        : 'Active',
                  ),
                  const Divider(height: 14),
                  _DiagnosticRow(
                    label: 'Touch Bridge',
                    good: touchAck == 1,
                    detail: touchAck == 1
                        ? 'Ready'
                        : touchAck == 0
                        ? 'Failed'
                        : 'Active',
                  ),
                ],
              ),
            ),
          ],
        );
      },
    );
  }
}

class _ExpertSliderRow extends StatefulWidget {
  const _ExpertSliderRow({
    required this.title,
    required this.value,
    required this.min,
    required this.max,
    required this.defaultValue,
    required this.enabled,
    required this.onChanged,
    this.activeColor,
  });

  final String title;
  final int value;
  final int min;
  final int max;
  final int defaultValue;
  final bool enabled;
  final bool Function(int) onChanged;
  final Color? activeColor;

  @override
  State<_ExpertSliderRow> createState() => _ExpertSliderRowState();
}

class _ExpertSliderRowState extends State<_ExpertSliderRow> {
  late double _preview;
  bool _dragging = false;

  int _lastSent = 0;
  int _lastAccepted = 0;
  int? _lastHapticBucket;

  DateTime _lastSendAt = DateTime.fromMillisecondsSinceEpoch(0);

  int _hapticBucket(int value) {
    final int span = widget.max - widget.min;

    // About 18 meaningful tactile steps across any channel range.
    // This keeps the slider tactile without buzzing on every pixel.
    final int stride = span <= 18 ? 1 : (span / 18).ceil();

    return (value - widget.min) ~/ stride;
  }

  int _safeValue() {
    if (widget.value >= widget.min && widget.value <= widget.max) {
      return widget.value;
    }

    return widget.defaultValue;
  }

  @override
  void initState() {
    super.initState();
    final int value = _safeValue();
    _preview = value.toDouble();
    _lastSent = value;
    _lastAccepted = value;
  }

  @override
  void didUpdateWidget(covariant _ExpertSliderRow oldWidget) {
    super.didUpdateWidget(oldWidget);

    if (!_dragging &&
        (oldWidget.value != widget.value ||
            oldWidget.min != widget.min ||
            oldWidget.max != widget.max)) {
      final int value = _safeValue();
      _preview = value.toDouble();
      _lastSent = value;
      _lastAccepted = value;
    }
  }

  void _tryLiveApply(int value, {bool force = false}) {
    if (value == _lastSent) {
      return;
    }

    final DateTime now = DateTime.now();

    if (!force && now.difference(_lastSendAt).inMilliseconds < 80) {
      return;
    }

    _lastSendAt = now;
    _lastSent = value;

    final bool accepted = widget.onChanged(value);

    if (accepted) {
      _lastAccepted = value;
    }
  }

  void _start(double value) {
    final int rounded = value.round();

    setState(() {
      _dragging = true;
      _preview = value;
    });

    _lastSent = rounded;
    _lastAccepted = rounded;
    _lastHapticBucket = _hapticBucket(rounded);
    _lastSendAt = DateTime.now();

    DashHaptics.segment();
  }

  void _drag(double value) {
    setState(() {
      // Local visual/value update happens on every Flutter slider event.
      // The thumb and numeric label therefore follow the finger directly.
      _preview = value;
    });

    final int rounded = value.round().clamp(widget.min, widget.max);

    final int bucket = _hapticBucket(rounded);

    if (_lastHapticBucket != bucket) {
      _lastHapticBucket = bucket;
      DashHaptics.frequentSegment();
    }

    // Real DisplayFeature HAL updates continue while dragging,
    // but are rate-limited so Binder work cannot make the thumb sticky.
    _tryLiveApply(rounded);
  }

  void _finish(double value) {
    final int rounded = value.round().clamp(widget.min, widget.max);

    _tryLiveApply(rounded, force: true);

    setState(() {
      _dragging = false;
      _preview = rounded.toDouble();
    });

    _lastHapticBucket = null;

    if (_lastAccepted == rounded) {
      DashHaptics.confirm();
    } else {
      DashHaptics.reject();
    }
  }

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    final Color trackColor = widget.activeColor ?? colors.primary;

    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  widget.title,
                  style: const TextStyle(
                    fontSize: 13.5,
                    fontWeight: FontWeight.w700,
                  ),
                ),
              ),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
                decoration: BoxDecoration(
                  color: trackColor.withValues(alpha: 0.12),
                  borderRadius: BorderRadius.circular(6),
                ),
                child: Text(
                  '${_preview.round()}',
                  style: TextStyle(
                    fontSize: 12,
                    fontWeight: FontWeight.w900,
                    color: trackColor,
                    fontFamily: 'monospace',
                  ),
                ),
              ),
            ],
          ),
          RepaintBoundary(
            child: SliderTheme(
              data: SliderTheme.of(context).copyWith(
                activeTrackColor: trackColor,
                thumbColor: trackColor,
                inactiveTrackColor: trackColor.withValues(alpha: 0.18),
                overlayColor: trackColor.withValues(alpha: 0.14),
                trackHeight: 3.5,
                thumbShape: const RoundSliderThumbShape(
                  enabledThumbRadius: 6.5,
                ),
              ),
              child: Slider(
                value: _preview.clamp(
                  widget.min.toDouble(),
                  widget.max.toDouble(),
                ),
                min: widget.min.toDouble(),
                max: widget.max.toDouble(),
                onChangeStart: widget.enabled ? _start : null,
                onChanged: widget.enabled ? _drag : null,
                onChangeEnd: widget.enabled ? _finish : null,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _SliderCard extends StatefulWidget {
  const _SliderCard({
    required this.title,
    required this.subtitle,
    required this.value,
    required this.min,
    required this.max,
    required this.defaultValue,
    required this.enabled,
    required this.onChanged,
  });

  final String title;
  final String subtitle;
  final int value;
  final int min;
  final int max;
  final int defaultValue;
  final bool enabled;
  final bool Function(int) onChanged;

  @override
  State<_SliderCard> createState() => _SliderCardState();
}

class _SliderCardState extends State<_SliderCard> {
  late double _preview;
  bool _dragging = false;
  int? _lastHapticBucket;

  int _safeValue() {
    if (widget.value >= widget.min && widget.value <= widget.max) {
      return widget.value;
    }
    return widget.defaultValue;
  }

  int _hapticBucket(double value) {
    final int span = widget.max - widget.min;
    final int stride = span <= 24 ? 1 : (span / 24).ceil();
    return (value.round() - widget.min) ~/ stride;
  }

  @override
  void initState() {
    super.initState();
    _preview = _safeValue().toDouble();
  }

  @override
  void didUpdateWidget(covariant _SliderCard oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!_dragging &&
        (oldWidget.value != widget.value ||
            oldWidget.min != widget.min ||
            oldWidget.max != widget.max)) {
      _preview = _safeValue().toDouble();
    }
  }

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    final bool known = widget.value >= widget.min && widget.value <= widget.max;

    return SurfaceCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Row(
            children: <Widget>[
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      widget.title,
                      style: const TextStyle(
                        fontSize: 14.5,
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      widget.subtitle,
                      style: TextStyle(
                        fontSize: 11.5,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
              Text(
                known ? '${_preview.round()}' : '—',
                style: const TextStyle(
                  fontSize: 13,
                  fontWeight: FontWeight.w800,
                ),
              ),
            ],
          ),
          Slider(
            value: _preview.clamp(widget.min.toDouble(), widget.max.toDouble()),
            min: widget.min.toDouble(),
            max: widget.max.toDouble(),
            divisions: widget.max - widget.min,
            onChangeStart: widget.enabled
                ? (double value) {
                    _lastHapticBucket = _hapticBucket(value);
                    setState(() => _dragging = true);
                  }
                : null,
            onChanged: widget.enabled
                ? (double value) {
                    final int bucket = _hapticBucket(value);
                    if (_lastHapticBucket != bucket) {
                      _lastHapticBucket = bucket;
                      DashHaptics.frequentSegment();
                    }
                    setState(() => _preview = value);
                  }
                : null,
            onChangeEnd: widget.enabled
                ? (double value) {
                    final int selected = value.round();
                    final bool accepted = widget.onChanged(selected);

                    if (accepted) {
                      DashHaptics.segment();
                    } else {
                      DashHaptics.reject();
                    }

                    setState(() {
                      _preview = selected.toDouble();
                      _dragging = false;
                      _lastHapticBucket = null;
                    });
                  }
                : null,
          ),
        ],
      ),
    );
  }
}

class _PersistenceStatusRow extends StatelessWidget {
  const _PersistenceStatusRow({required this.label, required this.state});

  final String label;
  final int state;

  @override
  Widget build(BuildContext context) {
    return _DiagnosticRow(
      label: label,
      good: state == 0,
      detail: state == 0
          ? 'Verified'
          : state == 1
          ? 'Vendor drift detected · guard will reassert'
          : 'No persisted selection yet',
    );
  }
}

class _BackendSnapshotBuilder extends StatelessWidget {
  const _BackendSnapshotBuilder({required this.builder});
  final Widget Function(DashBackendSnapshot snapshot) builder;

  @override
  Widget build(BuildContext context) {
    return DashMotionStreamBuilder<DashBackendSnapshot>(
      stream: DashBackend.instance.snapshots,
      readLatest: () => DashBackend.instance.latest,
      builder: builder,
    );
  }
}

class _InfoBlock extends StatelessWidget {
  const _InfoBlock({required this.title, required this.text});
  final String title;
  final String text;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        Text(
          title,
          style: const TextStyle(fontSize: 15.5, fontWeight: FontWeight.w700),
        ),
        const SizedBox(height: 5),
        Text(
          text,
          style: TextStyle(
            fontSize: 12.5,
            height: 1.35,
            color: Theme.of(context).colorScheme.onSurfaceVariant,
          ),
        ),
      ],
    );
  }
}

class _SwitchCard extends StatelessWidget {
  const _SwitchCard({
    required this.icon,
    required this.accent,
    required this.title,
    required this.subtitle,
    required this.value,
    required this.enabled,
    required this.stateKnown,
    this.unknownLabel = 'SESSION',
    required this.onChanged,
  });

  final IconData icon;
  final Color accent;
  final String title;
  final String subtitle;
  final bool value;
  final bool enabled;
  final bool stateKnown;
  final String unknownLabel;
  final bool Function(bool) onChanged;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return SurfaceCard(
      padding: const EdgeInsets.fromLTRB(13, 12, 8, 12),
      child: Row(
        children: <Widget>[
          AnimatedContainer(
            duration: const Duration(milliseconds: 220),
            width: 43,
            height: 43,
            decoration: BoxDecoration(
              gradient: LinearGradient(
                colors: <Color>[
                  accent.withValues(alpha: value ? 0.24 : 0.13),
                  accent.withValues(alpha: 0.055),
                ],
              ),
              borderRadius: BorderRadius.circular(14),
              border: Border.all(
                color: accent.withValues(alpha: value ? 0.27 : 0.13),
              ),
            ),
            child: Icon(icon, color: accent, size: 21),
          ),
          const SizedBox(width: 11),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    Flexible(
                      child: Text(
                        title,
                        style: const TextStyle(
                          fontSize: 14.5,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                    ),
                    if (!stateKnown) ...<Widget>[
                      const SizedBox(width: 6),
                      StatusPill(
                        label: unknownLabel,
                        accent: colors.onSurfaceVariant,
                      ),
                    ],
                  ],
                ),
                const SizedBox(height: 3),
                Text(
                  subtitle,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    height: 1.2,
                    fontSize: 11.5,
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ],
            ),
          ),
          Switch.adaptive(
            value: value,
            onChanged: enabled
                ? (bool v) {
                    final bool accepted = onChanged(v);
                    if (accepted) {
                      DashHaptics.toggle(v);
                    } else {
                      DashHaptics.reject();
                    }
                  }
                : null,
            activeThumbColor: accent,
            activeTrackColor: accent.withValues(alpha: 0.34),
          ),
        ],
      ),
    );
  }
}

class _ChoiceOption {
  const _ChoiceOption(this.code, this.label);
  final int code;
  final String label;
}

class _ChoiceCard extends StatelessWidget {
  const _ChoiceCard({
    required this.title,
    required this.subtitle,
    required this.icon,
    required this.accent,
    required this.selectedCode,
    required this.options,
    required this.enabled,
    required this.onSelected,
  });

  final String title;
  final String subtitle;
  final IconData icon;
  final Color accent;
  final int selectedCode;
  final List<_ChoiceOption> options;
  final bool enabled;
  final bool Function(int) onSelected;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    _ChoiceOption? selected;

    for (final _ChoiceOption option in options) {
      if (option.code == selectedCode) {
        selected = option;
      }
    }

    return SurfaceCard(
      padding: const EdgeInsets.fromLTRB(13, 12, 12, 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Row(
            children: <Widget>[
              IconTile(icon: icon, accent: accent, size: 42),
              const SizedBox(width: 10),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      title,
                      style: const TextStyle(
                        fontSize: 14.5,
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      subtitle,
                      style: TextStyle(
                        fontSize: 11.2,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
              StatusPill(
                label: selected?.label ?? 'UNSET',
                accent: selected == null ? colors.onSurfaceVariant : accent,
              ),
            ],
          ),
          const SizedBox(height: 11),
          Wrap(
            spacing: 7,
            runSpacing: 7,
            children: <Widget>[
              for (final _ChoiceOption option in options)
                ChoiceChip(
                  label: Text(option.label),
                  selected: option.code == selectedCode,
                  onSelected: enabled
                      ? (bool selected) {
                          if (selected) {
                            final bool accepted = onSelected(option.code);
                            if (accepted) {
                              DashHaptics.segment();
                            } else {
                              DashHaptics.reject();
                            }
                          }
                        }
                      : null,
                  showCheckmark: false,
                  visualDensity: VisualDensity.compact,
                  selectedColor: accent.withValues(alpha: 0.15),
                  backgroundColor: colors.surfaceContainer.withValues(
                    alpha: 0.46,
                  ),
                  side: BorderSide(
                    color: option.code == selectedCode
                        ? accent.withValues(alpha: 0.38)
                        : colors.outline.withValues(alpha: 0.56),
                  ),
                  shape: RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(12),
                  ),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

class _CpuStatusRow extends StatelessWidget {
  const _CpuStatusRow({
    required this.cpu,
    required this.online,
    required this.frequency,
    required this.toggleEnabled,
    required this.onChanged,
    this.accent = const Color(0xFF67C2FF),
    this.clusterTag,
  });

  final int cpu;
  final bool online;
  final String frequency;
  final bool toggleEnabled;
  final ValueChanged<bool>? onChanged;
  final Color accent;
  final String? clusterTag;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Row(
        children: <Widget>[
          Container(
            width: 36,
            height: 36,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: accent.withValues(alpha: online ? 0.14 : 0.06),
              borderRadius: BorderRadius.circular(11),
              border: Border.all(
                color: accent.withValues(alpha: online ? 0.28 : 0.12),
              ),
            ),
            child: Text(
              '$cpu',
              style: TextStyle(
                fontSize: 13,
                fontWeight: FontWeight.w900,
                color: online ? accent : Colors.grey,
              ),
            ),
          ),
          const SizedBox(width: 11),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Wrap(
                  crossAxisAlignment: WrapCrossAlignment.center,
                  spacing: 6,
                  runSpacing: 4,
                  children: <Widget>[
                    Text(
                      'CPU$cpu',
                      style: const TextStyle(
                        fontSize: 13.8,
                        fontWeight: FontWeight.w800,
                      ),
                    ),
                    if (clusterTag != null) ...<Widget>[
                      const SizedBox(width: 6),
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 5,
                          vertical: 2,
                        ),
                        decoration: BoxDecoration(
                          color: accent.withValues(alpha: 0.12),
                          borderRadius: BorderRadius.circular(6),
                        ),
                        child: Text(
                          clusterTag!,
                          style: TextStyle(
                            fontSize: 8.5,
                            fontWeight: FontWeight.w800,
                            letterSpacing: 0.4,
                            color: accent,
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
                const SizedBox(height: 2),
                Text(
                  cpu == 0 ? '$frequency · pinned master' : frequency,
                  style: TextStyle(
                    fontSize: 11.2,
                    color: Theme.of(context).colorScheme.onSurfaceVariant,
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(width: 8),
          StatusPill(
            label: online ? 'ONLINE' : 'OFFLINE',
            accent: online ? const Color(0xFF41C98A) : const Color(0xFFFF7A7A),
          ),
          const SizedBox(width: 4),
          Switch.adaptive(
            value: online,
            onChanged: toggleEnabled
                ? DashHaptics.toggleCallback(onChanged)
                : null,
            activeThumbColor: accent,
            activeTrackColor: accent.withValues(alpha: 0.35),
          ),
        ],
      ),
    );
  }
}

class _DiagnosticRow extends StatelessWidget {
  const _DiagnosticRow({
    required this.label,
    required this.good,
    required this.detail,
  });
  final String label;
  final bool good;
  final String detail;
  @override
  Widget build(BuildContext context) => Row(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Padding(
        padding: const EdgeInsets.only(top: 2),
        child: Icon(
          good ? Icons.check_circle_rounded : Icons.error_outline_rounded,
          size: 18,
          color: good ? const Color(0xFF41C98A) : const Color(0xFFFFB84D),
        ),
      ),
      const SizedBox(width: 10),
      Expanded(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              label,
              style: const TextStyle(
                fontSize: 12,
                height: 1.35,
                fontWeight: FontWeight.w700,
              ),
            ),
            const SizedBox(height: 3),
            Text(
              detail,
              softWrap: true,
              style: TextStyle(
                fontSize: 11.5,
                height: 1.45,
                color: Theme.of(context).colorScheme.onSurfaceVariant,
              ),
            ),
          ],
        ),
      ),
    ],
  );
}

