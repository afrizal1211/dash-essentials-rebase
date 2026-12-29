// The app was one file and every screen was tested through it. Splitting the
// screens into `part` files must not change what they do, so this walks each
// screen that can be built without the Android backend and checks that it
// renders without an exception, in both themes and with large text.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:dash_essential_ui/main.dart';

void main() {
  // Screens that talk to DashBackend only in initState are given the test
  // binding's no-op platform channels, which is what the other screen tests do.
  final Map<String, Widget Function()> pages = <String, Widget Function()>{
    'Home': () => HomeScreen(onOpen: (_) {}, onHubs: () {}, onSupport: () {}),
    'Hubs': () => HubsScreen(onOpen: (_) {}),
    'Support': () => const SupportScreen(),
    'Diagnostics': () => DiagnosticsScreen(onBack: () {}),
    'Charging': () => ChargingScreen(onBack: () {}),
    'CPU': () => CpuControlScreen(onBack: () {}),
    'Resolution': () => ResolutionScreen(onBack: () {}),
    'ZRAM': () => ZramSwapScreen(onBack: () {}),
    'Mali GPU': () => MaliGpuScreen(onBack: () {}),
    'Touch boost': () => TouchBoostScreen(onBack: () {}),
    'Display studio': () => DisplayStudioScreen(onBack: () {}),
    'Advanced configuration': () => AdvancedConfigurationScreen(onBack: () {}),
    'Detail': () => DetailScreen(
      screen: DashScreen.diagnostics,
      icon: Icons.monitor_heart_rounded,
      accent: const Color(0xFF74E6C6),
      subtitle: 'Real-time hardware status',
      onBack: () {},
    ),
    'Settings': () => SettingsScreen(
      config: const DashAppearanceConfig.defaults(),
      onThemePreferenceChanged: (_) {},
      onBackgroundStyleChanged: (_) {},
      onCustomBackgroundSelected: (_) {},
      onBlurChanged: (_) {},
      onBlurChangeEnd: (_) {},
      onHorizontalControlActive: (_) {},
      onResetAppearance: () {},
      onAccentChanged: (_) {},
      onCardRadiusChanged: (_) {},
      onCardStyleChanged: (_) {},
      onHeroGlowChanged: (_) {},
      onCoreVisualizerStyleChanged: (_) {},
      onFpsMeterChanged: (_) {},
      onFpsOverlayChanged: (_) {},
      onFpsOverlayScaleChanged: (_) {},
      onFpsOverlayOpacityChanged: (_) {},
      onFpsOverlayRadiusChanged: (_) {},
      onFpsOverlayPerGamePositionChanged: (_) {},
      onFpsOverlayAutoOnlyChanged: (_) {},
      onFpsOverlayAutoPackagesChanged: (_) {},
      onPickFpsOverlayApps: () {},
      onFpsRecordChanged: (_) {},
      onFpsAutoChanged: (_) {},
      onOpenFpsHistory: () {},
      onStatusNotificationChanged: (_) {},
      onImportAppearance: (_) {},
    ),
  };

  for (final Brightness brightness in Brightness.values) {
    for (final MapEntry<String, Widget Function()> entry in pages.entries) {
      testWidgets('${entry.key} renders and scrolls (${brightness.name})', (
        tester,
      ) async {
        tester.view.physicalSize = const Size(360, 800);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
        final void Function(FlutterErrorDetails)? previous = FlutterError.onError;
        FlutterError.onError = (FlutterErrorDetails details) {
          debugPrint(details.toString());
          previous?.call(details);
        };
        addTearDown(() => FlutterError.onError = previous);
        await tester.pumpWidget(
          MaterialApp(
            theme: ThemeData(brightness: brightness),
            builder: (BuildContext context, Widget? child) => MediaQuery(
              data: MediaQuery.of(
                context,
              ).copyWith(textScaler: const TextScaler.linear(1.3)),
              child: child!,
            ),
            home: Scaffold(body: entry.value()),
          ),
        );
        await tester.pump();
        final Object? error = tester.takeException();
        expect(
          error,
          isNull,
          reason: error is FlutterError
              ? error.diagnostics.map((item) => item.toStringDeep()).join('\n')
              : null,
        );
        // Every screen puts its content in a scrollable; walking to the end
        // catches overflow that only appears below the fold.
        final Finder scrollable = find.byType(Scrollable);
        if (scrollable.evaluate().isNotEmpty) {
          final ScrollableState scroll = tester.state<ScrollableState>(
            scrollable.first,
          );
          scroll.position.jumpTo(scroll.position.maxScrollExtent);
          await tester.pump();
          expect(tester.takeException(), isNull);
        }
        await tester.pumpWidget(const SizedBox());
      });
    }
  }
}
