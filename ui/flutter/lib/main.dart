import 'dart:io';
import 'dart:convert';
import 'dart:ui' as ui;
import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter/gestures.dart' show Drag;
import 'package:flutter/rendering.dart';
import 'package:flutter/physics.dart';
import 'package:flutter/scheduler.dart';
import 'aurora_game_engine.dart';
import 'release_identity.dart';
import 'page_motion.dart';
import 'root_pager.dart';
import 'touch_light.dart';
import 'hub_headline.dart';
import 'motion_diagnostics.dart';
import 'fps_meter.dart';

import 'backend/dash_backend.dart';
import 'backend/per_app_backend.dart';
import 'backend/fps_record_backend.dart';
import 'backend/bypass_telemetry.dart';
import 'bypass_threshold_selector.dart';
import 'backend/system_colors_library.dart';
import 'system_colors_preview.dart';
import 'service_confirmation.dart';
import 'bottom_feedback.dart';
import 'slider_style.dart';
import 'surface_lines.dart';

part 'system_colors.dart';
part 'per_app_controls.dart';
part 'dexopt_scheduler.dart';
part 'conditional_stack.dart';
part 'diagnostics_logs.dart';
part 'fps_history.dart';
part 'easter_eggs.dart';
part 'aurora_drift.dart';
part 'subsystem_clocks.dart';
part 'mtk_control.dart';
part 'feature_descriptions.dart';
part 'screens/charging_screen.dart';
part 'screens/touch_boost_screen.dart';
part 'screens/cpu_control_screen.dart';
part 'screens/advanced_configuration_screen.dart';
part 'screens/resolution_screen.dart';
part 'screens/zram_swap_screen.dart';
part 'screens/mali_gpu_screen.dart';
part 'screens/diagnostics_screen.dart';
part 'screens/detail_screen.dart';
part 'screens/settings_screen.dart';
part 'screens/home_screen.dart';
part 'screens/hubs_screen.dart';
part 'screens/support_screen.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const _DashLaunchFrame());

  unawaited(DashThemeController.bootstrap());
  WidgetsBinding.instance.addPostFrameCallback((_) {
    // Native startup is already connecting asynchronously. Read that cache
    // before building the dashboard, without delaying the initial white frame.
    DashBackend.instance.start();
    runApp(const DashEssentialApp());
  });
}

class _DashLaunchFrame extends StatelessWidget {
  const _DashLaunchFrame();

  @override
  Widget build(BuildContext context) {
    return const ColoredBox(color: Colors.white);
  }
}

enum DashScreen {
  home,
  hubs,
  support,
  settings,
  charging,
  touchBoost,
  displayStudio,
  cpuControl,
  advancedConfiguration,
  resolution,
  diagnostics,
  zramSwap,
  maliGpu,
  systemColors,
  perAppControls,
  dexopt,
  conditional,
  subsystemClocks,
  mtkControl,
  healthLogs,
}

extension DashScreenName on DashScreen {
  String get title {
    switch (this) {
      case DashScreen.home:
        return 'Dash Essential';
      case DashScreen.hubs:
        return 'Control Hubs';
      case DashScreen.support:
        return 'Community & Support';
      case DashScreen.settings:
        return 'Settings';
      case DashScreen.charging:
        return 'Charging';
      case DashScreen.touchBoost:
        return 'Touch Response';
      case DashScreen.displayStudio:
        return 'Display Studio';
      case DashScreen.cpuControl:
        return 'CPU Core & Frequency';
      case DashScreen.advancedConfiguration:
        return 'Advanced Configuration';
      case DashScreen.resolution:
        return 'Resolution';
      case DashScreen.diagnostics:
        return 'Diagnostics';
      case DashScreen.zramSwap:
        return 'ZRAM & Swap Manager';
      case DashScreen.maliGpu:
        return 'MediaTek Mali GPU & GED';
      case DashScreen.systemColors:
        return 'System Colors';
      case DashScreen.perAppControls:
        return 'Per-App Controls';
      case DashScreen.dexopt:
        return 'DexOpt Scheduler';
      case DashScreen.conditional:
        return 'Conditional Profiles';
      case DashScreen.subsystemClocks:
        return 'Memory DVFS & UFS';
      case DashScreen.mtkControl:
        return 'MediaTek Control';
      case DashScreen.healthLogs:
        return 'Health & Logs';
    }
  }

  bool get isRoot =>
      this == DashScreen.home ||
      this == DashScreen.hubs ||
      this == DashScreen.support ||
      this == DashScreen.settings;
}

enum DashThemePreference { system, light, dark }

class DashThemeController {
  const DashThemeController._();

  static final ValueNotifier<ThemeMode> mode = ValueNotifier<ThemeMode>(
    ThemeMode.system,
  );

  static ThemeMode themeMode(DashThemePreference preference) {
    return switch (preference) {
      DashThemePreference.system => ThemeMode.system,
      DashThemePreference.light => ThemeMode.light,
      DashThemePreference.dark => ThemeMode.dark,
    };
  }

  static DashThemePreference preferenceFromName(String? name) {
    return DashThemePreference.values.firstWhere(
      (DashThemePreference value) => value.name == name,
      orElse: () => DashThemePreference.system,
    );
  }

  static void setPreference(DashThemePreference preference) {
    mode.value = themeMode(preference);
  }

  static Future<void> bootstrap() async {
    try {
      final File file = File(
        '${Directory.systemTemp.parent.path}'
        '/files/dash-appearance.json',
      );

      if (!await file.exists()) {
        return;
      }

      final Object? raw = jsonDecode(await file.readAsString());

      if (raw is! Map<String, dynamic>) {
        return;
      }

      setPreference(preferenceFromName(raw['themeMode']?.toString()));
    } catch (_) {
      mode.value = ThemeMode.system;
    }
  }
}

class DashEssentialApp extends StatelessWidget {
  const DashEssentialApp({super.key});

  static const Color _darkBackground = Color(0xFF000000);
  static const Color _darkSurface = Color(0xFF000000);
  static const Color _darkSurfaceVariant = Color(0xFF080808);
  static const Color _darkPrimary = Color(0xFF59BCFF);
  static const Color _darkSecondary = Color(0xFF4CDEB6);
  static const Color _darkTertiary = Color(0xFFFFB95E);
  static const Color _darkOnSurface = Color(0xFFF4F7FB);
  static const Color _darkOnSurfaceVariant = Color(0xFFAEB8C5);
  static const Color _darkOutline = Color(0xFF1C1C1C);

  static const Color _lightBackground = Color(0xFFF4F7FB);
  static const Color _lightSurface = Color(0xFFFCFDFF);
  static const Color _lightSurfaceVariant = Color(0xFFEEF3F8);
  static const Color _lightPrimary = Color(0xFF087AC7);
  static const Color _lightSecondary = Color(0xFF078F79);
  static const Color _lightTertiary = Color(0xFFB8730A);
  static const Color _lightOnSurface = Color(0xFF111925);
  static const Color _lightOnSurfaceVariant = Color(0xFF566477);
  static const Color _lightOutline = Color(0xFFD2DCE7);

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<ThemeMode>(
      valueListenable: DashThemeController.mode,
      builder: (BuildContext context, ThemeMode themeMode, Widget? child) {
        return MaterialApp(
          title: 'Dash Essential',
          debugShowCheckedModeBanner: false,
          scrollBehavior: const DashScrollBehavior(),
          themeMode: themeMode,
          theme: _theme(
            brightness: Brightness.light,
            background: _lightBackground,
            surface: _lightSurface,
            surfaceVariant: _lightSurfaceVariant,
            primary: _lightPrimary,
            secondary: _lightSecondary,
            tertiary: _lightTertiary,
            onSurface: _lightOnSurface,
            onSurfaceVariant: _lightOnSurfaceVariant,
            outline: _lightOutline,
          ),
          darkTheme: _theme(
            brightness: Brightness.dark,
            background: _darkBackground,
            surface: _darkSurface,
            surfaceVariant: _darkSurfaceVariant,
            primary: _darkPrimary,
            secondary: _darkSecondary,
            tertiary: _darkTertiary,
            onSurface: _darkOnSurface,
            onSurfaceVariant: _darkOnSurfaceVariant,
            outline: _darkOutline,
          ),
          home: const DashShell(),
        );
      },
    );
  }

  ThemeData _theme({
    required Brightness brightness,
    required Color background,
    required Color surface,
    required Color surfaceVariant,
    required Color primary,
    required Color secondary,
    required Color tertiary,
    required Color onSurface,
    required Color onSurfaceVariant,
    required Color outline,
  }) {
    final ColorScheme scheme = ColorScheme.fromSeed(
      seedColor: primary,
      brightness: brightness,
      surface: surface,
      primary: primary,
      secondary: secondary,
      tertiary: tertiary,
      onSurface: onSurface,
      outline: outline,
    );

    final TextTheme textTheme = brightness == Brightness.dark
        ? Typography.material2021().white
        : Typography.material2021().black;

    return ThemeData(
      useMaterial3: true,
      brightness: brightness,
      scaffoldBackgroundColor: background,
      colorScheme: scheme.copyWith(
        surface: surface,
        surfaceContainer: surfaceVariant,
        surfaceContainerLow: surfaceVariant,
        surfaceContainerHighest: surfaceVariant,
        onSurface: onSurface,
        onSurfaceVariant: onSurfaceVariant,
        outline: outline,
      ),
      textTheme: textTheme.apply(bodyColor: onSurface, displayColor: onSurface),
      sliderTheme: dashSliderTheme(accent: primary, outline: outline),
      dividerTheme: DividerThemeData(
        color: DashSurfaceLines.divider(scheme),
        thickness: 0.8,
      ),
    );
  }
}

