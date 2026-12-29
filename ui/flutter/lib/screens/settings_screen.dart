part of '../main.dart';

class SettingsScreen extends StatefulWidget {
  const SettingsScreen({
    required this.config,
    required this.onThemePreferenceChanged,
    required this.onBackgroundStyleChanged,
    required this.onCustomBackgroundSelected,
    required this.onBlurChanged,
    required this.onBlurChangeEnd,
    required this.onHorizontalControlActive,
    required this.onResetAppearance,
    required this.onAccentChanged,
    required this.onCardRadiusChanged,
    required this.onCardStyleChanged,
    required this.onHeroGlowChanged,
    required this.onCoreVisualizerStyleChanged,
    required this.onFpsMeterChanged,
    required this.onFpsOverlayChanged,
    required this.onFpsOverlayScaleChanged,
    required this.onFpsOverlayOpacityChanged,
    required this.onFpsOverlayRadiusChanged,
    required this.onFpsOverlayPerGamePositionChanged,
    required this.onFpsOverlayAutoOnlyChanged,
    required this.onFpsOverlayAutoPackagesChanged,
    required this.onPickFpsOverlayApps,
    required this.onFpsRecordChanged,
    required this.onFpsAutoChanged,
    required this.onOpenFpsHistory,
    required this.onStatusNotificationChanged,
    required this.onImportAppearance,
    super.key,
  });

  final DashAppearanceConfig config;
  final ValueChanged<DashThemePreference> onThemePreferenceChanged;
  final ValueChanged<DashBackgroundStyle> onBackgroundStyleChanged;
  final ValueChanged<String> onCustomBackgroundSelected;
  final ValueChanged<double> onBlurChanged;
  final ValueChanged<double> onBlurChangeEnd;
  final ValueChanged<bool> onHorizontalControlActive;
  final VoidCallback onResetAppearance;
  final ValueChanged<int> onAccentChanged;
  final ValueChanged<double> onCardRadiusChanged;
  final ValueChanged<int> onCardStyleChanged;
  final ValueChanged<bool> onHeroGlowChanged;
  final ValueChanged<int> onCoreVisualizerStyleChanged;
  final ValueChanged<bool> onFpsMeterChanged;
  final ValueChanged<bool> onFpsOverlayChanged;
  final ValueChanged<double> onFpsOverlayScaleChanged;
  final ValueChanged<double> onFpsOverlayOpacityChanged;
  final ValueChanged<double> onFpsOverlayRadiusChanged;
  final ValueChanged<bool> onFpsOverlayPerGamePositionChanged;
  final ValueChanged<bool> onFpsOverlayAutoOnlyChanged;
  final ValueChanged<List<String>> onFpsOverlayAutoPackagesChanged;
  final VoidCallback onPickFpsOverlayApps;
  final ValueChanged<bool> onFpsRecordChanged;
  final ValueChanged<bool> onFpsAutoChanged;
  final VoidCallback onOpenFpsHistory;
  final ValueChanged<bool> onStatusNotificationChanged;

  /// An import replaces the whole appearance config at once.
  final ValueChanged<DashAppearanceConfig> onImportAppearance;

  @override
  State<SettingsScreen> createState() => _SettingsScreenState();
}

class _SettingsScreenState extends State<SettingsScreen> {
  bool _choosingPhoto = false;
  String? _photoMessage;
  bool _backupBusy = false;
  String? _backupMessage;

  /// Polls the backup state slot at the photo flow's cadence until the
  /// activity answers, or twenty seconds pass. `0` on timeout or unmount.
  Future<int> _pollBackupState(DashBackend backend) async {
    for (int i = 0; i < 100; i += 1) {
      await Future<void>.delayed(const Duration(milliseconds: 200));

      if (!mounted) {
        return 0;
      }

      final int state = backend.backupState();

      if (state != 0) {
        return state;
      }
    }

    return 0;
  }

  /// Exports every restorable setting: the daemon's durable hardware state
  /// merged with the UI blocks, written to Downloads through the activity,
  /// then offered for sharing.
  Future<void> _exportBackup() async {
    if (_backupBusy) {
      return;
    }

    setState(() {
      _backupBusy = true;
      _backupMessage = null;
    });

    final DashBackend backend = DashBackend.instance;

    try {
      final Map<String, dynamic> hardware = await backend.saveBundle();
      final Map<String, dynamic> bundle = buildBackupBundle(
        hardware: hardware,
        appearance: widget.config.toJson(),
        interaction: DashInteractionSettings.toJson(),
        version: dashVersionName,
      );

      backend.backupReset();

      if (!backend.backupExport(
        Uint8List.fromList(utf8.encode(jsonEncode(bundle))),
      )) {
        setState(() {
          _backupMessage = 'The backup could not be written to Downloads.';
        });

        return;
      }

      final int state = await _pollBackupState(backend);

      if (!mounted) {
        return;
      }

      if (state != 1) {
        setState(() {
          _backupMessage = 'The export did not finish. Try again.';
        });

        return;
      }

      final Uint8List? payload = backend.backupPayload();
      final String uri =
          payload == null || payload.isEmpty ? '' : utf8.decode(payload);

      if (!mounted) {
        return;
      }

      _showBackupSheet(
        DashBackupResult(
          title: 'Backup saved',
          lines: <String>[
            'The backup is in Downloads. Share it to carry your settings to '
            'another phone, or keep it somewhere safe.',
            'Everything restorable is included: hardware state, per-app '
            'profiles, conditionals, appearance, and motion.',
          ],
          shareUri: uri.isEmpty ? null : uri,
        ),
      );
    } catch (_) {
      if (!mounted) {
        return;
      }

      setState(() {
        _backupMessage = 'The export failed. The daemon did not answer.';
      });
    } finally {
      if (mounted) {
        setState(() {
          _backupBusy = false;
        });
      }
    }
  }

