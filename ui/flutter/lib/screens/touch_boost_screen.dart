part of '../main.dart';

class TouchBoostScreen extends StatefulWidget {
  const TouchBoostScreen({required this.onBack, super.key});

  final VoidCallback onBack;

  @override
  State<TouchBoostScreen> createState() => _TouchBoostScreenState();
}

class _TouchBoostScreenState extends State<TouchBoostScreen> {
  int? _pendingProfile;
  Timer? _pendingTimer;

  @override
  void initState() {
    super.initState();
    DashBackend.instance.refresh();
  }

  @override
  void dispose() {
    _pendingTimer?.cancel();
    super.dispose();
  }

  bool _selectProfile(int profile) {
    final bool accepted = DashBackend.instance.setTouchProfile(profile);
    if (!accepted) {
      return false;
    }

    setState(() => _pendingProfile = profile);
    _pendingTimer?.cancel();
    _pendingTimer = Timer(const Duration(milliseconds: 3400), () {
      if (!mounted) return;
      setState(() => _pendingProfile = null);
      DashBackend.instance.refresh();
    });
    return true;
  }

  String _profileTitle(int profile) => switch (profile) {
    1 => '250 Hz Mode',
    2 => '500 Hz Mode',
    3 => '1000 Hz Output',
    _ => 'OEM Control',
  };

  String _profileRate(int profile) => switch (profile) {
    1 => '240 Hz native timing · simple testers display about 250',
    2 => '480 Hz native timing · simple testers display about 500',
    3 => 'Precise 1 ms Android output · native source remains 480 Hz',
    _ => 'Dash Essential override released · ROM-managed timing',
  };

  Color _profileAccent(int profile) => switch (profile) {
    1 => const Color(0xFFFFB84D),
    2 => const Color(0xFFFF6B57),
    3 => const Color(0xFFE95CFF),
    _ => const Color(0xFFFFB84D),
  };

  IconData _profileIcon(int profile) => switch (profile) {
    1 => Icons.sports_esports_rounded,
    2 => Icons.speed_rounded,
    3 => Icons.whatshot_rounded,
    _ => Icons.auto_awesome_rounded,
  };