class DashShell extends StatefulWidget {
  const DashShell({super.key});

  @override
  State<DashShell> createState() => _DashShellState();
}

class _DashShellState extends State<DashShell>
    with WidgetsBindingObserver, SingleTickerProviderStateMixin {
  static const List<DashScreen> _rootOrder = <DashScreen>[
    DashScreen.home,
    DashScreen.hubs,
    DashScreen.support,
    DashScreen.settings,
  ];

  final PageController _rootController = PageController(initialPage: 0);
  final GlobalKey<DashRootPagerState> _rootPagerKey =
      GlobalKey<DashRootPagerState>();
  final ValueNotifier<DashAppearanceConfig> _appearance =
      ValueNotifier<DashAppearanceConfig>(
        const DashAppearanceConfig.defaults(),
      );

  DashScreen _screen = DashScreen.home;
  DashScreen _detailBackTarget = DashScreen.home;
  DashScreen? _nestedDetailBackTarget;
  bool _rootSwipeLocked = false;
  bool _rootNavAnimating = false;
  DashScreen? _rootNavTarget;
  int _rootNavRevision = 0;
  int _bypassFocusRevision = 0;
  // Set while the overlay permission screen is open, so returning from it can
  // finish the toggle the user actually asked for.
  bool _fpsOverlayPending = false;
  late final VoidCallback _interactionRevisionListener;
  Timer? _nativeBackPoll;
  late final AnimationController _backSettle;

  File get _appearanceFile {
    final Directory parent = Directory.systemTemp.parent;
    return File('${parent.path}/files/dash-appearance.json');
  }

  int _rootIndex(DashScreen screen) {
    final int index = _rootOrder.indexOf(screen);
    return index < 0 ? 0 : index;
  }

  DashScreen _visualRoot() {
    return _screen.isRoot ? _screen : _detailBackTarget;
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _backSettle = AnimationController.unbounded(vsync: this, value: 0)
      ..addListener(
        () => DashBackMotion.progress.value = _backSettle.value.clamp(0.0, 1.0),
      );

    _interactionRevisionListener = () {
      if (!mounted) {
        return;
      }

      setState(() {});
    };

    DashInteractionSettings.revision.addListener(_interactionRevisionListener);

    DashInteractionSettings.load();
    DashBackend.instance.setBackIntercept(false);
    DashBackend.instance.listenBackGesture(_handleBackGesture);
    _startBackPolling();

    _loadAppearance();
  }

  void _startBackPolling() {
    _nativeBackPoll?.cancel();
    _nativeBackPoll = Timer.periodic(const Duration(milliseconds: 16), (_) {
      if (!mounted) return;
      final backend = DashBackend.instance;
      if (backend.consumeBypassSettingsRequest()) {
        _backSettle.stop();
        _backSettle.value = 0;
        _openDetail(DashScreen.charging);
        setState(() => _bypassFocusRevision++);
        return;
      }
      if (backend.consumeFpsRecordOpenRequest()) {
        _openFpsHistory();
        return;
      }
      final packet = backend.consumeBackGesture();
      final requested = backend.consumeBackRequest();
      if (packet != 0) {
        _handleBackGesture(packet);
      } else if (requested && _screen != DashScreen.home) {
        DashBackMotion.committedProgress = 0;
        _back();
      }
    });
  }

  void _handleBackGesture(int packet) {
    if (!mounted) return;
    final phase = packet >> 16;
    if (phase == 1 || phase == 2) {
      if (phase == 1) DashMotionDiagnostics.begin((packet & 32768) != 0);
      _backSettle.stop();
      DashBackMotion.committedProgress = 0;
      DashBackMotion.nested = DashNestedBackController.canPreview;
      DashBackMotion.rightEdge = (packet & 32768) != 0;
      if (!Navigator.of(context).canPop())
        _backSettle.value = (packet & 32767) / 10000.0;
    } else if (phase == 3) {
      DashMotionDiagnostics.end();
      _backSettle.animateWith(DashMotion.cancelBack(_backSettle.value));
    } else if (phase == 4 && _screen != DashScreen.home) {
      DashMotionDiagnostics.end();
      _backSettle.stop();
      DashBackMotion.rightEdge = (packet & 32768) != 0;
      DashBackMotion.committedProgress = _backSettle.value.clamp(0.0, 1.0);
      _back();
      _backSettle.value = 0;
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      _startBackPolling();
      if (_fpsOverlayPending) {
        _fpsOverlayPending = false;
        if (DashBackend.instance.fpsOverlayGranted()) {
          _setFpsOverlay(true);
        }
      } else if (_appearance.value.fpsOverlay &&
          !DashBackend.instance.fpsOverlayGranted()) {
        // The permission was revoked from system settings while Dash was
        // away; stop the service and turn the switch back off.
        DashBackend.instance.setFpsOverlay(false);
        _appearance.value = _appearance.value.copyWith(fpsOverlay: false);
        _persistAppearance();
      }
    } else {
      _nativeBackPoll?.cancel();
      _nativeBackPoll = null;
      // An interrupted edge gesture must not keep a frozen page on resume.
      _backSettle.stop();
      _backSettle.value = 0;
      DashBackMotion.committedProgress = 0;
    }
  }

  Future<void> _loadAppearance() async {
    try {
      final File file = _appearanceFile;
      if (!await file.exists()) {
        return;
      }

      final String raw = await file.readAsString();
      final Object? decoded = jsonDecode(raw);
      final DashAppearanceConfig config = DashAppearanceConfig.fromJson(
        decoded,
      );

      if (!mounted) {
        return;
      }

      _appearance.value = config;
      DashThemeController.setPreference(config.themePreference);
      _pushFpsOverlayStyle(config);
      _restoreFpsOverlay(config.fpsOverlay);
      unawaited(_pushFpsRecording(config.fpsRecord));
      unawaited(_pushFpsAuto(config.fpsAuto));
      if (config.statusNotification) {
        DashBackend.instance.setStatusNotification(true);
      }
    } catch (_) {
      // Appearance must never block app boot.
    }
  }

  /// A saved "on" is re-asserted after a cold start. If the permission was
  /// revoked outside Dash, the switch is turned back off rather than lying.
  void _restoreFpsOverlay(bool enabled) {
    final DashBackend backend = DashBackend.instance;
    if (!enabled) {
      backend.setFpsOverlay(false);
      return;
    }
    if (backend.fpsOverlayGranted() && backend.setFpsOverlay(true)) return;
    _appearance.value = _appearance.value.copyWith(fpsOverlay: false);
    _persistAppearance();
  }

  Future<void> _persistAppearance() async {
    try {
      final File file = _appearanceFile;
      await file.parent.create(recursive: true);
      await file.writeAsString(
        jsonEncode(_appearance.value.toJson()),
        flush: false,
      );
    } catch (_) {
      // Appearance persistence is non-critical.
    }
  }

  /// Applies a whole appearance config at once, so an import replaces the
  /// appearance instead of editing one control at a time. Mirrors the
  /// side-effect tail of `_loadAppearance`, which runs once at boot and never
  /// again because `load()` is `_loaded`-gated.
  void applyAppearance(DashAppearanceConfig config) {
    if (!mounted) {
      return;
    }
    _appearance.value = config;
    unawaited(_persistAppearance());
    DashThemeController.setPreference(config.themePreference);
    _pushFpsOverlayStyle(config);
    _restoreFpsOverlay(config.fpsOverlay);
    unawaited(_pushFpsRecording(config.fpsRecord));
    unawaited(_pushFpsAuto(config.fpsAuto));
    if (config.statusNotification) {
      DashBackend.instance.setStatusNotification(true);
    }
  }

  void _setThemePreference(DashThemePreference preference) {
    DashThemeController.setPreference(preference);

    _appearance.value = _appearance.value.copyWith(themePreference: preference);

    _persistAppearance();
  }

  void _setAccentIndex(int index) {
    _appearance.value = _appearance.value.copyWith(accentIndex: index);
    _pushFpsOverlayStyle(_appearance.value);
    _persistAppearance();
  }

  void _setCardRadius(double radius) {
    _appearance.value = _appearance.value.copyWith(cardRadius: radius);
    _persistAppearance();
  }

  void _setCardStyle(int style) {
    _appearance.value = _appearance.value.copyWith(cardStyle: style);
    _persistAppearance();
  }

  void _setHeroGlow(bool glow) {
    _appearance.value = _appearance.value.copyWith(heroGlow: glow);
    _persistAppearance();
  }

  void _setCoreVisualizerStyle(int style) {
    _appearance.value = _appearance.value.copyWith(coreVisualizerStyle: style);
    _persistAppearance();
  }

  void _setFpsMeter(bool enabled) {
    _appearance.value = _appearance.value.copyWith(fpsMeter: enabled);
    _persistAppearance();
  }

  void _fpsOverlayNotice(String text) {
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));
  }

  /// The overlay outlives Dash, so Android has to own the window. A missing
  /// grant opens the system screen and leaves the switch off until the user
  /// returns with the permission actually granted.
  void _setFpsOverlay(bool enabled) {
    final DashBackend backend = DashBackend.instance;
    if (enabled && !backend.fpsOverlayGranted()) {
      if (backend.requestFpsOverlayPermission()) {
        _fpsOverlayPending = true;
        _fpsOverlayNotice(
          'Allow \u201cDisplay over other apps\u201d for Dash Essential, '
          'then come back.',
        );
      } else {
        _fpsOverlayPending = false;
        _fpsOverlayNotice('The overlay permission screen could not be opened.');
      }
      return;
    }
    if (!backend.setFpsOverlay(enabled)) {
      _fpsOverlayPending = false;
      _fpsOverlayNotice(
        'The FPS overlay could not start. Check the permission and try again.',
      );
      return;
    }
    _fpsOverlayPending = false;
    _appearance.value = _appearance.value.copyWith(fpsOverlay: enabled);
    _pushFpsOverlayStyle(_appearance.value);
    _persistAppearance();
  }

  void _pushFpsOverlayStyle(DashAppearanceConfig config) {
    DashBackend.instance.setFpsOverlayConfig(
      scale: config.fpsOverlayScale,
      opacity: config.fpsOverlayOpacity,
      radius: config.fpsOverlayRadius,
      accent: config.activeAccent.toARGB32(),
      perGame: config.fpsOverlayPerGamePosition,
    );
    _pushFpsOverlayAuto(config);
  }

  void _pushFpsOverlayAuto(DashAppearanceConfig config) {
    DashBackend.instance.setFpsOverlayAuto(
      autoOnly: config.fpsOverlayAutoOnly,
      packages: config.fpsOverlayAutoPackages,
    );
  }

  void _setFpsOverlayScale(double value) {
    _appearance.value = _appearance.value.copyWith(fpsOverlayScale: value);
    _pushFpsOverlayStyle(_appearance.value);
    _persistAppearance();
  }

  void _setFpsOverlayOpacity(double value) {
    _appearance.value = _appearance.value.copyWith(fpsOverlayOpacity: value);
    _pushFpsOverlayStyle(_appearance.value);
    _persistAppearance();
  }

  void _setFpsOverlayRadius(double value) {
    _appearance.value = _appearance.value.copyWith(fpsOverlayRadius: value);
    _pushFpsOverlayStyle(_appearance.value);
    _persistAppearance();
  }

  void _setFpsOverlayPerGamePosition(bool value) {
    _appearance.value = _appearance.value.copyWith(
      fpsOverlayPerGamePosition: value,
    );
    _pushFpsOverlayStyle(_appearance.value);
    _persistAppearance();
  }

  void _setFpsOverlayAutoOnly(bool value) {
    _appearance.value = _appearance.value.copyWith(fpsOverlayAutoOnly: value);
    _pushFpsOverlayStyle(_appearance.value);
    _persistAppearance();
  }

  void _setFpsOverlayAutoPackages(List<String> packages) {
    _appearance.value = _appearance.value.copyWith(
      fpsOverlayAutoPackages: List<String>.unmodifiable(packages),
    );
    _pushFpsOverlayStyle(_appearance.value);
    _persistAppearance();
  }

  Future<void> _pickFpsOverlayApps() async {
    final List<Map<String, dynamic>> apps;
    try {
      final dynamic reply = await PerAppBackend.instance.command('GET app.list');
      apps = (reply as List)
          .map((dynamic app) => Map<String, dynamic>.from(app as Map))
          .where((Map<String, dynamic> app) => app['launchable'] != false)
          .toList()
        ..sort(
          (Map<String, dynamic> a, Map<String, dynamic> b) =>
              '${a['label'] ?? a['package']}'.toLowerCase().compareTo(
                '${b['label'] ?? b['package']}'.toLowerCase(),
              ),
        );
    } catch (_) {
      _fpsOverlayNotice(
        'The installed-app list is unavailable. Is the daemon running?',
      );
      return;
    }
    if (!mounted) return;
    final Set<String> selected = <String>{
      ..._appearance.value.fpsOverlayAutoPackages,
    };
    await showDialog<void>(
      context: context,
      builder: (BuildContext context) => StatefulBuilder(
        builder: (BuildContext context, StateSetter setDialogState) {
          return AlertDialog(
            title: const Text('Overlay apps'),
            content: SizedBox(
              width: double.maxFinite,
              height: 420,
              child: ListView.builder(
                itemCount: apps.length,
                itemBuilder: (BuildContext context, int index) {
                  final Map<String, dynamic> app = apps[index];
                  final String package = '${app['package']}';
                  return CheckboxListTile(
                    dense: true,
                    value: selected.contains(package),
                    title: Text(
                      '${app['label'] ?? package}',
                      style: const TextStyle(fontSize: 13),
                    ),
                    subtitle: Text(
                      package,
                      style: const TextStyle(fontSize: 10.5),
                    ),
                    onChanged: (bool? checked) {
                      setDialogState(() {
                        if (checked == true) {
                          selected.add(package);
                        } else {
                          selected.remove(package);
                        }
                      });
                    },
                  );
                },
              ),
            ),
            actions: <Widget>[
              TextButton(
                onPressed: () => setDialogState(selected.clear),
                child: const Text('Clear'),
              ),
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: const Text('Cancel'),
              ),
              FilledButton(
                onPressed: () {
                  Navigator.pop(context);
                  _setFpsOverlayAutoPackages(selected.toList()..sort());
                },
                child: const Text('Save'),
              ),
            ],
          );
        },
      ),
    );
  }

  void _setFpsRecord(bool value) {
    _appearance.value = _appearance.value.copyWith(fpsRecord: value);
    _persistAppearance();
    unawaited(_pushFpsRecording(value, report: true));
  }

  /// The daemon owns the recording, so the saved switch is only a request. A
  /// failed user toggle is rolled back instead of claiming a session that is
  /// not running; the boot-time re-assert stays quiet.
  Future<void> _pushFpsRecording(bool value, {bool report = false}) async {
    try {
      await FpsRecordBackend.instance.setRecording(value);
    } catch (_) {
      if (!report || !mounted) return;
      _appearance.value = _appearance.value.copyWith(fpsRecord: !value);
      _persistAppearance();
      _fpsOverlayNotice(
        value
            ? 'FPS recording could not start. Is the daemon running?'
            : 'FPS recording is still running; it could not be stopped.',
      );
    }
  }

  /// The daemon owns auto-record, so the saved switch is only a request. The
  /// daemon persists its own `fps_auto` file and reads it on start, so this is
  /// mainly a boot-time re-assert that keeps the Quick Settings tile in sync.
  Future<void> _pushFpsAuto(bool value) async {
    try {
      await FpsRecordBackend.instance.setAuto(value);
    } catch (_) {
      // Auto-record is best effort; the tile still reflects daemon state.
    }
  }

  void _setFpsAuto(bool value) {
    _appearance.value = _appearance.value.copyWith(fpsAuto: value);
    _persistAppearance();
    unawaited(_pushFpsAuto(value));
  }

  void _setStatusNotification(bool value) {
    final backend = DashBackend.instance;
    final applied = backend.setStatusNotification(value);
    if (!applied && value) {
      _fpsOverlayNotice('The status notification could not start. Is the app running?');
      return;
    }
    _appearance.value = _appearance.value.copyWith(statusNotification: value);
    _persistAppearance();
  }

  void _openFpsHistory() {
    unawaited(
      Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (BuildContext context) =>
              ValueListenableBuilder<DashAppearanceConfig>(
                valueListenable: _appearance,
                builder:
                    (
                      BuildContext context,
                      DashAppearanceConfig config,
                      Widget? child,
                    ) => DashAppearanceScope(config: config, child: child!),
                child: FpsHistoryScreen(onStopped: () => _setFpsRecord(false)),
              ),
        ),
      ),
    );
  }

  void _setCustomBackgroundPath(String path) {
    _appearance.value = _appearance.value.copyWith(
      backgroundStyle: DashBackgroundStyle.custom,
      customPath: path,
    );

    _persistAppearance();
  }

  void _setBackgroundStyle(DashBackgroundStyle style) {
    _appearance.value = _appearance.value.copyWith(backgroundStyle: style);
    _persistAppearance();
  }

  void _setBackgroundBlur(double value) {
    _appearance.value = _appearance.value.copyWith(
      backgroundBlur: value.clamp(0.0, 28.0).toDouble(),
    );
  }

  void _commitBackgroundBlur(double value) {
    _setBackgroundBlur(value);
    _persistAppearance();
  }

  void _resetAppearance() {
    const DashAppearanceConfig defaults = DashAppearanceConfig.defaults();

    if (_appearance.value.fpsOverlay) {
      _fpsOverlayPending = false;
      DashBackend.instance.setFpsOverlay(false);
    }

    if (_appearance.value.fpsRecord) {
      unawaited(_pushFpsRecording(false));
    }

    DashThemeController.setPreference(defaults.themePreference);

    _appearance.value = defaults;
    _persistAppearance();
  }

  void _setRootSwipeLocked(bool locked) {
    if (_rootSwipeLocked == locked) {
      return;
    }
    setState(() => _rootSwipeLocked = locked);
  }

  void _syncNativeBackInterception() {
    DashBackend.instance.setBackIntercept(_screen != DashScreen.home);
  }

  void _selectRoot(DashScreen screen) {
    if (!screen.isRoot) {
      return;
    }

    final int target = _rootIndex(screen);
    final revision = ++_rootNavRevision;
    _rootPagerKey.currentState?.prepareJump(target);
    DashMotionDiagnostics.begin(false, label: 'tab-${screen.name}');
    DashMotionDiagnostics.end();

    setState(() {
      _screen = screen;
      _detailBackTarget = screen;
      _nestedDetailBackTarget = null;
      _rootNavAnimating = _rootController.hasClients;
      _rootNavTarget = screen;
    });

    if (_rootController.hasClients && MediaQuery.disableAnimationsOf(context)) {
      _rootController.jumpToPage(target);
      _rootPagerKey.currentState?.finishJump();
      _rootNavAnimating = false;
      _rootNavTarget = null;
    } else if (_rootController.hasClients) {
      unawaited(
        _rootController
            .animateToPage(
              target,
              duration: DashInteractionSettings.motionDuration(260),
              curve: Curves.easeOutCubic,
            )
            .whenComplete(() {
              if (!mounted || _rootNavRevision != revision) return;
              _rootPagerKey.currentState?.finishJump();
              setState(() {
                _screen = screen;
                _rootNavAnimating = false;
                _rootNavTarget = null;
              });
            }),
      );
    } else {
      _rootNavAnimating = false;
      _rootNavTarget = null;
    }

    _syncNativeBackInterception();
  }

  void _interruptRootTap() {
    // Dock/page dragging takes ownership; a completed old A→B→A future must
    // never clear a newer transition merely because its target matches again.
    ++_rootNavRevision;
    if (!_rootNavAnimating) return;
    final visible =
        _rootPagerKey.currentState?.visibleIndex ??
        _rootController.page?.round() ??
        _rootIndex(_visualRoot());
    _rootNavAnimating = false;
    _rootNavTarget = null;
    _rootPagerKey.currentState?.finishJump();
    _rootController.jumpToPage(visible);
    setState(() {
      if (_screen.isRoot) {
        _screen = _rootOrder[visible];
        _detailBackTarget = _screen;
      }
    });
    _syncNativeBackInterception();
  }

  void _onRootPageChanged(int index) {
    if (index < 0 || index >= _rootOrder.length) {
      return;
    }

    final DashScreen next = _rootOrder[index];

    if (_rootNavAnimating && _rootNavTarget != null && next != _rootNavTarget) {
      return;
    }

    if (_screen == next) {
      return;
    }

    setState(() {
      _screen = next;
      _detailBackTarget = next;
      _nestedDetailBackTarget = null;
    });

    _syncNativeBackInterception();
  }

  void _openDetail(DashScreen screen) {
    if (screen.isRoot) {
      _selectRoot(screen);
      return;
    }

    DashBackMotion.committedProgress = 0;
    DashMotionDiagnostics.begin(false, label: 'open-${screen.name}');
    DashMotionDiagnostics.end();

    setState(() {
      if (_screen.isRoot) {
        _detailBackTarget = _screen;
      }
      _nestedDetailBackTarget = null;
      _screen = screen;
    });

    _syncNativeBackInterception();
  }

  // ignore: unused_element
  void _openNestedDetail(DashScreen screen) {
    if (screen.isRoot || _screen.isRoot) {
      _openDetail(screen);
      return;
    }

    final DashScreen parent = _screen;

    setState(() {
      _nestedDetailBackTarget = parent;
      _screen = screen;
    });

    _syncNativeBackInterception();
  }

  void _back() {
    // A confirmation/sheet owns Back before a nested hardware page does.
    final NavigatorState navigator = Navigator.of(context);
    if (navigator.canPop()) {
      navigator.pop();
      return;
    }
    if (DashNestedBackController.handleBack()) {
      return;
    }

    final DashScreen? nestedTarget = _nestedDetailBackTarget;

    if (nestedTarget != null && !_screen.isRoot) {
      setState(() {
        _screen = nestedTarget;
        _nestedDetailBackTarget = null;
      });

      _syncNativeBackInterception();
      return;
    }

    if (_screen.isRoot) {
      if (_screen != DashScreen.home) {
        _selectRoot(DashScreen.home);
      }
      return;
    }

    final DashScreen target = _detailBackTarget;

    if (_rootController.hasClients) {
      _rootController.jumpToPage(_rootIndex(target));
    }

    setState(() {
      _screen = target;
      _nestedDetailBackTarget = null;
    });

    _syncNativeBackInterception();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    DashBackend.instance.setBackIntercept(false);
    DashBackend.instance.stopBackGesture();
    _nativeBackPoll?.cancel();
    _nativeBackPoll = null;
    _backSettle.dispose();
    DashBackMotion.progress.value = 0;
    _rootController.dispose();
    _appearance.dispose();
    DashInteractionSettings.revision.removeListener(
      _interactionRevisionListener,
    );

    super.dispose();
  }

  Widget _rootPage(DashScreen screen) {
    switch (screen) {
      case DashScreen.home:
        return HomeScreen(
          onOpen: _openDetail,
          onHubs: () => _selectRoot(DashScreen.hubs),
          onSupport: () => _selectRoot(DashScreen.support),
        );
      case DashScreen.hubs:
        return HubsScreen(onOpen: _openDetail);
      case DashScreen.support:
        return const SupportScreen();
      case DashScreen.settings:
        return ValueListenableBuilder<DashAppearanceConfig>(
          valueListenable: _appearance,
          builder:
              (
                BuildContext context,
                DashAppearanceConfig config,
                Widget? child,
              ) {
                return SettingsScreen(
                  config: config,
                  onThemePreferenceChanged: _setThemePreference,
                  onBackgroundStyleChanged: _setBackgroundStyle,
                  onCustomBackgroundSelected: _setCustomBackgroundPath,
                  onBlurChanged: _setBackgroundBlur,
                  onBlurChangeEnd: _commitBackgroundBlur,
                  onHorizontalControlActive: _setRootSwipeLocked,
                  onResetAppearance: _resetAppearance,
                  onAccentChanged: _setAccentIndex,
                  onCardRadiusChanged: _setCardRadius,
                  onCardStyleChanged: _setCardStyle,
                  onHeroGlowChanged: _setHeroGlow,
                  onCoreVisualizerStyleChanged: _setCoreVisualizerStyle,
                  onFpsMeterChanged: _setFpsMeter,
                  onFpsOverlayChanged: _setFpsOverlay,
                  onFpsOverlayScaleChanged: _setFpsOverlayScale,
                  onFpsOverlayOpacityChanged: _setFpsOverlayOpacity,
                  onFpsOverlayRadiusChanged: _setFpsOverlayRadius,
                  onFpsOverlayPerGamePositionChanged:
                      _setFpsOverlayPerGamePosition,
                  onFpsOverlayAutoOnlyChanged: _setFpsOverlayAutoOnly,
                  onFpsOverlayAutoPackagesChanged: _setFpsOverlayAutoPackages,
                  onPickFpsOverlayApps: _pickFpsOverlayApps,
                  onFpsRecordChanged: _setFpsRecord,
                  onFpsAutoChanged: _setFpsAuto,
                  onOpenFpsHistory: _openFpsHistory,
                  onStatusNotificationChanged: _setStatusNotification,
                  onImportAppearance: applyAppearance,
                );
              },
        );
      default:
        return const SizedBox.shrink();
    }
  }

  // Keep destination widgets stable while detail pages enter and leave.
  // Appearance/telemetry still update through their inherited scopes/streams.
  late final List<Widget> _rootPages = _rootOrder
      .map(
        (DashScreen screen) => RepaintBoundary(
          child: Stack(
            fit: StackFit.expand,
            children: <Widget>[
              ValueListenableBuilder<DashAppearanceConfig>(
                valueListenable: _appearance,
                builder: (_, config, _) => _DashBackgroundLayer(config: config),
              ),
              _rootPage(screen),
            ],
          ),
        ),
      )
      .toList(growable: false);

  Widget _rootPager() {
    return DashRootPager(
      key: _rootPagerKey,
      controller: _rootController,
      physics: const PageScrollPhysics(parent: DashScrollPhysics()),
      swipeEnabled: !_rootSwipeLocked,
      onDragStart: _interruptRootTap,
      onPageChanged: _onRootPageChanged,
      children: _rootPages,
    );
  }

  Widget _detailBody(DashScreen screen) {
    switch (screen) {
      case DashScreen.charging:
        return ChargingScreen(
          onBack: _back,
          focusRequest: _bypassFocusRevision,
        );
      case DashScreen.touchBoost:
        return TouchBoostScreen(onBack: _back);
      case DashScreen.displayStudio:
        return DisplayStudioScreen(onBack: _back);
      case DashScreen.cpuControl:
        return CpuControlScreen(onBack: _back);
      case DashScreen.advancedConfiguration:
        return AdvancedConfigurationScreen(onBack: _back);
      case DashScreen.resolution:
        return ResolutionScreen(onBack: _back);
      case DashScreen.diagnostics:
        return DiagnosticsScreen(onBack: _back);
      case DashScreen.zramSwap:
        return ZramSwapScreen(onBack: _back);
      case DashScreen.maliGpu:
        return MaliGpuScreen(onBack: _back);
      case DashScreen.systemColors:
        return SystemColorsScreen(onBack: _back);
      case DashScreen.perAppControls:
        return PerAppControlsScreen(onBack: _back);
      case DashScreen.dexopt:
        return DexOptSchedulerScreen(onBack: _back);
      case DashScreen.conditional:
        return ConditionalStackScreen(onBack: _back);
      case DashScreen.subsystemClocks:
        return SubsystemClocksScreen(onBack: _back);
      case DashScreen.mtkControl:
        return MtkControlScreen(onBack: _back);
      case DashScreen.healthLogs:
        return DiagnosticsLogsScreen(onBack: _back);
      default:
        return _rootPager();
    }
  }

  @override
  Widget build(BuildContext context) {
    final DashScreen current = _screen;
    final DashScreen navRoot = _visualRoot();
    final bool isDark = Theme.of(context).brightness == Brightness.dark;

    return ValueListenableBuilder<DashAppearanceConfig>(
      valueListenable: _appearance,
      builder:
          (BuildContext context, DashAppearanceConfig config, Widget? child) {
            return DashAppearanceScope(
              config: config,
              child: PopScope(
                canPop: current == DashScreen.home,
                onPopInvokedWithResult: (bool didPop, Object? result) {
                  if (!didPop && current != DashScreen.home) {
                    _back();
                  }
                },
                child: Scaffold(
                  backgroundColor: Colors.transparent,
                  extendBody: true,
                  body: Stack(
                    fit: StackFit.expand,
                    children: <Widget>[
                      _DashBackgroundLayer(config: config),
                      SafeArea(
                        bottom: false,
                        child: Stack(
                          fit: StackFit.expand,
                          children: <Widget>[
                            TickerMode(
                              enabled: current.isRoot,
                              child: IgnorePointer(
                                ignoring: !current.isRoot,
                                child: _rootPager(),
                              ),
                            ),
                            AnimatedSwitcher(
                              duration: MediaQuery.disableAnimationsOf(context)
                                  ? Duration.zero
                                  : DashInteractionSettings.motionDuration(320),
                              reverseDuration:
                                  MediaQuery.disableAnimationsOf(context)
                                  ? Duration.zero
                                  : DashInteractionSettings.motionDuration(220),
                              switchInCurve: Curves.linear,
                              switchOutCurve: Curves.linear,
                              transitionBuilder:
                                  (Widget child, Animation<double> animation) {
                                    if (child.key ==
                                        const ValueKey<String>(
                                          'no-detail-overlay',
                                        )) {
                                      return child;
                                    }
                                    return DashDetailTransition(
                                      animation: animation,
                                      previewThrough: true,
                                      forward: !current.isRoot,
                                      active:
                                          child.key ==
                                          ValueKey<DashScreen>(current),
                                      child: DashPredictivePlane(child: child),
                                    );
                                  },
                              child: current.isRoot
                                  ? const SizedBox.shrink(
                                      key: ValueKey<String>(
                                        'no-detail-overlay',
                                      ),
                                    )
                                  : Container(
                                      key: ValueKey<DashScreen>(current),
                                      decoration: BoxDecoration(
                                        color: isDark
                                            ? const Color(0xFF090C11)
                                            : const Color(0xFFF3F6FA),
                                        boxShadow: <BoxShadow>[
                                          BoxShadow(
                                            color: Colors.black.withValues(
                                              alpha: isDark ? 0.50 : 0.12,
                                            ),
                                            blurRadius: 18,
                                            offset: const Offset(-4, 0),
                                          ),
                                        ],
                                      ),
                                      child: Stack(
                                        fit: StackFit.expand,
                                        children: <Widget>[
                                          _DashBackgroundLayer(config: config),
                                          _detailBody(current),
                                        ],
                                      ),
                                    ),
                            ),
                          ],
                        ),
                      ),
                      if (config.fpsMeter)
                        Positioned(
                          top: 0,
                          left: 0,
                          child: DashFpsMeter(accent: config.activeAccent),
                        ),
                    ],
                  ),
                  bottomNavigationBar: Stack(
                    children: <Widget>[
                      Positioned.fill(
                        child: IgnorePointer(
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              gradient: LinearGradient(
                                begin: Alignment.topCenter,
                                end: Alignment.bottomCenter,
                                colors: <Color>[
                                  Theme.of(
                                    context,
                                  ).colorScheme.surface.withValues(alpha: 0),
                                  Theme.of(context).colorScheme.surface
                                      .withValues(alpha: isDark ? 0.74 : 0.86),
                                  Theme.of(context).colorScheme.surface,
                                ],
                                stops: const <double>[0, 0.55, 1],
                              ),
                            ),
                          ),
                        ),
                      ),
                      Padding(
                        padding: const EdgeInsets.only(
                          top: DashBottomLayout.dockFade,
                        ),
                        child: DashBottomBar(
                          controller: _rootController,
                          currentRoot: navRoot,
                          onSelect: _selectRoot,
                          onDragStart: _interruptRootTap,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            );
          },
    );
  }
}

enum DashBackgroundStyle { system, midnight, aurora, custom }

class DashAppearanceConfig {
  const DashAppearanceConfig({
    required this.themePreference,
    required this.backgroundStyle,
    required this.backgroundBlur,
    required this.customPath,
    this.accentIndex = 0,
    this.cardRadius = 22.0,
    this.cardStyle = 0,
    this.heroGlow = true,
    this.coreVisualizerStyle = 0,
    this.fpsMeter = false,
    this.fpsOverlay = false,
    this.fpsOverlayScale = 1.0,
    this.fpsOverlayOpacity = 0.85,
    this.fpsOverlayRadius = 10.0,
    this.fpsOverlayPerGamePosition = true,
    this.fpsOverlayAutoOnly = false,
    this.fpsOverlayAutoPackages = const <String>[],
    this.fpsRecord = false,
    this.fpsAuto = false,
    this.statusNotification = false,
  });

  const DashAppearanceConfig.defaults()
    : themePreference = DashThemePreference.system,
      backgroundStyle = DashBackgroundStyle.system,
      backgroundBlur = 0,
      customPath = '',
      accentIndex = 0,
      cardRadius = 22.0,
      cardStyle = 0,
      heroGlow = true,
      coreVisualizerStyle = 0,
      fpsMeter = false,
      fpsOverlay = false,
      fpsOverlayScale = 1.0,
      fpsOverlayOpacity = 0.85,
      fpsOverlayRadius = 10.0,
      fpsOverlayPerGamePosition = true,
      fpsOverlayAutoOnly = false,
      fpsOverlayAutoPackages = const <String>[],
      fpsRecord = false,
      fpsAuto = false,
      statusNotification = false;

  final DashThemePreference themePreference;
  final DashBackgroundStyle backgroundStyle;
  final double backgroundBlur;
  final String customPath;
  final int accentIndex;
  final double cardRadius;
  final int cardStyle;
  final bool heroGlow;
  final int coreVisualizerStyle;
  final bool fpsMeter;
  final bool fpsOverlay;
  final double fpsOverlayScale;
  final double fpsOverlayOpacity;
  final double fpsOverlayRadius;
  final bool fpsOverlayPerGamePosition;
  /// When true the overlay is visible only while a selected app is in front.
  final bool fpsOverlayAutoOnly;
  final List<String> fpsOverlayAutoPackages;
  final bool fpsRecord;

  /// Automatic recording follows the foreground app instead of the switch.
  final bool fpsAuto;

  /// Prism-style status notification: screen time, deep sleep, battery drain.
  final bool statusNotification;

  static const List<Color> accents = <Color>[
    Color(0xFF59BCFF), // Electric Azure (Default)
    Color(0xFF00E5FF), // Neon Cyan
    Color(0xFF38E598), // Emerald Mint
    Color(0xFFB087FF), // Cyber Violet
    Color(0xFFFFA048), // Hyper Amber
    Color(0xFFFF5376), // Crimson Rose
    Color(0xFFD0D7DE), // Titanium Slate
  ];

  static const List<String> accentNames = <String>[
    'Azure',
    'Cyan',
    'Mint',
    'Violet',
    'Amber',
    'Rose',
    'Titanium',
  ];

  Color get activeAccent => accents[accentIndex.clamp(0, accents.length - 1)];

  DashAppearanceConfig copyWith({
    DashThemePreference? themePreference,
    DashBackgroundStyle? backgroundStyle,
    double? backgroundBlur,
    String? customPath,
    int? accentIndex,
    double? cardRadius,
    int? cardStyle,
    bool? heroGlow,
    int? coreVisualizerStyle,
    bool? fpsMeter,
    bool? fpsOverlay,
    double? fpsOverlayScale,
    double? fpsOverlayOpacity,
    double? fpsOverlayRadius,
    bool? fpsOverlayPerGamePosition,
    bool? fpsOverlayAutoOnly,
    List<String>? fpsOverlayAutoPackages,
    bool? fpsRecord,
    bool? fpsAuto,
    bool? statusNotification,
  }) {
    return DashAppearanceConfig(
      themePreference: themePreference ?? this.themePreference,
      backgroundStyle: backgroundStyle ?? this.backgroundStyle,
      backgroundBlur: backgroundBlur ?? this.backgroundBlur,
      customPath: customPath ?? this.customPath,
      accentIndex: accentIndex ?? this.accentIndex,
      cardRadius: cardRadius ?? this.cardRadius,
      cardStyle: cardStyle ?? this.cardStyle,
      heroGlow: heroGlow ?? this.heroGlow,
      coreVisualizerStyle: coreVisualizerStyle ?? this.coreVisualizerStyle,
      fpsMeter: fpsMeter ?? this.fpsMeter,
      fpsOverlay: fpsOverlay ?? this.fpsOverlay,
      fpsOverlayScale: fpsOverlayScale ?? this.fpsOverlayScale,
      fpsOverlayOpacity: fpsOverlayOpacity ?? this.fpsOverlayOpacity,
      fpsOverlayRadius: fpsOverlayRadius ?? this.fpsOverlayRadius,
      fpsOverlayPerGamePosition:
          fpsOverlayPerGamePosition ?? this.fpsOverlayPerGamePosition,
      fpsOverlayAutoOnly: fpsOverlayAutoOnly ?? this.fpsOverlayAutoOnly,
      fpsOverlayAutoPackages:
          fpsOverlayAutoPackages ?? this.fpsOverlayAutoPackages,
      fpsRecord: fpsRecord ?? this.fpsRecord,
      fpsAuto: fpsAuto ?? this.fpsAuto,
      statusNotification: statusNotification ?? this.statusNotification,
    );
  }

  Map<String, Object> toJson() {
    return <String, Object>{
      'themeMode': themePreference.name,
      'backgroundStyle': backgroundStyle.name,
      'backgroundBlur': backgroundBlur,
      'customPath': customPath,
      'accentIndex': accentIndex,
      'cardRadius': cardRadius,
      'cardStyle': cardStyle,
      'heroGlow': heroGlow,
      'coreVisualizerStyle': coreVisualizerStyle,
      'fpsMeter': fpsMeter,
      'fpsOverlay': fpsOverlay,
      'fpsOverlayScale': fpsOverlayScale,
      'fpsOverlayOpacity': fpsOverlayOpacity,
      'fpsOverlayRadius': fpsOverlayRadius,
      'fpsOverlayPerGamePosition': fpsOverlayPerGamePosition,
      'fpsOverlayAutoOnly': fpsOverlayAutoOnly,
      'fpsOverlayAutoPackages': fpsOverlayAutoPackages,
      'fpsRecord': fpsRecord,
      'fpsAuto': fpsAuto,
      'statusNotification': statusNotification,
    };
  }

  static DashAppearanceConfig fromJson(Object? raw) {
    if (raw is! Map<String, dynamic>) {
      return const DashAppearanceConfig.defaults();
    }

    final DashThemePreference themePreference =
        DashThemeController.preferenceFromName(raw['themeMode']?.toString());

    final String styleName = raw['backgroundStyle']?.toString() ?? 'system';

    final DashBackgroundStyle style = DashBackgroundStyle.values.firstWhere(
      (DashBackgroundStyle value) => value.name == styleName,
      orElse: () => DashBackgroundStyle.system,
    );

    final num? blurRaw = raw['backgroundBlur'] as num?;
    final double blur = (blurRaw?.toDouble() ?? 0).clamp(0.0, 28.0).toDouble();

    final int accentIndex = (raw['accentIndex'] as num?)?.toInt() ?? 0;
    final double cardRadius = (raw['cardRadius'] as num?)?.toDouble() ?? 22.0;
    final int cardStyle = (raw['cardStyle'] as num?)?.toInt() ?? 0;
    final bool heroGlow = raw['heroGlow'] as bool? ?? true;
    final int coreVisualizerStyle =
        (raw['coreVisualizerStyle'] as num?)?.toInt() ?? 0;
    final bool fpsMeter = raw['fpsMeter'] as bool? ?? false;
    final bool fpsOverlay = raw['fpsOverlay'] as bool? ?? false;
    final double fpsOverlayScale =
        ((raw['fpsOverlayScale'] as num?)?.toDouble() ?? 1.0).clamp(0.5, 2.0);
    final double fpsOverlayOpacity =
        ((raw['fpsOverlayOpacity'] as num?)?.toDouble() ?? 0.85).clamp(
          0.2,
          1.0,
        );
    final double fpsOverlayRadius =
        ((raw['fpsOverlayRadius'] as num?)?.toDouble() ?? 10.0).clamp(
          0.0,
          32.0,
        );
    final bool fpsOverlayPerGamePosition =
        raw['fpsOverlayPerGamePosition'] as bool? ?? true;
    final bool fpsOverlayAutoOnly =
        raw['fpsOverlayAutoOnly'] as bool? ?? false;
    final List<String> fpsOverlayAutoPackages =
        (raw['fpsOverlayAutoPackages'] as List?)
            ?.whereType<String>()
            .toList(growable: false) ??
        const <String>[];
    final bool fpsRecord = raw['fpsRecord'] as bool? ?? false;
    final bool fpsAuto = raw['fpsAuto'] as bool? ?? false;
    final bool statusNotification = raw['statusNotification'] as bool? ?? false;

    return DashAppearanceConfig(
      themePreference: themePreference,
      backgroundStyle: style,
      backgroundBlur: blur,
      customPath: raw['customPath']?.toString() ?? '',
      accentIndex: accentIndex,
      cardRadius: cardRadius,
      cardStyle: cardStyle,
      heroGlow: heroGlow,
      coreVisualizerStyle: coreVisualizerStyle,
      fpsMeter: fpsMeter,
      fpsOverlay: fpsOverlay,
      fpsOverlayScale: fpsOverlayScale,
      fpsOverlayOpacity: fpsOverlayOpacity,
      fpsOverlayRadius: fpsOverlayRadius,
      fpsOverlayPerGamePosition: fpsOverlayPerGamePosition,
      fpsOverlayAutoOnly: fpsOverlayAutoOnly,
      fpsOverlayAutoPackages: fpsOverlayAutoPackages,
      fpsRecord: fpsRecord,
      fpsAuto: fpsAuto,
      statusNotification: statusNotification,
    );
  }
}

class DashAppearanceScope extends InheritedWidget {
  const DashAppearanceScope({
    required this.config,
    required super.child,
    super.key,
  });

  final DashAppearanceConfig config;

  static DashAppearanceConfig of(BuildContext context) {
    final DashAppearanceScope? scope = context
        .dependOnInheritedWidgetOfExactType<DashAppearanceScope>();
    return scope?.config ?? const DashAppearanceConfig.defaults();
  }

  @override
  bool updateShouldNotify(DashAppearanceScope oldWidget) {
    return config != oldWidget.config;
  }
}

class _DashBackgroundLayer extends StatelessWidget {
  const _DashBackgroundLayer({required this.config});

  final DashAppearanceConfig config;

  Widget _midnight(BuildContext context) {
    final bool dark = Theme.of(context).brightness == Brightness.dark;

    if (dark) {
      return const Stack(
        fit: StackFit.expand,
        children: <Widget>[
          ColoredBox(color: Color(0xFF05080D)),
          DecoratedBox(
            decoration: BoxDecoration(
              gradient: RadialGradient(
                center: Alignment(-0.82, -0.88),
                radius: 1.08,
                colors: <Color>[
                  Color(0x2E3B82C6),
                  Color(0x141B416A),
                  Color(0x0005080D),
                ],
                stops: <double>[0, 0.47, 1],
              ),
            ),
          ),
          DecoratedBox(
            decoration: BoxDecoration(
              gradient: LinearGradient(
                begin: Alignment.topCenter,
                end: Alignment.bottomCenter,
                colors: <Color>[
                  Color(0x00000000),
                  Color(0x08000000),
                  Color(0x26000000),
                ],
                stops: <double>[0, 0.58, 1],
              ),
            ),
          ),
        ],
      );
    }

    return const Stack(
      fit: StackFit.expand,
      children: <Widget>[
        ColoredBox(color: Color(0xFFF3F6FA)),
        DecoratedBox(
          decoration: BoxDecoration(
            gradient: RadialGradient(
              center: Alignment(-0.78, -0.90),
              radius: 1.14,
              colors: <Color>[
                Color(0x244F8FC7),
                Color(0x10346D9F),
                Color(0x00F3F6FA),
              ],
              stops: <double>[0, 0.48, 1],
            ),
          ),
        ),
        DecoratedBox(
          decoration: BoxDecoration(
            gradient: LinearGradient(
              begin: Alignment.topCenter,
              end: Alignment.bottomCenter,
              colors: <Color>[
                Color(0x00FFFFFF),
                Color(0x10FFFFFF),
                Color(0x2AEEF3F8),
              ],
            ),
          ),
        ),
      ],
    );
  }

  Widget _aurora(BuildContext context) {
    final bool dark = Theme.of(context).brightness == Brightness.dark;

    if (dark) {
      return const Stack(
        fit: StackFit.expand,
        children: <Widget>[
          ColoredBox(color: Color(0xFF060910)),
          DecoratedBox(
            decoration: BoxDecoration(
              gradient: RadialGradient(
                center: Alignment(-0.92, -0.82),
                radius: 1.20,
                colors: <Color>[
                  Color(0x383E87F5),
                  Color(0x162D5DA7),
                  Color(0x00060910),
                ],
                stops: <double>[0, 0.44, 1],
              ),
            ),
          ),
          DecoratedBox(
            decoration: BoxDecoration(
              gradient: RadialGradient(
                center: Alignment(1.02, 0.72),
                radius: 1.12,
                colors: <Color>[
                  Color(0x2A35BE9F),
                  Color(0x12368783),
                  Color(0x00060910),
                ],
                stops: <double>[0, 0.43, 1],
              ),
            ),
          ),
          DecoratedBox(
            decoration: BoxDecoration(
              gradient: RadialGradient(
                center: Alignment(0.68, -0.70),
                radius: 0.92,
                colors: <Color>[Color(0x1E8D65D8), Color(0x00060910)],
              ),
            ),
          ),
        ],
      );
    }

    return const Stack(
      fit: StackFit.expand,
      children: <Widget>[
        ColoredBox(color: Color(0xFFF7F9FC)),
        DecoratedBox(
          decoration: BoxDecoration(
            gradient: RadialGradient(
              center: Alignment(-0.92, -0.82),
              radius: 1.18,
              colors: <Color>[
                Color(0x2A579CF0),
                Color(0x105F8EC4),
                Color(0x00F7F9FC),
              ],
              stops: <double>[0, 0.46, 1],
            ),
          ),
        ),
        DecoratedBox(
          decoration: BoxDecoration(
            gradient: RadialGradient(
              center: Alignment(1.0, 0.72),
              radius: 1.08,
              colors: <Color>[
                Color(0x2439BDA2),
                Color(0x0D65A995),
                Color(0x00F7F9FC),
              ],
              stops: <double>[0, 0.44, 1],
            ),
          ),
        ),
        DecoratedBox(
          decoration: BoxDecoration(
            gradient: RadialGradient(
              center: Alignment(0.65, -0.72),
              radius: 0.88,
              colors: <Color>[Color(0x188B67D3), Color(0x00F7F9FC)],
            ),
          ),
        ),
      ],
    );
  }

  Widget _custom(BuildContext context) {
    if (config.customPath.isEmpty) {
      return _aurora(context);
    }

    return Image.file(
      key: ValueKey<String>('dash-custom-${config.customPath}'),
      File(config.customPath),
      fit: BoxFit.cover,
      filterQuality: FilterQuality.medium,
      gaplessPlayback: true,
      errorBuilder:
          (BuildContext context, Object error, StackTrace? stackTrace) {
            return _aurora(context);
          },
    );
  }

  @override
  Widget build(BuildContext context) {
    final ThemeData theme = Theme.of(context);
    final ColorScheme colors = theme.colorScheme;
    final bool dark = theme.brightness == Brightness.dark;

    Widget visual = dark
        ? const ColoredBox(color: Color(0xFF000000))
        : switch (config.backgroundStyle) {
            DashBackgroundStyle.system => ColoredBox(
              color: theme.scaffoldBackgroundColor,
            ),
            DashBackgroundStyle.midnight => _midnight(context),
            DashBackgroundStyle.aurora => _aurora(context),
            DashBackgroundStyle.custom => _custom(context),
          };

    if (!dark && config.backgroundBlur > 0.05) {
      visual = ClipRect(
        child: ImageFiltered(
          imageFilter: ui.ImageFilter.blur(
            sigmaX: config.backgroundBlur,
            sigmaY: config.backgroundBlur,
            tileMode: TileMode.clamp,
          ),
          child: Transform.scale(scale: 1.06, child: visual),
        ),
      );
    }

    final bool decorated =
        !dark && config.backgroundStyle != DashBackgroundStyle.system;

    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        visual,
        if (decorated)
          IgnorePointer(
            child: DecoratedBox(
              decoration: BoxDecoration(
                gradient: LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: dark
                      ? <Color>[
                          colors.surface.withValues(alpha: 0.09),
                          Colors.transparent,
                          colors.surface.withValues(alpha: 0.16),
                        ]
                      : <Color>[
                          colors.surface.withValues(alpha: 0.20),
                          Colors.white.withValues(alpha: 0.035),
                          colors.surface.withValues(alpha: 0.24),
                        ],
                  stops: const <double>[0, 0.52, 1],
                ),
              ),
            ),
          ),
      ],
    );
  }
}