  /// Imports a backup: the local gate runs first, then the custom background
  /// is normalized to what this device still has, then the daemon replaces
  /// its half and the UI replaces its own.
  Future<void> _importBackup() async {
    if (_backupBusy) {
      return;
    }

    setState(() {
      _backupBusy = true;
      _backupMessage = null;
    });

    final DashBackend backend = DashBackend.instance;

    try {
      backend.backupReset();

      if (!backend.backupImport()) {
        setState(() {
          _backupMessage = 'The file picker could not open.';
        });

        return;
      }

      final int state = await _pollBackupState(backend);

      if (!mounted) {
        return;
      }

      // 5 is the activity's cancellation, not a failure to report as one.
      if (state == 5) {
        setState(() {
          _backupMessage = 'Import cancelled.';
        });

        return;
      }

      if (state != 3) {
        setState(() {
          _backupMessage = 'The backup file could not be read.';
        });

        return;
      }

      final Uint8List? payload = backend.backupPayload();

      if (payload == null || payload.isEmpty) {
        setState(() {
          _backupMessage = 'The backup file is empty.';
        });

        return;
      }

      final ({String? error, DashImportRequest? request}) parsed =
          parseDashImport(utf8.decode(payload));

      if (parsed.error != null || parsed.request == null) {
        setState(() {
          _backupMessage = parsed.error ?? 'The backup file is not valid.';
        });

        return;
      }

      final DashImportRequest request = parsed.request!;
      final Map<String, dynamic> ui = request.ui;
      final Map<String, dynamic> appearance =
          ui['appearance'] is Map<String, dynamic>
          ? Map<String, dynamic>.from(ui['appearance'] as Map<String, dynamic>)
          : <String, dynamic>{};

      // The background may exist on the exporting phone and not here. A path
      // that cannot be confirmed is pruned, not kept dangling.
      final String rawPath = appearance['customPath'] as String? ?? '';
      final String normalized = normalizeCustomPath(
        rawPath,
        contentExists: backend.backupPathExists,
      );
      final bool pruned = normalized.isEmpty && rawPath.isNotEmpty;

      final Map<String, dynamic> reply =
          await backend.importApply(jsonEncode(request.hardware));

      // The daemon half is applied; only now does the UI replace its own
      // half, because a failed import must not leave a new appearance on top
      // of hardware that never arrived.
      if (appearance.isNotEmpty) {
        appearance['customPath'] = normalized;
        widget.onImportAppearance(DashAppearanceConfig.fromJson(appearance));
      }

      final Object? interaction = ui['interaction'];

      if (interaction is Map<String, dynamic>) {
        await DashInteractionSettings.replace(
          motionSpeed:
              (interaction['motionSpeed'] as num?)?.toDouble() ?? 1.00,
          haptics: interaction['hapticsEnabled'] as bool? ?? true,
        );
      }

      if (!mounted) {
        return;
      }

      _showBackupSheet(
        DashBackupResult(
          title: 'Import finished',
          lines: <String>[
            backupDomainLine(
              'Hardware state',
              reply['state'] is Map<String, dynamic>
                  ? reply['state'] as Map<String, dynamic>
                  : <String, dynamic>{'ok': false},
            ),
            backupDomainLine(
              'Per-app profiles',
              reply['profiles'] is Map<String, dynamic>
                  ? reply['profiles'] as Map<String, dynamic>
                  : <String, dynamic>{'ok': false},
            ),
            backupDomainLine(
              'Conditionals',
              reply['conditionals'] is Map<String, dynamic>
                  ? reply['conditionals'] as Map<String, dynamic>
                  : <String, dynamic>{'ok': false},
            ),
            backupDomainLine(
              'Dexopt schedule',
              reply['dexopt'] is Map<String, dynamic>
                  ? reply['dexopt'] as Map<String, dynamic>
                  : <String, dynamic>{'ok': false},
            ),
            if (pruned)
              'The custom background was not found on this phone '
              'and was reset.',
            if (appearance.isNotEmpty)
              'Appearance and motion settings applied.',
          ],
        ),
      );
    } catch (error) {
      if (!mounted) {
        return;
      }

      setState(() {
        _backupMessage =
            'Import failed: '
            '${error is StateError ? error.message : '$error'}';
      });
    } finally {
      if (mounted) {
        setState(() {
          _backupBusy = false;
        });
      }
    }
  }