  @override
  Widget build(BuildContext context) {
    return _BackendSnapshotBuilder(
      builder: (DashBackendSnapshot snapshot) {
        final DashBackend backend = DashBackend.instance;
        final int savedProfile =
            (1 <= snapshot.touchState && snapshot.touchState <= 3)
            ? snapshot.touchState
            : 0;
        final int activeProfile = _pendingProfile ?? savedProfile;
        final Color accent = _profileAccent(activeProfile);
        final int touchAck = backend.extendedValue(29);
        final int panelCode = backend.extendedValue(62);
        final int controlPath = backend.extendedValue(63);
        final String panel = switch (panelCode) {
          1 => 'Goodix GT9916',
          2 => 'FocalTech',
          _ => 'Panel auto-detect',
        };
        final String engine = switch (controlPath) {
          1 => 'Vendor HAL',
          2 => 'Direct driver fallback',
          3 => 'Dash Essential 1 ms output scheduler',
          _ => snapshot.touchHal == 1 ? 'Vendor HAL ready' : 'Unavailable',
        };
        final bool applying =
            _pendingProfile != null && savedProfile != _pendingProfile;
        final bool oemManaged = activeProfile == 0 && !applying;
        final bool controlsEnabled =
            snapshot.controlsAvailable &&
            snapshot.touchHal == 1 &&
            !snapshot.busy;

        return DashScrollPage(
          children: <Widget>[
            DetailHeader(title: 'Touch Response', onBack: widget.onBack),
            const SizedBox(height: 4),
            Text(
              'OEM Control leaves touch timing to your ROM by default. Choose an override to save it across restarts.',
              style: TextStyle(
                fontSize: 13.5,
                color: Theme.of(context).colorScheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 10),
            HeroCard(
              icon: _profileIcon(activeProfile),
              accent: accent,
              title: _profileTitle(activeProfile),
              subtitle: snapshot.touchHal == 1
                  ? '${_profileRate(activeProfile)} · $panel · $engine'
                  : 'Dash Essential touch engine unavailable on this vendor stack',
            ),
            const SizedBox(height: 12),
            _TouchProfileGrid(
              selectedProfile: activeProfile,
              enabled: controlsEnabled,
              onSelected: _selectProfile,
            ),
            const SizedBox(height: 12),
            SurfaceCard(
              accent: accent,
              child: Row(
                children: <Widget>[
                  IconTile(
                    icon: oemManaged
                        ? Icons.auto_awesome_rounded
                        : !applying && touchAck == 1
                        ? Icons.verified_rounded
                        : Icons.sync_rounded,
                    accent: oemManaged
                        ? Theme.of(context).colorScheme.primary
                        : !applying && touchAck == 1
                        ? const Color(0xFF41C98A)
                        : const Color(0xFFFFB84D),
                    size: 44,
                  ),
                  const SizedBox(width: 11),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        Text(
                          oemManaged
                              ? 'OEM-managed touch'
                              : !applying && touchAck == 1
                              ? 'Profile persisted'
                              : 'Applying touch pipeline',
                          style: const TextStyle(
                            fontSize: 14.5,
                            fontWeight: FontWeight.w700,
                          ),
                        ),
                        const SizedBox(height: 3),
                        Text(
                          oemManaged
                              ? 'No Dash Essential fixed-rate profile is active. Your ROM manages touch timing.'
                              : !applying && touchAck == 1
                              ? 'Reasserted after boot, screen wake, and vendor resets'
                              : 'Waiting for the panel HAL to confirm every required mode',
                          style: TextStyle(
                            fontSize: 11.5,
                            height: 1.25,
                            color: Theme.of(
                              context,
                            ).colorScheme.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: 12),
            const SurfaceCard(
              child: _InfoBlock(
                title: 'Tester values',
                text:
                    '250 uses the native 240 Hz panel target and 500 uses the native 480 Hz target; simple tester apps round those values to about 250 and 500. The 1000 option delivers a one-millisecond Android event stream from the 480 Hz native source. OEM Control releases the fixed profile and returns timing to vendor management.',
              ),
            ),
          ],
        );
      },
    );
  }
}

class _TouchProfileGrid extends StatelessWidget {
  const _TouchProfileGrid({
    required this.selectedProfile,
    required this.enabled,
    required this.onSelected,
  });

  final int selectedProfile;
  final bool enabled;
  final bool Function(int) onSelected;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        Text(
          'TOUCH MODES',
          style: TextStyle(
            fontSize: 11,
            fontWeight: FontWeight.w800,
            letterSpacing: 0.65,
            color: Theme.of(context).colorScheme.onSurfaceVariant,
          ),
        ),
        const SizedBox(height: 9),
        _TouchProfileTile(
          profile: 0,
          title: 'OEM Control',
          rate: 'ROM-managed touch timing',
          detail: 'Default · No fixed-rate override',
          icon: Icons.auto_awesome_rounded,
          accent: Theme.of(context).colorScheme.primary,
          selected: selectedProfile == 0,
          enabled: enabled,
          onSelected: onSelected,
        ),
        const SizedBox(height: 10),
        Row(
          children: <Widget>[
            Expanded(
              child: _TouchProfileTile(
                profile: 1,
                title: '250 Hz',
                rate: '240 Hz native target',
                detail: 'Tester display ≈250',
                icon: Icons.sports_esports_rounded,
                accent: const Color(0xFFFFB84D),
                selected: selectedProfile == 1,
                enabled: enabled,
                onSelected: onSelected,
              ),
            ),
            const SizedBox(width: 10),
            Expanded(
              child: _TouchProfileTile(
                profile: 2,
                title: '500 Hz',
                rate: '480 Hz native target',
                detail: 'Tester display ≈500',
                icon: Icons.speed_rounded,
                accent: const Color(0xFFFF6B57),
                selected: selectedProfile == 2,
                enabled: enabled,
                onSelected: onSelected,
              ),
            ),
          ],
        ),
        const SizedBox(height: 10),
        _TouchProfileTile(
          profile: 3,
          title: '1000 Hz',
          rate: '1 ms Android event output',
          detail: 'Resampled from the native 480 Hz source',
          icon: Icons.whatshot_rounded,
          accent: const Color(0xFFE95CFF),
          selected: selectedProfile == 3,
          enabled: enabled,
          onSelected: onSelected,
        ),
      ],
    );
  }
}

class _TouchProfileTile extends StatelessWidget {
  const _TouchProfileTile({
    required this.profile,
    required this.title,
    required this.rate,
    required this.detail,
    required this.icon,
    required this.accent,
    required this.selected,
    required this.enabled,
    required this.onSelected,
  });

  final int profile;
  final String title;
  final String rate;
  final String detail;
  final IconData icon;
  final Color accent;
  final bool selected;
  final bool enabled;
  final bool Function(int) onSelected;

  @override
  Widget build(BuildContext context) {
    final bool dark = Theme.of(context).brightness == Brightness.dark;
    final ColorScheme colors = Theme.of(context).colorScheme;

    return Material(
      color: Colors.transparent,
      child: InkWell(
        onTap: enabled && !selected
            ? () {
                final bool accepted = onSelected(profile);
                if (accepted) {
                  DashHaptics.segment();
                } else {
                  DashHaptics.reject();
                }
              }
            : null,
        borderRadius: BorderRadius.circular(18),
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 220),
          padding: const EdgeInsets.all(13),
          constraints: const BoxConstraints(minHeight: 132),
          decoration: BoxDecoration(
            color: selected
                ? accent.withValues(alpha: dark ? 0.15 : 0.10)
                : (dark ? const Color(0xFF151A24) : const Color(0xFFF4F7FA)),
            borderRadius: BorderRadius.circular(18),
            border: Border.all(
              color: selected
                  ? accent.withValues(alpha: 0.88)
                  : colors.outline.withValues(alpha: 0.38),
              width: selected ? 1.6 : 1.0,
            ),
            boxShadow: selected
                ? <BoxShadow>[
                    BoxShadow(
                      color: accent.withValues(alpha: 0.10),
                      blurRadius: 16,
                      spreadRadius: -4,
                    ),
                  ]
                : const <BoxShadow>[],
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: <Widget>[
                  Container(
                    width: 34,
                    height: 34,
                    decoration: BoxDecoration(
                      color: accent.withValues(alpha: selected ? 0.20 : 0.10),
                      borderRadius: BorderRadius.circular(11),
                    ),
                    child: Icon(icon, size: 19, color: accent),
                  ),
                  AnimatedContainer(
                    duration: const Duration(milliseconds: 220),
                    width: 20,
                    height: 20,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      border: Border.all(
                        color: selected ? accent : colors.onSurfaceVariant,
                        width: selected ? 5.5 : 2,
                      ),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 11),
              Text(
                title,
                style: const TextStyle(
                  fontSize: 13.2,
                  fontWeight: FontWeight.w800,
                ),
              ),
              const SizedBox(height: 3),
              Text(
                rate,
                style: TextStyle(
                  fontSize: 11.2,
                  fontWeight: FontWeight.w700,
                  color: selected ? accent : colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 2),
              Text(
                detail,
                style: TextStyle(
                  fontSize: 10.4,
                  color: colors.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class DashNestedBackController {
  const DashNestedBackController._();

  static Object? _owner;
  static bool Function()? _handler;
  static bool Function()? _canPreview;
  static bool get canPreview => _canPreview?.call() ?? false;

  static void attach(
    Object owner,
    bool Function() handler, {
    bool Function()? canPreview,
  }) {
    _owner = owner;
    _handler = handler;
    _canPreview = canPreview;
  }

  static void detach(Object owner) {
    if (!identical(_owner, owner)) {
      return;
    }

    _owner = null;
    _handler = null;
    _canPreview = null;
  }

  static bool handleBack() {
    final bool Function()? handler = _handler;

    if (handler == null) {
      return false;
    }

    return handler();
  }
}

class DisplayStudioScreen extends StatefulWidget {
  const DisplayStudioScreen({required this.onBack, super.key});

  final VoidCallback onBack;

  @override
  State<DisplayStudioScreen> createState() => _DisplayStudioScreenState();
}

class _DisplayStudioScreenState extends State<DisplayStudioScreen> {
  bool _showColourModes = false;
  bool _colourTransitionForward = true;

  @override
  void initState() {
    super.initState();

    DashNestedBackController.attach(
      this,
      _consumeNestedBack,
      canPreview: () => _showColourModes,
    );

    DashBackend.instance.refresh();
  }

  @override
  void dispose() {
    DashNestedBackController.detach(this);
    super.dispose();
  }

  bool _consumeNestedBack() {
    if (!_showColourModes) {
      return false;
    }

    _closeColourModes();
    return true;
  }

  void _openColourModes() {
    if (_showColourModes) {
      return;
    }

    setState(() {
      _colourTransitionForward = true;
      _showColourModes = true;
    });
  }

  void _closeColourModes() {
    if (!_showColourModes) {
      return;
    }

    DashHaptics.back();

    setState(() {
      _colourTransitionForward = false;
      _showColourModes = false;
    });
  }

  Widget _buildColourModes(
    BuildContext context,
    DashBackendSnapshot snapshot,
    DashBackend backend,
    int gamut,
    List<int> expert,
    bool expertEnabled,
  ) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    final Color accent = colors.primary;
    final bool expertCalibrationEnabled =
        expertEnabled && snapshot.displayColor == 0;

    return DashScrollPage(
      children: <Widget>[
        DetailHeader(title: 'Colour modes', onBack: _closeColourModes),
        const SizedBox(height: 4),
        Text(
          'Adjust color temperature, color gamut, and RGB channels',
          style: TextStyle(fontSize: 13.5, color: colors.onSurfaceVariant),
        ),
        const SizedBox(height: 10),

        _ChoiceCard(
          title: 'Display colour',
          subtitle: 'ROM-managed by default · Optional colour override',
          icon: Icons.color_lens_rounded,
          accent: accent,
          selectedCode: snapshot.displayColor,
          options: const <_ChoiceOption>[
            _ChoiceOption(-1, 'OEM Control'),
            _ChoiceOption(0, 'Original PRO'),
            _ChoiceOption(1, 'Vivid'),
            _ChoiceOption(2, 'Saturated'),
          ],
          enabled: expertEnabled,
          onSelected: backend.setDisplayColor,
        ),
        const SizedBox(height: 9),

        _ChoiceCard(
          title: 'Colour temperature',
          subtitle: 'ROM-managed by default · Optional temperature override',
          icon: Icons.thermostat_rounded,
          accent: const Color(0xFFFFB84D),
          selectedCode: snapshot.displayTemp,
          options: const <_ChoiceOption>[
            _ChoiceOption(-1, 'OEM Control'),
            _ChoiceOption(1, 'Warm'),
            _ChoiceOption(2, 'Normal'),
            _ChoiceOption(3, 'Cold'),
          ],
          enabled: expertEnabled,
          onSelected: backend.setDisplayTemperature,
        ),
        const SizedBox(height: 9),
        const SurfaceCard(
          child: _InfoBlock(
            title: 'ROM ownership',
            text:
                'OEM Control stops Dash Essential from applying this setting at boot or wake. Saved overrides restore automatically. Returning to OEM does not guess your ROM’s colour profile: the current appearance can remain until your ROM reapplies its display settings.',
          ),
        ),
        const SizedBox(height: 9),

        _ChoiceCard(
          title: 'Expert gamut',
          subtitle: snapshot.displayColor == 0
              ? 'Original, Display P3 or sRGB'
              : 'Select Original PRO to customize color space',
          icon: Icons.tonality_rounded,
          accent: const Color(0xFF56D8C7),
          selectedCode: gamut,
          options: const <_ChoiceOption>[
            _ChoiceOption(1, 'Original'),
            _ChoiceOption(2, 'Display P3'),
            _ChoiceOption(3, 'sRGB'),
          ],
          enabled: expertCalibrationEnabled,
          onSelected: backend.setExpertGamut,
        ),
        const SizedBox(height: 9),

        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Row(
                children: <Widget>[
                  const Text(
                    'Live colour swatch',
                    style: TextStyle(fontSize: 14, fontWeight: FontWeight.w800),
                  ),
                  const Spacer(),
                  Builder(
                    builder: (BuildContext context) {
                      final int r = expert[0] >= 0
                          ? expert[0].clamp(0, 255)
                          : 255;
                      final int g = expert[1] >= 0
                          ? expert[1].clamp(0, 255)
                          : 255;
                      final int b = expert[2] >= 0
                          ? expert[2].clamp(0, 255)
                          : 255;
                      return Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 8,
                          vertical: 3,
                        ),
                        decoration: BoxDecoration(
                          color: Color.fromRGBO(r, g, b, 0.18),
                          borderRadius: BorderRadius.circular(99),
                          border: Border.all(
                            color: Color.fromRGBO(r, g, b, 0.6),
                          ),
                        ),
                        child: Text(
                          expert[0] >= 0
                              ? 'RGB($r, $g, $b)'
                              : 'DEFAULT (255, 255, 255)',
                          style: const TextStyle(
                            fontSize: 10,
                            fontWeight: FontWeight.w800,
                            fontFamily: 'monospace',
                          ),
                        ),
                      );
                    },
                  ),
                ],
              ),
              const SizedBox(height: 10),
              Builder(
                builder: (BuildContext context) {
                  final int r = expert[0] >= 0 ? expert[0].clamp(0, 255) : 255;
                  final int g = expert[1] >= 0 ? expert[1].clamp(0, 255) : 255;
                  final int b = expert[2] >= 0 ? expert[2].clamp(0, 255) : 255;
                  return AnimatedContainer(
                    duration: const Duration(milliseconds: 100),
                    height: 46,
                    decoration: BoxDecoration(
                      color: Color.fromRGBO(r, g, b, 1.0),
                      borderRadius: BorderRadius.circular(14),
                      border: Border.all(
                        color: Colors.white.withValues(alpha: 0.25),
                        width: 1.5,
                      ),
                      boxShadow: <BoxShadow>[
                        BoxShadow(
                          color: Color.fromRGBO(r, g, b, 0.4),
                          blurRadius: 16,
                          offset: const Offset(0, 4),
                        ),
                      ],
                    ),
                  );
                },
              ),
            ],
          ),
        ),
        const SizedBox(height: 9),

        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              const Text(
                'RGB channels',
                style: TextStyle(fontSize: 14.5, fontWeight: FontWeight.w800),
              ),
              const SizedBox(height: 2),
              Text(
                'Live expert channel calibration',
                style: TextStyle(
                  fontSize: 11.2,
                  color: colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 6),

              _ExpertSliderRow(
                title: 'R',
                value: expert[0],
                min: 0,
                max: 255,
                defaultValue: 255,
                activeColor: const Color(0xFFFF3B30),
                enabled: expertCalibrationEnabled,
                onChanged: (int value) => backend.setExpertChannel(1, value),
              ),
              const Divider(height: 8),

              _ExpertSliderRow(
                title: 'G',
                value: expert[1],
                min: 0,
                max: 255,
                defaultValue: 255,
                activeColor: const Color(0xFF34C759),
                enabled: expertCalibrationEnabled,
                onChanged: (int value) => backend.setExpertChannel(2, value),
              ),
              const Divider(height: 8),

              _ExpertSliderRow(
                title: 'B',
                value: expert[2],
                min: 0,
                max: 255,
                defaultValue: 255,
                activeColor: const Color(0xFF007AFF),
                enabled: expertCalibrationEnabled,
                onChanged: (int value) => backend.setExpertChannel(3, value),
              ),
            ],
          ),
        ),
        const SizedBox(height: 9),

        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              const Text(
                'HSV & tone',
                style: TextStyle(fontSize: 14.5, fontWeight: FontWeight.w800),
              ),
              const SizedBox(height: 2),
              Text(
                'Live colour and tone shaping',
                style: TextStyle(
                  fontSize: 11.2,
                  color: colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 6),

              _ExpertSliderRow(
                title: 'Hue',
                value: expert[3],
                min: 0,
                max: 255,
                defaultValue: 0,
                activeColor: const Color(0xFFFF9F0A),
                enabled: expertCalibrationEnabled,
                onChanged: (int value) => backend.setExpertChannel(4, value),
              ),
              const Divider(height: 8),

              _ExpertSliderRow(
                title: 'Saturation',
                value: expert[4],
                min: -40,
                max: 50,
                defaultValue: 0,
                activeColor: const Color(0xFFBF5AF2),
                enabled: expertCalibrationEnabled,
                onChanged: (int value) => backend.setExpertChannel(5, value),
              ),
              const Divider(height: 8),

              _ExpertSliderRow(
                title: 'Value',
                value: expert[5],
                min: -240,
                max: 255,
                defaultValue: 0,
                activeColor: const Color(0xFF64D2FF),
                enabled: expertCalibrationEnabled,
                onChanged: (int value) => backend.setExpertChannel(6, value),
              ),
              const Divider(height: 8),

              _ExpertSliderRow(
                title: 'Contrast',
                value: expert[6],
                min: 0,
                max: 100,
                defaultValue: 50,
                activeColor: const Color(0xFFFFD60A),
                enabled: expertCalibrationEnabled,
                onChanged: (int value) => backend.setExpertChannel(7, value),
              ),
              const Divider(height: 8),

              _ExpertSliderRow(
                title: 'Gamma',
                value: expert[7],
                min: 254,
                max: 270,
                defaultValue: 262,
                activeColor: const Color(0xFF30D158),
                enabled: expertCalibrationEnabled,
                onChanged: (int value) => backend.setExpertChannel(8, value),
              ),
              const SizedBox(height: 5),

              SizedBox(
                width: double.infinity,
                child: FilledButton.tonalIcon(
                  onPressed: expertCalibrationEnabled
                      ? () {
                          if (backend.resetExpertDisplay()) {
                            DashHaptics.confirm();
                          } else {
                            DashHaptics.reject();
                          }
                        }
                      : null,
                  icon: const Icon(Icons.restart_alt_rounded),
                  label: const Text('Restore expert defaults'),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _buildDisplayStudioRoot(
    BuildContext context,
    DashBackendSnapshot snapshot,
    DashBackend backend,
    bool expertEnabled,
  ) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    final Color accent = colors.primary;

    return DashScrollPage(
      children: <Widget>[
        DetailHeader(title: 'Display Studio', onBack: widget.onBack),
        const SizedBox(height: 4),
        Text(
          'Screen color calibration, HDR, and visual enhancements',
          style: TextStyle(fontSize: 13.5, color: colors.onSurfaceVariant),
        ),
        const SizedBox(height: 10),

        HeroCard(
          icon: Icons.palette_rounded,
          accent: accent,
          title: 'Display Engine',
          subtitle: snapshot.displayHal == 1
              ? snapshot.displayColor == -1 && snapshot.displayTemp == -1
                    ? 'OEM Control · Colour modes managed by your ROM'
                    : 'Saved colour overrides · Hardware engine ready'
              : 'Display calibration unavailable',
        ),
        const SizedBox(height: 12),

        const SectionLabel('Display controls'),
        const SizedBox(height: 8),

        FeatureCard(
          icon: Icons.color_lens_rounded,
          accent: accent,
          title: 'Colour modes',
          subtitle: 'Display color, temperature, gamut, RGB, and tone balance',
          onTap: _openColourModes,
        ),

        const SizedBox(height: 12),
        const SectionLabel('Display features'),
        const SizedBox(height: 8),

        _SwitchCard(
          icon: Icons.wb_sunny_rounded,
          accent: const Color(0xFFFFB84D),
          title: 'Sunlight mode',
          subtitle: 'Improves screen readability under bright outdoor light',
          value: snapshot.sunlight == 1,
          enabled: expertEnabled,
          stateKnown: snapshot.sunlight >= 0,
          unknownLabel: 'OEM',
          onChanged: backend.setSunlight,
        ),
        const SizedBox(height: 9),

        _SwitchCard(
          icon: Icons.brightness_6_rounded,
          accent: const Color(0xFF67C2FF),
          title: 'Silky brightness',
          subtitle: 'Smooth brightness dimming curve for low-light comfort',
          value: snapshot.silky == 1,
          enabled: expertEnabled,
          stateKnown: snapshot.silky >= 0,
          unknownLabel: 'OEM',
          onChanged: backend.setSilky,
        ),
        const SizedBox(height: 9),

        _SwitchCard(
          icon: Icons.movie_filter_rounded,
          accent: const Color(0xFFB087FF),
          title: 'Video enhancement',
          subtitle: 'Enhance contrast and detail in movies and video playback',
          value: snapshot.video == 1,
          enabled: expertEnabled,
          stateKnown: snapshot.video >= 0,
          unknownLabel: 'OEM',
          onChanged: backend.setVideoEnhancement,
        ),
        const SizedBox(height: 9),

        _SwitchCard(
          icon: Icons.hdr_on_rounded,
          accent: const Color(0xFF74E6C6),
          title: 'Dolby Vision / HDR',
          subtitle: 'Expand dynamic range and depth in HDR content',
          value: snapshot.dolby == 1,
          enabled: expertEnabled,
          stateKnown: snapshot.dolby >= 0,
          unknownLabel: 'OEM',
          onChanged: backend.setDolbyVision,
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    return _BackendSnapshotBuilder(
      builder: (DashBackendSnapshot snapshot) {
        final DashBackend backend = DashBackend.instance;

        final int gamut = backend.extendedValue(2);

        final List<int> expert = List<int>.generate(
          8,
          (int index) => backend.extendedValue(3 + index),
          growable: false,
        );

        final bool expertEnabled =
            snapshot.controlsAvailable &&
            snapshot.displayHal == 1 &&
            !snapshot.busy;

        final Widget currentPage = _showColourModes
            ? _buildColourModes(
                context,
                snapshot,
                backend,
                gamut,
                expert,
                expertEnabled,
              )
            : _buildDisplayStudioRoot(
                context,
                snapshot,
                backend,
                expertEnabled,
              );

        return AnimatedSwitcher(
          duration: MediaQuery.disableAnimationsOf(context)
              ? Duration.zero
              : DashInteractionSettings.motionDuration(320),
          reverseDuration: MediaQuery.disableAnimationsOf(context)
              ? Duration.zero
              : DashInteractionSettings.motionDuration(220),
          layoutBuilder: (Widget? currentChild, List<Widget> previousChildren) {
            return dashDetailLayout(
              currentChild,
              previousChildren,
              forward: _colourTransitionForward,
            );
          },
          transitionBuilder: (Widget child, Animation<double> animation) {
            return DashDetailTransition(
              animation: animation,
              previewThrough: true,
              forward: _colourTransitionForward,
              active:
                  child.key ==
                  ValueKey<String>(
                    _showColourModes
                        ? 'display-studio-colour-modes'
                        : 'display-studio-root',
                  ),
              child: child,
            );
          },
          child: KeyedSubtree(
            key: ValueKey<String>(
              _showColourModes
                  ? 'display-studio-colour-modes'
                  : 'display-studio-root',
            ),
            child: DashPredictivePlane(
              nested: true,
              destination: _showColourModes
                  ? _buildDisplayStudioRoot(
                      context,
                      snapshot,
                      backend,
                      expertEnabled,
                    )
                  : null,
              child: currentPage,
            ),
          ),
        );
      },
    );
  }
}