class _ServiceSettingsCard extends StatefulWidget {
  const _ServiceSettingsCard({required this.onResetAppearance});
  final VoidCallback onResetAppearance;

  @override
  State<_ServiceSettingsCard> createState() => _ServiceSettingsCardState();
}

class _ServiceSettingsCardState extends State<_ServiceSettingsCard> {
  bool _pending = false;
  bool _reset = false;
  String? _message;
  StreamSubscription<DashBackendSnapshot>? _subscription;

  @override
  void initState() {
    super.initState();
    _subscription = DashBackend.instance.snapshots.listen((_) {
      if (!mounted) return;
      final int state = DashBackend.instance.serviceActionState;
      if (_pending && state != 1 && state != 0) {
        if (state == 2 && _reset) {
          widget.onResetAppearance();
          DashInteractionSettings.resetMotion();
          DashInteractionSettings.setHaptics(true);
        }
        setState(() {
          _pending = false;
          _message = state == 2
              ? (_reset
                    ? 'All device controls reset.'
                    : DashBackend.instance.serviceEnabled
                    ? 'Dash Essential enabled.'
                    : 'Dash Essential disabled. Your preferences are saved.')
              : 'Some settings could not be restored. Dash Essential control remains paused. Retry or check backend diagnostics.';
        });
      }
    });
  }