  void _showBackupSheet(DashBackupResult result) {
    showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      builder: (BuildContext context) {
        final ColorScheme colors = Theme.of(context).colorScheme;

        return SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(22, 8, 22, 22),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Text(
                  result.title,
                  style: const TextStyle(
                    fontSize: 17,
                    fontWeight: FontWeight.w800,
                  ),
                ),
                const SizedBox(height: 14),
                for (final String line in result.lines) ...<Widget>[
                  Text(
                    line,
                    style: TextStyle(
                      fontSize: 12.5,
                      height: 1.4,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(height: 8),
                ],
                if (result.shareUri != null) ...<Widget>[
                  const SizedBox(height: 4),
                  SizedBox(
                    width: double.infinity,
                    child: FilledButton.icon(
                      onPressed: () {
                        DashBackend.instance.backupShare(result.shareUri!);
                      },
                      icon: const Icon(Icons.ios_share_rounded),
                      label: const Text('Share backup'),
                    ),
                  ),
                ],
              ],
            ),
          ),
        );
      },
    );
  }

  Future<int> _ensurePhotoPermission() async {
    final DashBackend backend = DashBackend.instance;

    int state = backend.photoPermissionState();

    if (state > 0) {
      return state;
    }

    if (!backend.requestPhotoPermission()) {
      return 0;
    }

    for (int i = 0; i < 100; i += 1) {
      await Future<void>.delayed(const Duration(milliseconds: 200));

      if (!mounted) {
        return 0;
      }

      state = backend.photoPermissionState();

      if (state > 0) {
        return state;
      }
    }

    return 0;
  }

  String _privateBackgroundPath(String selected) {
    final String lower = selected.toLowerCase();

    String extension = '.jpg';

    if (lower.endsWith('.png')) {
      extension = '.png';
    } else if (lower.endsWith('.webp')) {
      extension = '.webp';
    }

    final int nonce = DateTime.now().microsecondsSinceEpoch;

    return '${Directory.systemTemp.parent.path}'
        '/files/dash-custom-background-'
        '$nonce$extension';
  }

  Future<void> _choosePhoto() async {
    if (_choosingPhoto) {
      return;
    }

    setState(() {
      _choosingPhoto = true;
      _photoMessage = null;
    });

    final int permissionState = await _ensurePhotoPermission();

    if (!mounted) {
      return;
    }

    if (permissionState <= 0) {
      setState(() {
        _choosingPhoto = false;
        _photoMessage =
            'Photo access was not granted. '
            'Dash Essential keeps working '
            'normally without it.';
      });

      return;
    }

    final String? selected = await showModalBottomSheet<String>(
      context: context,
      isScrollControlled: true,
      useSafeArea: false,
      backgroundColor: Colors.transparent,
      barrierColor: Colors.black.withValues(alpha: 0.38),
      builder: (BuildContext context) {
        return FractionallySizedBox(
          heightFactor: 0.91,
          child: _DashGalleryBrowser(permissionState: permissionState),
        );
      },
    );

    if (!mounted) {
      return;
    }

    if (selected == null) {
      setState(() {
        _choosingPhoto = false;
      });

      return;
    }

    try {
      final String destination = _privateBackgroundPath(selected);

      final File target = File(destination);

      await target.parent.create(recursive: true);

      await File(selected).copy(target.path);

      // Decode the new unique FileImage first so the shell swaps to an
      // already-ready provider. No restart and no stale same-path cache.
      await precacheImage(FileImage(target), context);

      if (!mounted) {
        return;
      }

      widget.onCustomBackgroundSelected(target.path);

      setState(() {
        _choosingPhoto = false;
        _photoMessage = 'Custom background applied';
      });
    } catch (_) {
      if (!mounted) {
        return;
      }

      setState(() {
        _choosingPhoto = false;
        _photoMessage =
            'That image could not be '
            'applied.';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    final DashAppearanceConfig config = widget.config;

    return DashScrollPage(
      children: <Widget>[
        const DashHeader(
          title: 'Settings',
          subtitle: 'Service controls, theme, and customization',
          large: false,
        ),
        const SizedBox(height: 10),

        // 1. LIVE PREVIEW CARD
        _ServiceSettingsCard(onResetAppearance: widget.onResetAppearance),
        const SizedBox(height: 20),
        const SectionLabel('Live preview'),
        const SizedBox(height: 8),
        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Container(
                    width: 8,
                    height: 8,
                    decoration: BoxDecoration(
                      color: config.activeAccent,
                      shape: BoxShape.circle,
                      boxShadow: <BoxShadow>[
                        BoxShadow(
                          color: config.activeAccent.withValues(alpha: 0.8),
                          blurRadius: 8,
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: 7),
                  Expanded(
                    child: Text(
                      'ACTIVE STYLE PREVIEW',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 10,
                        fontWeight: FontWeight.w800,
                        letterSpacing: 1.1,
                        color: config.activeAccent,
                      ),
                    ),
                  ),
                  const SizedBox(width: 7),
                  Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 8,
                      vertical: 3,
                    ),
                    decoration: BoxDecoration(
                      color: config.activeAccent.withValues(alpha: 0.12),
                      borderRadius: BorderRadius.circular(99),
                      border: Border.all(
                        color: config.activeAccent.withValues(alpha: 0.28),
                      ),
                    ),
                    child: Text(
                      '${config.cardRadius.toInt()}px radius',
                      style: TextStyle(
                        fontSize: 10,
                        fontWeight: FontWeight.w800,
                        color: config.activeAccent,
                      ),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 10),
              Row(
                children: <Widget>[
                  IconTile(
                    icon: Icons.palette_rounded,
                    accent: config.activeAccent,
                    size: 44,
                  ),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        const Text(
                          'Dash Essential Custom Surface',
                          style: TextStyle(
                            fontSize: 15,
                            fontWeight: FontWeight.w800,
                          ),
                        ),
                        const SizedBox(height: 2),
                        Text(
                          '${DashAppearanceConfig.accentNames[config.accentIndex]} accent · ${switch (config.cardStyle) {
                            1 => 'Frosted Glass',
                            2 => 'Neon Ambient Edge',
                            3 => 'Minimal Slate',
                            _ => 'AMOLED Deep',
                          }}',
                          style: TextStyle(
                            fontSize: 11.5,
                            color: colors.onSurfaceVariant,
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
        const SizedBox(height: 14),

        // 2. ACCENT COLOR STUDIO
        const SectionLabel('Accent color'),
        const SizedBox(height: 8),
        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              const Text(
                'Signature color palette',
                style: TextStyle(fontSize: 14.5, fontWeight: FontWeight.w700),
              ),
              const SizedBox(height: 4),
              Text(
                'Changes primary highlights, toggles, badges, and card accents.',
                style: TextStyle(
                  fontSize: 11.5,
                  color: colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 12),
              Wrap(
                spacing: 9,
                runSpacing: 9,
                children: <Widget>[
                  for (
                    int i = 0;
                    i < DashAppearanceConfig.accents.length;
                    i++
                  ) ...<Widget>[
                    PressScale(
                      onTap: () {
                        widget.onAccentChanged(i);
                        DashHaptics.tap();
                      },
                      child: Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 10,
                          vertical: 7,
                        ),
                        decoration: BoxDecoration(
                          color: config.accentIndex == i
                              ? DashAppearanceConfig.accents[i].withValues(
                                  alpha: 0.16,
                                )
                              : colors.surfaceContainer.withValues(alpha: 0.8),
                          borderRadius: BorderRadius.circular(14),
                          border: Border.all(
                            color: config.accentIndex == i
                                ? DashAppearanceConfig.accents[i]
                                : colors.outline.withValues(alpha: 0.22),
                            width: config.accentIndex == i ? 1.5 : 1.0,
                          ),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            Container(
                              width: 12,
                              height: 12,
                              decoration: BoxDecoration(
                                color: DashAppearanceConfig.accents[i],
                                shape: BoxShape.circle,
                                boxShadow: config.accentIndex == i
                                    ? <BoxShadow>[
                                        BoxShadow(
                                          color: DashAppearanceConfig.accents[i]
                                              .withValues(alpha: 0.6),
                                          blurRadius: 6,
                                        ),
                                      ]
                                    : null,
                              ),
                            ),
                            const SizedBox(width: 6),
                            Text(
                              DashAppearanceConfig.accentNames[i],
                              style: TextStyle(
                                fontSize: 11.5,
                                fontWeight: config.accentIndex == i
                                    ? FontWeight.w800
                                    : FontWeight.w600,
                                color: config.accentIndex == i
                                    ? colors.onSurface
                                    : colors.onSurfaceVariant,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ],
                ],
              ),
            ],
          ),
        ),
        const SizedBox(height: 14),

        // 3. CARD & SURFACE ELEMENTS
        const SectionLabel('Card & surface elements'),
        const SizedBox(height: 8),
        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              const Text(
                'Corner curvature',
                style: TextStyle(fontSize: 14.5, fontWeight: FontWeight.w700),
              ),
              const SizedBox(height: 4),
              Text(
                'Adjust how rounded UI cards, tiles, and panels appear.',
                style: TextStyle(
                  fontSize: 11.5,
                  color: colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 10),
              Wrap(
                spacing: 7,
                runSpacing: 7,
                children: <Widget>[
                  _DashAppearanceChoice(
                    label: 'Sharp (10px)',
                    icon: Icons.square_outlined,
                    selected: (config.cardRadius - 10.0).abs() < 1.0,
                    onTap: () {
                      widget.onCardRadiusChanged(10.0);
                      DashHaptics.tap();
                    },
                  ),
                  _DashAppearanceChoice(
                    label: 'Classic (16px)',
                    icon: Icons.rounded_corner_rounded,
                    selected: (config.cardRadius - 16.0).abs() < 1.0,
                    onTap: () {
                      widget.onCardRadiusChanged(16.0);
                      DashHaptics.tap();
                    },
                  ),
                  _DashAppearanceChoice(
                    label: 'Squircle (22px)',
                    icon: Icons.crop_square_rounded,
                    selected: (config.cardRadius - 22.0).abs() < 1.0,
                    onTap: () {
                      widget.onCardRadiusChanged(22.0);
                      DashHaptics.tap();
                    },
                  ),
                  _DashAppearanceChoice(
                    label: 'Pill (28px)',
                    icon: Icons.circle_outlined,
                    selected: (config.cardRadius - 28.0).abs() < 1.0,
                    onTap: () {
                      widget.onCardRadiusChanged(28.0);
                      DashHaptics.tap();
                    },
                  ),
                ],
              ),
              const Divider(height: 22),
              const Text(
                'Surface visual style',
                style: TextStyle(fontSize: 14.5, fontWeight: FontWeight.w700),
              ),
              const SizedBox(height: 4),
              Text(
                'Select the material finish for cards across all screens.',
                style: TextStyle(
                  fontSize: 11.5,
                  color: colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 10),
              Wrap(
                spacing: 7,
                runSpacing: 7,
                children: <Widget>[
                  _DashAppearanceChoice(
                    label: 'AMOLED Deep',
                    icon: Icons.dark_mode_outlined,
                    selected: config.cardStyle == 0,
                    onTap: () {
                      widget.onCardStyleChanged(0);
                      DashHaptics.tap();
                    },
                  ),
                  _DashAppearanceChoice(
                    label: 'Frosted Glass',
                    icon: Icons.blur_on_rounded,
                    selected: config.cardStyle == 1,
                    onTap: () {
                      widget.onCardStyleChanged(1);
                      DashHaptics.tap();
                    },
                  ),
                  _DashAppearanceChoice(
                    label: 'Neon Edge',
                    icon: Icons.auto_awesome_outlined,
                    selected: config.cardStyle == 2,
                    onTap: () {
                      widget.onCardStyleChanged(2);
                      DashHaptics.tap();
                    },
                  ),
                  _DashAppearanceChoice(
                    label: 'Minimal Slate',
                    icon: Icons.layers_outlined,
                    selected: config.cardStyle == 3,
                    onTap: () {
                      widget.onCardStyleChanged(3);
                      DashHaptics.tap();
                    },
                  ),
                ],
              ),
            ],
          ),
        ),
        const SizedBox(height: 14),

        // 4. VISUAL ELEMENTS & DASHBOARD
        const SectionLabel('Visual elements'),
        const SizedBox(height: 8),
        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Row(
                children: <Widget>[
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        const Text(
                          'Device pulse ambient halo',
                          style: TextStyle(
                            fontSize: 14,
                            fontWeight: FontWeight.w700,
                          ),
                        ),
                        const SizedBox(height: 2),
                        Text(
                          'Display a glowing ambient halo behind the Home dashboard.',
                          style: TextStyle(
                            fontSize: 11.2,
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                  Switch.adaptive(
                    value: config.heroGlow,
                    onChanged: (bool enabled) {
                      widget.onHeroGlowChanged(enabled);
                      DashHaptics.tap();
                    },
                  ),
                ],
              ),
              const Divider(height: 20),
              const Text(
                'CPU core visualizer style',
                style: TextStyle(fontSize: 14, fontWeight: FontWeight.w700),
              ),
              const SizedBox(height: 4),
              Text(
                'Choose how processor cores are displayed on the Home hero.',
                style: TextStyle(
                  fontSize: 11.2,
                  color: colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 10),
              Wrap(
                spacing: 7,
                runSpacing: 7,
                children: <Widget>[
                  _DashAppearanceChoice(
                    label: 'Capsules',
                    icon: Icons.view_column_rounded,
                    selected: config.coreVisualizerStyle == 0,
                    onTap: () {
                      widget.onCoreVisualizerStyleChanged(0);
                      DashHaptics.tap();
                    },
                  ),
                  _DashAppearanceChoice(
                    label: 'Neon Dots',
                    icon: Icons.radio_button_checked_rounded,
                    selected: config.coreVisualizerStyle == 1,
                    onTap: () {
                      widget.onCoreVisualizerStyleChanged(1);
                      DashHaptics.tap();
                    },
                  ),
                  _DashAppearanceChoice(
                    label: 'Energy Bar',
                    icon: Icons.horizontal_distribute_rounded,
                    selected: config.coreVisualizerStyle == 2,
                    onTap: () {
                      widget.onCoreVisualizerStyleChanged(2);
                      DashHaptics.tap();
                    },
                  ),
                ],
              ),
              const Divider(height: 20),
              Row(
                children: <Widget>[
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        const Text(
                          'FPS meter',
                          style: TextStyle(
                            fontSize: 14,
                            fontWeight: FontWeight.w700,
                          ),
                        ),
                        const SizedBox(height: 2),
                        Text(
                          'Show this app\u2019s own render pace. It stops when '
                          'Dash stops drawing, so it cannot see a game.',
                          style: TextStyle(
                            fontSize: 11.2,
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                  Switch.adaptive(
                    value: config.fpsMeter,
                    onChanged: (bool enabled) {
                      widget.onFpsMeterChanged(enabled);
                      DashHaptics.tap();
                    },
                  ),
                ],
              ),
              const Divider(height: 20),
              Row(
                children: <Widget>[
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        const Text(
                          'FPS overlay',
                          style: TextStyle(
                            fontSize: 14,
                            fontWeight: FontWeight.w700,
                          ),
                        ),
                        const SizedBox(height: 2),
                        Text(
                          'Keep the foreground app\u2019s frame rate on screen '
                          'over games. Needs the display-over-other-apps '
                          'permission.',
                          style: TextStyle(
                            fontSize: 11.2,
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                  Switch.adaptive(
                    value: config.fpsOverlay,
                    onChanged: (bool enabled) {
                      widget.onFpsOverlayChanged(enabled);
                      DashHaptics.tap();
                    },
                  ),
                ],
              ),
              const Divider(height: 20),
              _OverlaySliderRow(
                label: 'Overlay size',
                value: config.fpsOverlayScale,
                min: 0.5,
                max: 2.0,
                divisions: 15,
                valueText: '${(config.fpsOverlayScale * 100).round()}%',
                onChanged: widget.onFpsOverlayScaleChanged,
              ),
              _OverlaySliderRow(
                label: 'Overlay opacity',
                value: config.fpsOverlayOpacity,
                min: 0.2,
                max: 1.0,
                divisions: 16,
                valueText: '${(config.fpsOverlayOpacity * 100).round()}%',
                onChanged: widget.onFpsOverlayOpacityChanged,
              ),
              _OverlaySliderRow(
                label: 'Corner radius',
                value: config.fpsOverlayRadius,
                min: 0.0,
                max: 32.0,
                divisions: 16,
                valueText: '${config.fpsOverlayRadius.round()} dp',
                onChanged: widget.onFpsOverlayRadiusChanged,
              ),
              SwitchListTile.adaptive(
                contentPadding: EdgeInsets.zero,
                title: const Text('Remember position per game'),
                subtitle: const Text(
                  'Use separate overlay positions for games.',
                ),
                value: config.fpsOverlayPerGamePosition,
                onChanged: widget.onFpsOverlayPerGamePositionChanged,
              ),
              SwitchListTile.adaptive(
                contentPadding: EdgeInsets.zero,
                title: const Text('Only selected apps'),
                subtitle: const Text(
                  'Show the overlay only while one of these apps is in front.',
                ),
                value: config.fpsOverlayAutoOnly,
                onChanged: config.fpsOverlay
                    ? (bool enabled) {
                        widget.onFpsOverlayAutoOnlyChanged(enabled);
                        DashHaptics.tap();
                      }
                    : null,
              ),
              ListTile(
                contentPadding: EdgeInsets.zero,
                enabled: config.fpsOverlay && config.fpsOverlayAutoOnly,
                title: const Text('Overlay apps'),
                subtitle: Text(
                  config.fpsOverlayAutoPackages.isEmpty
                      ? 'No apps selected'
                      : '${config.fpsOverlayAutoPackages.length} selected',
                ),
                trailing: const Icon(Icons.chevron_right_rounded, size: 20),
                onTap: config.fpsOverlay && config.fpsOverlayAutoOnly
                    ? widget.onPickFpsOverlayApps
                    : null,
              ),
              if (config.fpsOverlay &&
                  config.fpsOverlayAutoOnly &&
                  config.fpsOverlayAutoPackages.isEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 2),
                  child: Text(
                    'The overlay stays hidden until at least one app is '
                    'selected.',
                    style: TextStyle(
                      fontSize: 11.2,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                ),
              const Divider(height: 20),
              SwitchListTile.adaptive(
                contentPadding: EdgeInsets.zero,
                title: const Text('Record FPS sessions'),
                subtitle: const Text(
                  'Sample the foreground frame rate until you turn this off, '
                  'then keep the session in FPS history.',
                ),
                value: config.fpsRecord,
                onChanged: (bool enabled) {
                  widget.onFpsRecordChanged(enabled);
                  DashHaptics.tap();
                },
              ),
              SwitchListTile.adaptive(
                contentPadding: EdgeInsets.zero,
                title: const Text('Auto-record games'),
                subtitle: const Text(
                  'Start a session when a game comes to the foreground and '
                  'save it when the app leaves.',
                ),
                value: config.fpsAuto,
                onChanged: (bool enabled) {
                  widget.onFpsAutoChanged(enabled);
                  DashHaptics.tap();
                },
              ),
              SwitchListTile.adaptive(
                contentPadding: EdgeInsets.zero,
                title: const Text('Status notification'),
                subtitle: const Text(
                  'Screen on and off time, deep sleep share and battery '
                  'drain in a persistent notification. Tap it to open FPS '
                  'recording.',
                ),
                value: config.statusNotification,
                onChanged: (bool enabled) {
                  widget.onStatusNotificationChanged(enabled);
                  DashHaptics.tap();
                },
              ),
              ListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('FPS history'),
                subtitle: const Text(
                  'Per-game sessions with averages, 1% lows and a graph.',
                ),
                trailing: const Icon(Icons.chevron_right_rounded, size: 20),
                onTap: widget.onOpenFpsHistory,
              ),
            ],
          ),
        ),
        const SizedBox(height: 14),

        // 5. THEME MODE
        const SectionLabel('Theme'),
        const SizedBox(height: 9),
        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              const Text(
                'App theme',
                style: TextStyle(fontSize: 14.5, fontWeight: FontWeight.w700),
              ),
              const SizedBox(height: 4),
              Text(
                'Use Android automatically or force Dash Essential to Light or pure AMOLED Black.',
                style: TextStyle(
                  fontSize: 11.5,
                  color: colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 12),
              Wrap(
                spacing: 7,
                runSpacing: 7,
                children: <Widget>[
                  _DashAppearanceChoice(
                    label: 'System',
                    icon: Icons.brightness_auto_rounded,
                    selected:
                        config.themePreference == DashThemePreference.system,
                    onTap: () => widget.onThemePreferenceChanged(
                      DashThemePreference.system,
                    ),
                  ),
                  _DashAppearanceChoice(
                    label: 'Light',
                    icon: Icons.light_mode_rounded,
                    selected:
                        config.themePreference == DashThemePreference.light,
                    onTap: () => widget.onThemePreferenceChanged(
                      DashThemePreference.light,
                    ),
                  ),
                  _DashAppearanceChoice(
                    label: 'AMOLED',
                    icon: Icons.dark_mode_rounded,
                    selected:
                        config.themePreference == DashThemePreference.dark,
                    onTap: () => widget.onThemePreferenceChanged(
                      DashThemePreference.dark,
                    ),
                  ),
                ],
              ),
            ],
          ),
        ),
        const SizedBox(height: 13),

        // 6. INTERACTION & MOTION
        const SectionLabel('Interaction'),
        const SizedBox(height: 9),
        ValueListenableBuilder<int>(
          valueListenable: DashInteractionSettings.revision,
          builder: (BuildContext context, int revision, Widget? child) {
            final ColorScheme colors = Theme.of(context).colorScheme;

            return SurfaceCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Row(
                    children: <Widget>[
                      Container(
                        width: 38,
                        height: 38,
                        decoration: BoxDecoration(
                          color: colors.primary.withValues(alpha: 0.12),
                          borderRadius: BorderRadius.circular(13),
                        ),
                        child: Icon(
                          Icons.motion_photos_on_rounded,
                          color: colors.primary,
                          size: 21,
                        ),
                      ),
                      const SizedBox(width: 11),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: <Widget>[
                            const Text(
                              'Motion feel',
                              style: TextStyle(
                                fontSize: 14.5,
                                fontWeight: FontWeight.w700,
                              ),
                            ),
                            const SizedBox(height: 2),
                            Text(
                              DashInteractionSettings.motionLabel,
                              style: TextStyle(
                                fontSize: 11.5,
                                fontWeight: FontWeight.w700,
                                color: colors.primary,
                              ),
                            ),
                          ],
                        ),
                      ),
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 10,
                          vertical: 6,
                        ),
                        decoration: BoxDecoration(
                          color: colors.primary.withValues(alpha: 0.10),
                          borderRadius: BorderRadius.circular(999),
                        ),
                        child: Text(
                          '${DashInteractionSettings.motionSpeed.toStringAsFixed(2)}×',
                          style: TextStyle(
                            fontSize: 12,
                            fontWeight: FontWeight.w800,
                            color: colors.primary,
                          ),
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 9),
                  Text(
                    'One control now tunes navigation pace, easing, press depth, fades, and page movement across the whole app.',
                    style: TextStyle(
                      fontSize: 11.5,
                      height: 1.35,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(height: 11),
                  Container(
                    height: 42,
                    padding: const EdgeInsets.symmetric(horizontal: 7),
                    decoration: BoxDecoration(
                      color: colors.surfaceContainerHighest.withValues(
                        alpha: 0.45,
                      ),
                      borderRadius: BorderRadius.circular(14),
                      border: Border.all(
                        color: colors.outline.withValues(alpha: 0.28),
                      ),
                    ),
                    child: AnimatedAlign(
                      duration: DashInteractionSettings.motionDuration(300),
                      curve: DashInteractionSettings.transitionCurve,
                      alignment: Alignment(
                        -1.0 + DashInteractionSettings.motionProgress * 2.0,
                        0,
                      ),
                      child: Container(
                        width: 28,
                        height: 28,
                        decoration: BoxDecoration(
                          color: colors.primary,
                          borderRadius: BorderRadius.circular(10),
                          boxShadow: <BoxShadow>[
                            BoxShadow(
                              color: colors.primary.withValues(alpha: 0.28),
                              blurRadius: 12,
                              spreadRadius: -2,
                            ),
                          ],
                        ),
                        child: Icon(
                          Icons.arrow_forward_rounded,
                          size: 17,
                          color: colors.onPrimary,
                        ),
                      ),
                    ),
                  ),
                  Slider(
                    min: 0.75,
                    max: 1.35,
                    divisions: 24,
                    value: DashInteractionSettings.motionSpeed,
                    onChangeStart: (_) {
                      widget.onHorizontalControlActive(true);
                      DashHaptics.segment();
                    },
                    onChanged: (double value) {
                      setState(() {
                        DashInteractionSettings.previewMotionSpeed(value);
                      });
                      DashHaptics.frequentSegment();
                    },
                    onChangeEnd: (double value) {
                      DashInteractionSettings.commitMotionSpeed(value);
                      widget.onHorizontalControlActive(false);
                      DashHaptics.confirm();
                    },
                  ),
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 4),
                    child: Row(
                      mainAxisAlignment: MainAxisAlignment.spaceBetween,
                      children: <Widget>[
                        Text(
                          'Relaxed',
                          style: TextStyle(
                            fontSize: 10.5,
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                        Text(
                          'Balanced',
                          style: TextStyle(
                            fontSize: 10.5,
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                        Text(
                          'Direct',
                          style: TextStyle(
                            fontSize: 10.5,
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                  Align(
                    alignment: Alignment.centerRight,
                    child: TextButton.icon(
                      onPressed: () {
                        setState(() {
                          DashInteractionSettings.resetMotion();
                        });
                        DashHaptics.confirm();
                      },
                      icon: const Icon(Icons.restart_alt_rounded, size: 17),
                      label: const Text('Reset to balanced'),
                    ),
                  ),
                  const SizedBox(height: 2),
                  const Divider(height: 18),
                  Row(
                    children: <Widget>[
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: <Widget>[
                            const Text(
                              'Haptic feedback',
                              style: TextStyle(
                                fontSize: 14,
                                fontWeight: FontWeight.w700,
                              ),
                            ),
                            const SizedBox(height: 2),
                            Text(
                              'Android semantic feedback for taps, toggles, choices and sliders.',
                              style: TextStyle(
                                fontSize: 11.2,
                                color: colors.onSurfaceVariant,
                              ),
                            ),
                          ],
                        ),
                      ),
                      Switch.adaptive(
                        value: DashInteractionSettings.hapticsEnabled,
                        onChanged: (bool enabled) {
                          if (!enabled) {
                            DashHaptics.toggle(false);
                          }

                          DashInteractionSettings.setHaptics(enabled);

                          if (enabled) {
                            DashHaptics.confirm();
                          }
                        },
                      ),
                    ],
                  ),
                ],
              ),
            );
          },
        ),
        const SizedBox(height: 13),

        // 7. APP BACKGROUND
        const SectionLabel('App background'),
        const SizedBox(height: 9),
        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              const Text(
                'Background style',
                style: TextStyle(fontSize: 14.5, fontWeight: FontWeight.w700),
              ),
              const SizedBox(height: 4),
              Text(
                'Midnight and Aurora now stay behind the controls instead of competing with them.',
                style: TextStyle(
                  fontSize: 11.5,
                  color: colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 12),
              Wrap(
                spacing: 7,
                runSpacing: 7,
                children: <Widget>[
                  _DashAppearanceChoice(
                    label: 'System',
                    icon: Icons.phone_android_rounded,
                    selected:
                        config.backgroundStyle == DashBackgroundStyle.system,
                    onTap: () => widget.onBackgroundStyleChanged(
                      DashBackgroundStyle.system,
                    ),
                  ),
                  _DashAppearanceChoice(
                    label: 'Midnight',
                    icon: Icons.nights_stay_rounded,
                    selected:
                        config.backgroundStyle == DashBackgroundStyle.midnight,
                    onTap: () => widget.onBackgroundStyleChanged(
                      DashBackgroundStyle.midnight,
                    ),
                  ),
                  _DashAppearanceChoice(
                    label: 'Aurora',
                    icon: Icons.auto_awesome_rounded,
                    selected:
                        config.backgroundStyle == DashBackgroundStyle.aurora,
                    onTap: () => widget.onBackgroundStyleChanged(
                      DashBackgroundStyle.aurora,
                    ),
                  ),
                  _DashAppearanceChoice(
                    label: _choosingPhoto ? 'Opening…' : 'Gallery',
                    icon: Icons.photo_library_rounded,
                    selected:
                        config.backgroundStyle == DashBackgroundStyle.custom,
                    onTap: _choosePhoto,
                  ),
                ],
              ),
              if (_photoMessage != null) ...<Widget>[
                const SizedBox(height: 9),
                Text(
                  _photoMessage!,
                  style: TextStyle(
                    fontSize: 11,
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ],
            ],
          ),
        ),
        const SizedBox(height: 9),
        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Row(
                children: <Widget>[
                  const Expanded(
                    child: Text(
                      'Background blur',
                      style: TextStyle(
                        fontSize: 14.5,
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                  ),
                  Text(
                    config.backgroundBlur < 0.5
                        ? 'Off'
                        : config.backgroundBlur.toStringAsFixed(0),
                    style: TextStyle(
                      fontSize: 12.5,
                      fontWeight: FontWeight.w800,
                      color: colors.primary,
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 2),
              Text(
                'Blur affects only the wallpaper. Cards, text and controls remain sharp.',
                style: TextStyle(
                  fontSize: 11.5,
                  color: colors.onSurfaceVariant,
                ),
              ),
              Slider(
                min: 0,
                max: 28,
                divisions: 28,
                value: config.backgroundBlur.clamp(0.0, 28.0).toDouble(),
                onChangeStart: (_) {
                  widget.onHorizontalControlActive(true);
                  DashHaptics.segment();
                },
                onChanged: (double value) {
                  widget.onBlurChanged(value);
                  DashHaptics.frequentSegment();
                },
                onChangeEnd: (double value) {
                  widget.onBlurChangeEnd(value);
                  widget.onHorizontalControlActive(false);
                  DashHaptics.confirm();
                },
              ),
            ],
          ),
        ),
        if (config.customPath.isNotEmpty) ...<Widget>[
          const SizedBox(height: 9),
          SurfaceCard(
            child: Row(
              children: <Widget>[
                Icon(
                  Icons.check_circle_rounded,
                  size: 20,
                  color: colors.secondary,
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Text(
                    'The selected image is copied into Dash Essential private storage so it remains usable after photo permission changes.',
                    style: TextStyle(
                      fontSize: 11.5,
                      height: 1.32,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
        const SizedBox(height: 9),
        PressScale(
          onTap: widget.onResetAppearance,
          child: SurfaceCard(
            child: Row(
              children: <Widget>[
                Icon(
                  Icons.restart_alt_rounded,
                  color: colors.secondary,
                  size: 22,
                ),
                const SizedBox(width: 10),
                const Expanded(
                  child: Text(
                    'Reset all appearance settings',
                    style: TextStyle(fontSize: 14, fontWeight: FontWeight.w700),
                  ),
                ),
              ],
            ),
          ),
        ),

        // 8. BACKUP & TRANSFER
        const SizedBox(height: 20),
        const SectionLabel('Backup & transfer'),
        const SizedBox(height: 9),
        SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              const Text(
                'Carry settings to another phone',
                style: TextStyle(fontSize: 14.5, fontWeight: FontWeight.w700),
              ),
              const SizedBox(height: 4),
              Text(
                'Export writes a backup of every restorable setting to '
                'Downloads. Import replaces everything on this phone.',
                style: TextStyle(
                  fontSize: 11.5,
                  color: colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 12),
              PressScale(
                onTap: _backupBusy ? null : _exportBackup,
                child: Row(
                  children: <Widget>[
                    Icon(
                      Icons.upload_file_rounded,
                      color: colors.secondary,
                      size: 22,
                    ),
                    const SizedBox(width: 10),
                    const Expanded(
                      child: Text(
                        'Export settings backup',
                        style: TextStyle(
                          fontSize: 14,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                    ),
                    if (_backupBusy)
                      SizedBox(
                        width: 20,
                        height: 20,
                        child: CircularProgressIndicator(
                          strokeWidth: 2,
                          color: colors.secondary,
                        ),
                      ),
                  ],
                ),
              ),
              const SizedBox(height: 10),
              PressScale(
                onTap: _backupBusy ? null : _importBackup,
                child: Row(
                  children: <Widget>[
                    Icon(
                      Icons.download_for_offline_rounded,
                      color: colors.secondary,
                      size: 22,
                    ),
                    const SizedBox(width: 10),
                    const Expanded(
                      child: Text(
                        'Import settings backup',
                        style: TextStyle(
                          fontSize: 14,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                    ),
                    if (_backupBusy)
                      SizedBox(
                        width: 20,
                        height: 20,
                        child: CircularProgressIndicator(
                          strokeWidth: 2,
                          color: colors.secondary,
                        ),
                      ),
                  ],
                ),
              ),
              if (_backupMessage != null) ...<Widget>[
                const SizedBox(height: 10),
                Text(
                  _backupMessage!,
                  style: TextStyle(
                    fontSize: 11,
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ],
            ],
          ),
        ),
      ],
    );
  }
}

class _DashGalleryItem {
  const _DashGalleryItem({required this.path, required this.modified});

  final String path;
  final DateTime modified;
}

class _DashGalleryBrowser extends StatefulWidget {
  const _DashGalleryBrowser({required this.permissionState});

  final int permissionState;

  @override
  State<_DashGalleryBrowser> createState() => _DashGalleryBrowserState();
}

class _DashGalleryBrowserState extends State<_DashGalleryBrowser> {
  static const int _maxItems = 360;

  static const List<String> _roots = <String>[
    '/storage/emulated/0/DCIM',
    '/storage/emulated/0/Pictures',
    '/storage/emulated/0/Download',
  ];

  bool _loading = true;
  String? _error;
  List<_DashGalleryItem> _items = const <_DashGalleryItem>[];

  @override
  void initState() {
    super.initState();
    _load();
  }

  bool _supported(String path) {
    final String lower = path.toLowerCase();

    return lower.endsWith('.jpg') ||
        lower.endsWith('.jpeg') ||
        lower.endsWith('.png') ||
        lower.endsWith('.webp');
  }

  Future<bool> _readable(File file) async {
    try {
      final RandomAccessFile handle = await file.open(mode: FileMode.read);
      await handle.close();
      return true;
    } catch (_) {
      return false;
    }
  }

  Future<void> _load() async {
    final List<_DashGalleryItem> result = <_DashGalleryItem>[];
    final Set<String> seen = <String>{};

    try {
      for (final String rootPath in _roots) {
        if (result.length >= _maxItems) {
          break;
        }

        final Directory root = Directory(rootPath);

        if (!await root.exists()) {
          continue;
        }

        try {
          await for (final FileSystemEntity entity in root.list(
            recursive: true,
            followLinks: false,
          )) {
            if (result.length >= _maxItems) {
              break;
            }

            if (entity is! File) {
              continue;
            }

            final String path = entity.path;

            if (!_supported(path) || !seen.add(path)) {
              continue;
            }

            if (!await _readable(entity)) {
              continue;
            }

            DateTime modified;

            try {
              modified = await entity.lastModified();
            } catch (_) {
              modified = DateTime.fromMillisecondsSinceEpoch(0);
            }

            result.add(_DashGalleryItem(path: path, modified: modified));
          }
        } catch (_) {}
      }

      result.sort(
        (_DashGalleryItem a, _DashGalleryItem b) =>
            b.modified.compareTo(a.modified),
      );

      if (!mounted) {
        return;
      }

      setState(() {
        _items = result;
        _loading = false;

        if (result.isEmpty) {
          _error = widget.permissionState == 1
              ? 'Android granted selected-photo '
                    'access, but no readable JPG, '
                    'PNG or WebP files were exposed '
                    'through the shared media paths.'
              : 'No readable JPG, PNG or WebP '
                    'images were found in DCIM, '
                    'Pictures or Download.';
        }
      });
    } catch (_) {
      if (!mounted) {
        return;
      }

      setState(() {
        _loading = false;
        _error = 'Unable to read the shared media library.';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return SafeArea(
      child: Material(
        color: colors.surface,
        borderRadius: const BorderRadius.vertical(top: Radius.circular(28)),
        clipBehavior: Clip.antiAlias,
        child: Column(
          children: <Widget>[
            const SizedBox(height: 9),
            Container(
              width: 38,
              height: 4,
              decoration: BoxDecoration(
                color: colors.outline.withValues(alpha: 0.52),
                borderRadius: BorderRadius.circular(99),
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 12, 10, 10),
              child: Row(
                children: <Widget>[
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        const Text(
                          'Choose background',
                          style: TextStyle(
                            fontSize: 20,
                            fontWeight: FontWeight.w800,
                            letterSpacing: -0.25,
                          ),
                        ),
                        const SizedBox(height: 2),
                        Text(
                          widget.permissionState == 1
                              ? 'Selected-photo access'
                              : 'Photos on this device',
                          style: TextStyle(
                            fontSize: 11.5,
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                  IconButton(
                    onPressed: () => Navigator.of(context).pop(),
                    icon: const Icon(Icons.close_rounded),
                  ),
                ],
              ),
            ),
            Divider(height: 1, color: DashSurfaceLines.divider(colors)),
            Expanded(
              child: _loading
                  ? const Center(child: CircularProgressIndicator())
                  : _error != null
                  ? Padding(
                      padding: const EdgeInsets.all(24),
                      child: Center(
                        child: Text(
                          _error!,
                          textAlign: TextAlign.center,
                          style: TextStyle(
                            color: colors.onSurfaceVariant,
                            height: 1.35,
                          ),
                        ),
                      ),
                    )
                  : GridView.builder(
                      padding: const EdgeInsets.all(3),
                      gridDelegate:
                          const SliverGridDelegateWithFixedCrossAxisCount(
                            crossAxisCount: 3,
                            crossAxisSpacing: 3,
                            mainAxisSpacing: 3,
                          ),
                      itemCount: _items.length,
                      itemBuilder: (BuildContext context, int index) {
                        final _DashGalleryItem item = _items[index];

                        return GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onTap: () {
                            Navigator.of(context).pop(item.path);
                          },
                          child: ClipRRect(
                            borderRadius: BorderRadius.circular(4),
                            child: Image.file(
                              File(item.path),
                              fit: BoxFit.cover,
                              cacheWidth: 360,
                              filterQuality: FilterQuality.low,
                              gaplessPlayback: true,
                              errorBuilder:
                                  (
                                    BuildContext context,
                                    Object error,
                                    StackTrace? stack,
                                  ) {
                                    return ColoredBox(
                                      color: colors.surfaceContainer,
                                      child: Icon(
                                        Icons.broken_image_outlined,
                                        color: colors.onSurfaceVariant,
                                      ),
                                    );
                                  },
                            ),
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

class _DashAppearanceChoice extends StatelessWidget {
  const _DashAppearanceChoice({
    required this.label,
    required this.icon,
    required this.selected,
    required this.onTap,
  });

  final String label;
  final IconData icon;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ThemeData theme = Theme.of(context);
    final ColorScheme colors = theme.colorScheme;
    final bool dark = theme.brightness == Brightness.dark;

    return PressScale(
      onTap: onTap,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 180),
        curve: Curves.easeOutCubic,
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
        decoration: BoxDecoration(
          color: selected
              ? colors.primary.withValues(alpha: dark ? 0.17 : 0.12)
              : colors.surfaceContainer.withValues(alpha: dark ? 0.92 : 0.94),
          borderRadius: BorderRadius.circular(14),
          border: Border.all(
            color: selected
                ? colors.primary.withValues(alpha: 0.32)
                : colors.outline.withValues(alpha: dark ? 0.62 : 0.72),
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Icon(
              icon,
              size: 17,
              color: selected ? colors.primary : colors.onSurfaceVariant,
            ),
            const SizedBox(width: 6),
            Text(
              label,
              style: TextStyle(
                fontSize: 11.5,
                fontWeight: selected ? FontWeight.w800 : FontWeight.w600,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