  Future<void> _change({required bool reset, bool enable = false}) async {
    if (_pending) return;
    DashHaptics.tap();
    if (reset || !enable) {
      final DashAppearanceConfig appearance = DashAppearanceScope.of(context);
      final bool confirmed =
          await showDashDialog<bool>(
            context: context,
            builder: (BuildContext context) => DashAppearanceScope(
              config: appearance,
              child: DashServiceConfirmation(
                reset: reset,
                cornerRadius: appearance.cardRadius,
                accent: appearance.activeAccent,
                onConfirmHaptic: DashHaptics.confirm,
                onCancelHaptic: DashHaptics.back,
                surfaceBuilder: (Widget child) => SurfaceCard(
                  padding: const EdgeInsets.all(22),
                  accent: appearance.activeAccent,
                  child: child,
                ),
              ),
            ),
          ) ??
          false;
      if (!confirmed || !mounted) return;
    }
    final DashBackend backend = DashBackend.instance;
    final bool accepted = reset
        ? backend.resetAllSettings()
        : backend.setServiceEnabled(enable);
    setState(() {
      _reset = reset;
      _pending = accepted;
      _message = accepted
          ? null
          : 'Backend unavailable or another operation is in progress.';
    });
  }

  @override
  void dispose() {
    _subscription?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    final DashBackend backend = DashBackend.instance;
    return StreamBuilder<DashBackendSnapshot>(
      stream: backend.snapshots,
      initialData: backend.latest,
      builder: (BuildContext context, AsyncSnapshot<DashBackendSnapshot> snapshot) {
        final Color accent = DashAppearanceScope.of(context).activeAccent;
        final bool connected = snapshot.data?.ready ?? false;
        final bool known = backend.extendedValue(116) >= 0;
        final bool enabled = backend.serviceEnabled;
        final bool busy = _pending || backend.serviceActionState == 1;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            const SectionLabel('Service & reset'),
            const SizedBox(height: 9),
            SurfaceCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Row(
                    children: <Widget>[
                      Icon(
                        Icons.power_settings_new_rounded,
                        color: accent,
                        size: 25,
                      ),
                      const SizedBox(width: 12),
                      const Expanded(
                        child: Text(
                          'Enable Dash Essential',
                          style: TextStyle(
                            fontSize: 15,
                            fontWeight: FontWeight.w700,
                          ),
                        ),
                      ),
                      Switch.adaptive(
                        value: enabled,
                        activeTrackColor: accent,
                        onChanged: connected && known && !busy
                            ? (bool value) =>
                                  _change(reset: false, enable: value)
                            : null,
                      ),
                    ],
                  ),
                  const SizedBox(height: 5),
                  Text(
                    !connected
                        ? 'Connect to the backend to manage device controls.'
                        : !known
                        ? 'Update the backend to use service controls.'
                        : enabled
                        ? 'Device controls are available. Your saved selections are restored after reboot.'
                        : 'Background device control is paused. Open this page to enable it again.',
                    style: TextStyle(
                      fontSize: 12,
                      height: 1.45,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(height: 15),
                  const Divider(height: 1),
                  const SizedBox(height: 13),
                  Row(
                    children: <Widget>[
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: <Widget>[
                            const Text(
                              'Reset all device settings',
                              style: TextStyle(
                                fontSize: 14,
                                fontWeight: FontWeight.w700,
                              ),
                            ),
                            const SizedBox(height: 4),
                            Text(
                              'Restore captured originals and vendor defaults. Clear all saved device overrides.',
                              style: TextStyle(
                                fontSize: 12,
                                height: 1.45,
                                color: colors.onSurfaceVariant,
                              ),
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(width: 12),
                      IconButton.filledTonal(
                        style: IconButton.styleFrom(
                          foregroundColor: accent,
                          backgroundColor: accent.withValues(alpha: 0.12),
                        ),
                        tooltip: 'Reset all device settings',
                        onPressed: connected && known && !busy
                            ? () => _change(reset: true)
                            : null,
                        icon: const Icon(Icons.restart_alt_rounded),
                      ),
                    ],
                  ),
                  if (busy) ...<Widget>[
                    const SizedBox(height: 14),
                    LinearProgressIndicator(color: accent),
                    const SizedBox(height: 7),
                    Text(
                      'Applying service change…',
                      style: TextStyle(
                        fontSize: 12,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ],
                  if (_message != null) ...<Widget>[
                    const SizedBox(height: 12),
                    Text(
                      _message!,
                      style: TextStyle(
                        fontSize: 12,
                        height: 1.45,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ],
                ],
              ),
            ),
          ],
        );
      },
    );
  }
}

class _OverlaySliderRow extends StatelessWidget {
  const _OverlaySliderRow({
    required this.label,
    required this.value,
    required this.min,
    required this.max,
    required this.divisions,
    required this.valueText,
    required this.onChanged,
  });

  final String label;
  final double value;
  final double min;
  final double max;
  final int divisions;
  final String valueText;
  final ValueChanged<double> onChanged;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: <Widget>[
            Flexible(
              child: Text(
                label,
                style: const TextStyle(fontWeight: FontWeight.w700),
              ),
            ),
            const SizedBox(width: 8),
            Flexible(
              child: Text(
                valueText,
                textAlign: TextAlign.end,
                style: TextStyle(color: colors.onSurfaceVariant),
              ),
            ),
          ],
        ),
        Slider(
          value: value,
          min: min,
          max: max,
          divisions: divisions,
          onChanged: onChanged,
        ),
      ],
    );
  }
}

/// One finished backup operation, shown in a result sheet.
class DashBackupResult {
  const DashBackupResult({
    required this.title,
    required this.lines,
    this.shareUri,
  });

  final String title;
  final List<String> lines;

  /// The MediaStore URI of an exported file, present only after an export.
  final String? shareUri;
}

/// Assembles the settings bundle the UI exports: the daemon's durable
/// `hardware` block plus the two UI blocks, under the header the import gate
/// checks before anything reaches the daemon.
Map<String, dynamic> buildBackupBundle({
  required Map<String, dynamic> hardware,
  required Map<String, dynamic> appearance,
  required Map<String, dynamic> interaction,
  required String version,
}) {
  return <String, dynamic>{
    'schema': 1,
    'app': <String, dynamic>{'version': version, 'platform': 'dash'},
    'ui': <String, dynamic>{
      'appearance': appearance,
      'interaction': interaction,
    },
    'hardware': hardware,
  };
}

/// The local half of the import gate, run before any daemon traffic: the
/// schema and platform must be ours, and both payload blocks must be present.
({String? error, DashImportRequest? request}) parseDashImport(String raw) {
  try {
    final Object? decoded = jsonDecode(raw);
    if (decoded is! Map<String, dynamic>) {
      return (
        error: 'This file is not a settings backup.',
        request: null,
      );
    }
    if (decoded['schema'] != 1) {
      return (
        error: 'This backup uses a format Dash Essential cannot read.',
        request: null,
      );
    }
    final Object? app = decoded['app'];
    if (app is! Map<String, dynamic> || app['platform'] != 'dash') {
      return (
        error: 'This backup was made for a different platform.',
        request: null,
      );
    }
    final Object? ui = decoded['ui'];
    final Object? hardware = decoded['hardware'];
    if (ui is! Map<String, dynamic> || hardware is! Map<String, dynamic>) {
      return (error: 'This backup is incomplete.', request: null);
    }
    return (
      error: null,
      request: DashImportRequest(ui: ui, hardware: hardware),
    );
  } catch (_) {
    return (error: 'This backup file could not be read.', request: null);
  }
}

class DashImportRequest {
  const DashImportRequest({required this.ui, required this.hardware});

  final Map<String, dynamic> ui;
  final Map<String, dynamic> hardware;
}

/// Normalizes an imported `customPath` to what this device can still resolve:
/// an existing file or `content://` URI is kept verbatim, anything else is
/// pruned to `''` so the app falls back to its default background. `raw` is
/// trimmed of nothing else — a path is not a setting to be guessed at.
String normalizeCustomPath(String raw, {
  required bool Function(String uri) contentExists,
}) {
  if (raw.isEmpty) {
    return raw;
  }
  if (raw.startsWith('content://')) {
    return contentExists(raw) ? raw : '';
  }
  return File(raw).existsSync() ? raw : '';
}

/// One line of the import result sheet: what a domain did, or why it did not.
String backupDomainLine(String name, Map<String, dynamic> domain) {
  if (domain['ok'] != true) {
    return '$name failed: ${domain['error'] ?? 'unknown error'}';
  }
  final List<dynamic> rejected =
      domain['rejected'] as List<dynamic>? ?? <dynamic>[];
  if (domain['skipped'] == true) {
    return '$name: nothing to apply';
  }
  if (rejected.isEmpty) {
    return '$name: applied';
  }
  final String names = rejected.map((Object? item) => '$item').join(', ');
  return '$name: applied; not supported here: $names';
}

