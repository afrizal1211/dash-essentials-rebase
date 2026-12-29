part of '../main.dart';

class DetailScreen extends StatelessWidget {
  const DetailScreen({
    required this.screen,
    required this.icon,
    required this.accent,
    required this.subtitle,
    required this.onBack,
    super.key,
  });

  final DashScreen screen;
  final IconData icon;
  final Color accent;
  final String subtitle;
  final VoidCallback onBack;

  @override
  Widget build(BuildContext context) {
    return DashScrollPage(
      children: <Widget>[
        DetailHeader(title: screen.title, onBack: onBack),
        const SizedBox(height: 9),
        HeroCard(
          icon: icon,
          accent: accent,
          title: screen.title,
          subtitle: subtitle,
        ),
        const SizedBox(height: 9),
        const SurfaceCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text(
                'Native backend migration',
                style: TextStyle(fontSize: 17, fontWeight: FontWeight.w700),
              ),
              SizedBox(height: 6),
              Text(
                'UI structure is active. Hardware controls remain intentionally disconnected until their Rust daemon/backend path is migrated.',
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class DashScrollPage extends StatefulWidget {
  const DashScrollPage({
    this.children = const <Widget>[],
    this.slivers,
    this.header,
    this.topPadding = 10,
    super.key,
  });

  final List<Widget> children;
  final List<Widget>? slivers;
  final Widget? header;
  final double topPadding;

  @override
  State<DashScrollPage> createState() => _DashScrollPageState();
}

class _DashScrollPageState extends State<DashScrollPage> {
  final ScrollController _scrollController = ScrollController();
  final ValueNotifier<double> _scrollPixels = ValueNotifier<double>(0);
  final ValueNotifier<double> _scrollVelocity = ValueNotifier<double>(0);
  final Stopwatch _scrollClock = Stopwatch()..start();
  int _lastScrollMicros = 0;
  double _lastScrollOffset = 0;
  bool _edgeLatched = false;

  static const double _dashPhysicalWidth = 1280;
  static const double _dashPhysicalHeight = 2772;
  static const double _dashPhysicalCutoutTop = 130;

  @override
  void initState() {
    super.initState();
    _scrollController.addListener(_updateScrollPixels);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      // PageStorage can restore an offset without issuing a scroll event.
      if (mounted && _scrollController.hasClients) {
        _scrollController.position.isScrollingNotifier.addListener(
          _scrollingChanged,
        );
        _updateScrollPixels();
      }
    });
  }

  void _scrollingChanged() {
    if (_scrollController.hasClients &&
        !_scrollController.position.isScrollingNotifier.value) {
      _scrollVelocity.value = 0;
    }
  }

  @override
  void dispose() {
    if (_scrollController.hasClients)
      _scrollController.position.isScrollingNotifier.removeListener(
        _scrollingChanged,
      );
    _scrollController.dispose();
    _scrollPixels.dispose();
    _scrollVelocity.dispose();
    _scrollClock.stop();
    super.dispose();
  }

  double _resolvedTopInset(BuildContext context) {
    final MediaQueryData media = MediaQuery.of(context);

    final double frameworkInset = media.viewPadding.top > media.padding.top
        ? media.viewPadding.top
        : media.padding.top;

    if (frameworkInset > 0.5) {
      return frameworkInset;
    }

    final double dpr = media.devicePixelRatio;
    final double physicalWidth = media.size.width * dpr;
    final double physicalHeight = media.size.height * dpr;

    final bool dashPortrait =
        (physicalWidth - _dashPhysicalWidth).abs() < 8 &&
        (physicalHeight - _dashPhysicalHeight).abs() < 8;

    final bool dashLandscape =
        (physicalWidth - _dashPhysicalHeight).abs() < 8 &&
        (physicalHeight - _dashPhysicalWidth).abs() < 8;

    if ((dashPortrait || dashLandscape) && dpr > 0) {
      return _dashPhysicalCutoutTop / dpr;
    }

    return 24;
  }

  Widget? _firstHeader() {
    if (widget.header != null) {
      return widget.header;
    }

    if (widget.children.isEmpty) {
      return null;
    }

    final Widget first = widget.children.first;

    if (first is DashHeader || first is DetailHeader) {
      return first;
    }

    return null;
  }

  String? _titleOf(Widget? header) {
    if (header is DashHeader) {
      return header.title;
    }

    if (header is DetailHeader) {
      return header.title;
    }

    return null;
  }

  double _titleStartFont(Widget? header) {
    if (header is DashHeader) {
      return header.large ? 28 : 24;
    }

    if (header is DetailHeader) {
      return 23;
    }

    return 18;
  }

  double _titleStartX(Widget? header) {
    if (header is DetailHeader) {
      return 68;
    }

    return 16;
  }

  VoidCallback? _backOf(Widget? header) {
    if (header is DetailHeader) {
      return header.onBack;
    }

    return null;
  }

  Widget _headerPlaceholder(Widget? header) {
    if (header is DashHeader) {
      final double titleHeight = header.large ? 38 : 32;

      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          SizedBox(height: titleHeight),
          const SizedBox(height: 6),
          Text(
            header.subtitle,
            style: TextStyle(
              fontSize: 13.5,
              color: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
          ),
        ],
      );
    }

    if (header is DetailHeader) {
      return const SizedBox(height: 44);
    }

    return const SizedBox.shrink();
  }

  void _updateScrollPixels() {
    if (!_scrollController.hasClients) return;
    final position = _scrollController.position;
    final now = _scrollClock.elapsedMicroseconds;
    final dt = now - _lastScrollMicros;
    if (_lastScrollMicros > 0 && dt > 0) {
      _scrollVelocity.value =
          ((position.pixels - _lastScrollOffset) * 1000000 / dt).clamp(
            -6500.0,
            6500.0,
          );
    }
    _lastScrollMicros = now;
    _lastScrollOffset = position.pixels;
    final outside =
        position.pixels < position.minScrollExtent - 14 ||
        position.pixels > position.maxScrollExtent + 14;
    if (outside && !_edgeLatched) DashHaptics.frequentSegment();
    _edgeLatched = outside;
    final double next = _scrollController.offset.clamp(0.0, 96.0).toDouble();

    if ((_scrollPixels.value - next).abs() > 0.10) {
      _scrollPixels.value = next;
    }
  }

  @override
  Widget build(BuildContext context) {
    final double safeTop = _resolvedTopInset(context);
    final Widget? header = _firstHeader();

    final Widget scrollChild;
    if (widget.slivers != null) {
      scrollChild = CustomScrollView(
        controller: _scrollController,
        primary: false,
        scrollCacheExtent: ScrollCacheExtent.pixels(
          DashMotionViewportScope.scrollCacheExtentOf(context),
        ),
        physics: const DashScrollPhysics(
          parent: AlwaysScrollableScrollPhysics(),
        ),
        slivers: <Widget>[
          SliverPadding(
            padding: EdgeInsets.fromLTRB(
              16,
              safeTop + widget.topPadding,
              16,
              0,
            ),
            sliver: SliverToBoxAdapter(
              child: header == null
                  ? const SizedBox.shrink()
                  : _headerPlaceholder(header),
            ),
          ),
          ...widget.slivers!,
          SliverPadding(
            padding: EdgeInsets.only(
              bottom: DashBottomLayout.contentClearance(context),
            ),
          ),
        ],
      );
    } else {
      final List<Widget> effectiveChildren = header == null
          ? widget.children
          : <Widget>[_headerPlaceholder(header), ...widget.children.skip(1)];

      scrollChild = ListView(
        controller: _scrollController,
        primary: false,
        scrollCacheExtent: ScrollCacheExtent.pixels(
          DashMotionViewportScope.scrollCacheExtentOf(context),
        ),
        physics: const DashScrollPhysics(
          parent: AlwaysScrollableScrollPhysics(),
        ),
        padding: EdgeInsets.fromLTRB(
          16,
          safeTop + widget.topPadding,
          16,
          DashBottomLayout.contentClearance(context),
        ),
        // One page transition is enough. Replaying a spring on every card adds
        // independent opacity layers and makes Back look unsettled.
        children: effectiveChildren,
      );
    }

    final Widget motionChild = DashScrollMotionScope(
      velocity: _scrollVelocity,
      child: scrollChild,
    );
    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        header == null
            ? motionChild
            : ValueListenableBuilder<double>(
                valueListenable: _scrollPixels,
                child: motionChild,
                builder: (BuildContext context, double pixels, Widget? child) {
                  final double morph = Curves.easeInOutCubic.transform(
                    (pixels / 58).clamp(0.0, 1.0).toDouble(),
                  );
                  return DashHeaderHitRegion(
                    key: const ValueKey<String>('dash-header-content-clip'),
                    top:
                        safeTop +
                        (ui.lerpDouble(widget.topPadding + 44, 42, morph) ??
                            42),
                    child: child,
                  );
                },
              ),
        if (header != null)
          Positioned(
            left: 0,
            top: 0,
            right: 0,
            height: safeTop + 58,
            child: ValueListenableBuilder<double>(
              valueListenable: _scrollPixels,
              builder: (BuildContext context, double pixels, Widget? child) {
                return _DashChromaticGlassMorph(
                  scrollPixels: pixels,
                  safeTop: safeTop,
                  title: _titleOf(header)!,
                  startFont: _titleStartFont(header),
                  startX: _titleStartX(header),
                  topPadding: widget.topPadding,
                  onBack: _backOf(header),
                );
              },
            ),
          ),
      ],
    );
  }
}

// Let the header sample scrolling pixels for its glass, while keeping covered
// controls out of touch and accessibility navigation.
class DashHeaderHitRegion extends SingleChildRenderObjectWidget {
  const DashHeaderHitRegion({
    required this.top,
    required super.child,
    super.key,
  });
  final double top;
  @override
  RenderObject createRenderObject(BuildContext context) =>
      _DashHeaderHitBox(top);
  @override
  void updateRenderObject(
    BuildContext context,
    covariant RenderObject renderObject,
  ) => (renderObject as _DashHeaderHitBox).top = top;
}

/// Paint underneath the frosted header, but never let a hidden control receive
/// the header's taps. Clipping the paint here would remove the blur's backdrop.
class _DashHeaderHitBox extends RenderProxyBox {
  _DashHeaderHitBox(this._top);
  double _top;
  double get top => _top;
  set top(double value) {
    if (_top == value) return;
    _top = value;
    markNeedsSemanticsUpdate();
  }

  @override
  Rect? describeSemanticsClip(RenderObject? child) =>
      Rect.fromLTRB(0, top.clamp(0.0, size.height), size.width, size.height);
  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) =>
      position.dy >= top && super.hitTest(result, position: position);
}

class _DashChromaticGlassMorph extends StatelessWidget {
  const _DashChromaticGlassMorph({
    required this.scrollPixels,
    required this.safeTop,
    required this.title,
    required this.startFont,
    required this.startX,
    required this.topPadding,
    required this.onBack,
  });

  final double scrollPixels;
  final double safeTop;
  final String title;
  final double startFont;
  final double startX;
  final double topPadding;
  final VoidCallback? onBack;

  double _clamp01(double value) => value.clamp(0.0, 1.0).toDouble();

  @override
  Widget build(BuildContext context) {
    final ThemeData theme = Theme.of(context);
    final ColorScheme colors = theme.colorScheme;
    final bool dark = theme.brightness == Brightness.dark;

    final double rawMorph = _clamp01(scrollPixels / 58.0);
    final double morph = Curves.easeInOutCubic.transform(rawMorph);

    final double rawGlass = _clamp01((scrollPixels - 7) / 39.0);
    final double glass = Curves.easeOutCubic.transform(rawGlass);

    final double titleFont = ui.lerpDouble(startFont, 17.5, morph) ?? 17.5;

    final double titleX =
        ui.lerpDouble(startX, onBack == null ? 14 : 52, morph) ?? startX;

    final double titleY =
        ui.lerpDouble(safeTop + topPadding, safeTop + 6, morph) ??
        (safeTop + topPadding);

    final double titleWidthRight = onBack == null ? 14 : 12;

    // Preserve frost without the old high-radius sampling cost on each frame.
    const double blurSigma = 14;

    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        if (glass > 0.001)
          Positioned(
            left: 0,
            top: 0,
            right: 0,
            height: safeTop + 42,
            child: IgnorePointer(
              child: ClipRect(
                child: BackdropFilter(
                  filter: ui.ImageFilter.blur(
                    sigmaX: blurSigma,
                    sigmaY: blurSigma,
                    tileMode: TileMode.clamp,
                  ),
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      gradient: LinearGradient(
                        begin: Alignment.topCenter,
                        end: Alignment.bottomCenter,
                        colors: <Color>[
                          (dark ? const Color(0xFF1D2735) : Colors.white)
                              .withValues(alpha: 0.48 * glass),
                          colors.surfaceContainer.withValues(
                            alpha: 0.40 * glass,
                          ),
                          colors.surface.withValues(alpha: 0.28 * glass),
                        ],
                        stops: const <double>[0, 0.58, 1],
                      ),
                      border: Border(
                        bottom: BorderSide(
                          color: colors.outline.withValues(alpha: 0.08 * glass),
                          width: 0.55,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),

        if (glass > 0.001)
          Positioned(
            left: 0,
            right: 0,
            top: safeTop + 34,
            height: 8,
            child: IgnorePointer(
              child: DecoratedBox(
                decoration: BoxDecoration(
                  gradient: LinearGradient(
                    begin: Alignment.topCenter,
                    end: Alignment.bottomCenter,
                    colors: <Color>[
                      colors.primary.withValues(alpha: 0.028 * glass),
                      colors.secondary.withValues(alpha: 0.016 * glass),
                      colors.surface.withValues(alpha: 0),
                    ],
                  ),
                ),
              ),
            ),
          ),

        if (glass > 0.001)
          Positioned(
            left: 18 + (12 * (1 - morph)),
            right: 28 - (10 * morph),
            top: safeTop + 41,
            height: 0.8,
            child: IgnorePointer(
              child: Opacity(
                opacity: 0.15 * glass,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      colors: <Color>[
                        Colors.white.withValues(alpha: 0),
                        colors.primary.withValues(alpha: 0.34),
                        Colors.white.withValues(alpha: dark ? 0.22 : 0.36),
                        colors.secondary.withValues(alpha: 0.24),
                        Colors.white.withValues(alpha: 0),
                      ],
                      stops: const <double>[0, 0.26, 0.48, 0.72, 1],
                    ),
                  ),
                ),
              ),
            ),
          ),

        if (onBack != null)
          Positioned(
            left: ui.lerpDouble(12, 10, morph) ?? 10,
            top:
                ui.lerpDouble(safeTop + topPadding - 2, safeTop + 3, morph) ??
                (safeTop + 3),
            width: ui.lerpDouble(44, 36, morph) ?? 36,
            height: ui.lerpDouble(44, 36, morph) ?? 36,
            child: PressScale(
              onTap: onBack!,
              child: Center(
                child: Icon(
                  Icons.arrow_back_rounded,
                  size: ui.lerpDouble(22, 20, morph) ?? 20,
                  color: colors.onSurface,
                ),
              ),
            ),
          ),

        Positioned(
          left: titleX,
          right: titleWidthRight,
          top: titleY,
          height: ui.lerpDouble(36, 30, morph) ?? 30,
          child: IgnorePointer(
            child: Align(
              alignment: Alignment.centerLeft,
              child: Text(
                title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: titleFont,
                  height: 1,
                  fontWeight: FontWeight.w900,
                  letterSpacing: ui.lerpDouble(-0.85, -0.25, morph),
                  color: colors.onSurface,
                  shadows: glass > 0.15
                      ? <Shadow>[
                          Shadow(
                            color: colors.surface.withValues(
                              alpha: dark ? 0.22 : 0.28,
                            ),
                            blurRadius: 5 * glass,
                          ),
                        ]
                      : null,
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class DashHeader extends StatelessWidget {
  const DashHeader({
    required this.title,
    required this.subtitle,
    this.large = false,
    super.key,
  });

  final String title;
  final String subtitle;
  final bool large;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        Text(
          title,
          style: TextStyle(
            fontSize: large ? 30 : 25,
            fontWeight: FontWeight.w900,
            letterSpacing: large ? -0.85 : -0.5,
          ),
        ),
        const SizedBox(height: 4),
        Text(
          subtitle,
          style: TextStyle(fontSize: 14, color: colors.onSurfaceVariant),
        ),
      ],
    );
  }
}

class DetailHeader extends StatelessWidget {
  const DetailHeader({
    required this.title,
    required this.onBack,
    this.trailing,
    super.key,
  });

  final String title;
  final VoidCallback onBack;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    return Row(
      children: <Widget>[
        PressScale(
          onTap: onBack,
          child: const SizedBox(
            width: 44,
            height: 44,
            child: Icon(Icons.arrow_back_rounded),
          ),
        ),
        const SizedBox(width: 8),
        Expanded(
          child: Text(
            title,
            style: const TextStyle(fontSize: 23, fontWeight: FontWeight.w800),
          ),
        ),
        if (trailing != null) trailing!,
      ],
    );
  }
}

class LiveDashboardHero extends StatelessWidget {
  const LiveDashboardHero({super.key});

  String _displayMode(DashBackendSnapshot snapshot) {
    return switch (snapshot.displayColor) {
      0 => 'Original PRO',
      1 => 'Vivid',
      2 => 'Saturated',
      _ => snapshot.ready ? 'OEM Control' : '—',
    };
  }

  @override
  Widget build(BuildContext context) {
    return _BackendSnapshotBuilder(
      builder: (DashBackendSnapshot snapshot) {
        final ColorScheme colors = Theme.of(context).colorScheme;
        final bool ready = snapshot.controlsAvailable;
        final int onlineCores = _dashOnlineCoreCount(snapshot);
        final int activePerf = snapshot.performanceProfile >= 0
            ? snapshot.performanceProfile
            : 0;
        final String profile = _dashPerformanceLabel(activePerf);
        const String source = 'Active performance profile';
        final String battery = snapshot.batteryCapacity >= 0
            ? '${snapshot.batteryCapacity}%'
            : '—';
        final String temp = snapshot.batteryTempC == null
            ? '—'
            : '${snapshot.batteryTempC!.toStringAsFixed(1)}°C';
        final String touch = _dashTouchLabel(snapshot.touchState);
        final DashAppearanceConfig appearance = DashAppearanceScope.of(context);

        final Color profileAccent = switch (activePerf) {
          2 => const Color(0xFF35C997), // Battery Saver
          1 => const Color(0xFFFFB84D), // Gaming Dynamic
          3 => const Color(0xFFFF5252), // Extreme Beast
          _ => const Color(0xFF4EA8DE), // Stock Balanced
        };

        return Stack(
          children: <Widget>[
            if (appearance.heroGlow)
              Positioned.fill(
                child: Container(
                  margin: const EdgeInsets.all(4),
                  decoration: BoxDecoration(
                    borderRadius: BorderRadius.circular(
                      appearance.cardRadius + 4,
                    ),
                    boxShadow: <BoxShadow>[
                      BoxShadow(
                        color: profileAccent.withValues(alpha: 0.14),
                        blurRadius: 28,
                        spreadRadius: -2,
                      ),
                    ],
                  ),
                ),
              ),
            SurfaceCard(
              padding: const EdgeInsets.fromLTRB(18, 16, 16, 16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Row(
                    children: <Widget>[
                      Text(
                        'DEVICE PULSE',
                        style: TextStyle(
                          fontSize: 10.2,
                          fontWeight: FontWeight.w800,
                          letterSpacing: 1.25,
                          color: colors.onSurfaceVariant,
                        ),
                      ),
                      const Spacer(),
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 8,
                          vertical: 3.5,
                        ),
                        decoration: BoxDecoration(
                          color:
                              (ready
                                      ? const Color(0xFF41C98A)
                                      : colors.onSurfaceVariant)
                                  .withValues(alpha: 0.12),
                          borderRadius: BorderRadius.circular(99),
                          border: Border.all(
                            color:
                                (ready
                                        ? const Color(0xFF41C98A)
                                        : colors.onSurfaceVariant)
                                    .withValues(alpha: 0.28),
                          ),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            Container(
                              width: 6,
                              height: 6,
                              decoration: BoxDecoration(
                                color: ready
                                    ? const Color(0xFF41C98A)
                                    : colors.onSurfaceVariant,
                                shape: BoxShape.circle,
                                boxShadow: ready
                                    ? <BoxShadow>[
                                        BoxShadow(
                                          color: const Color(
                                            0xFF41C98A,
                                          ).withValues(alpha: 0.7),
                                          blurRadius: 6,
                                        ),
                                      ]
                                    : null,
                              ),
                            ),
                            const SizedBox(width: 5),
                            Text(
                              snapshot.serviceStatusBadgeLabel,
                              style: TextStyle(
                                fontSize: 9.5,
                                fontWeight: FontWeight.w800,
                                letterSpacing: 0.6,
                                color: ready
                                    ? const Color(0xFF41C98A)
                                    : colors.onSurfaceVariant,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 12),
                  Text(
                    profile,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      fontSize: 30,
                      height: 0.98,
                      fontWeight: FontWeight.w900,
                      letterSpacing: -0.8,
                    ),
                  ),
                  const SizedBox(height: 6),
                  Row(
                    children: <Widget>[
                      Icon(Icons.tune_rounded, size: 15, color: profileAccent),
                      const SizedBox(width: 6),
                      Expanded(
                        child: Text(
                          source,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 11.4,
                            fontWeight: FontWeight.w600,
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 14),
                  // Dynamic CPU Core Visualizer Bar
                  Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 10,
                      vertical: 7,
                    ),
                    decoration: BoxDecoration(
                      color: colors.surfaceContainer.withValues(alpha: 0.35),
                      borderRadius: BorderRadius.circular(12),
                      border: Border.all(
                        color: colors.outline.withValues(alpha: 0.20),
                      ),
                    ),
                    child: Row(
                      children: <Widget>[
                        Text(
                          'CORES',
                          style: TextStyle(
                            fontSize: 9,
                            fontWeight: FontWeight.w800,
                            letterSpacing: 0.8,
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                        const Spacer(),
                        if (appearance.coreVisualizerStyle == 1) ...<Widget>[
                          for (int cpu = 0; cpu < 8; cpu++)
                            Container(
                              width: 9,
                              height: 9,
                              margin: const EdgeInsets.symmetric(
                                horizontal: 2.5,
                              ),
                              decoration: BoxDecoration(
                                shape: BoxShape.circle,
                                color: snapshot.cpuOnline(cpu)
                                    ? (cpu == 7
                                          ? const Color(0xFFFF8E3C)
                                          : (cpu >= 4
                                                ? const Color(0xFFA066FF)
                                                : const Color(0xFF4EA8DE)))
                                    : const Color(0xFF222222),
                                boxShadow: snapshot.cpuOnline(cpu)
                                    ? <BoxShadow>[
                                        BoxShadow(
                                          color:
                                              (cpu == 7
                                                      ? const Color(0xFFFF8E3C)
                                                      : (cpu >= 4
                                                            ? const Color(
                                                                0xFFA066FF,
                                                              )
                                                            : const Color(
                                                                0xFF4EA8DE,
                                                              )))
                                                  .withValues(alpha: 0.65),
                                          blurRadius: 5,
                                        ),
                                      ]
                                    : null,
                              ),
                            ),
                        ] else if (appearance.coreVisualizerStyle ==
                            2) ...<Widget>[
                          ClipRRect(
                            borderRadius: BorderRadius.circular(99),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: <Widget>[
                                for (int cpu = 0; cpu < 8; cpu++)
                                  Container(
                                    width: 13,
                                    height: 10,
                                    margin: const EdgeInsets.symmetric(
                                      horizontal: 0.5,
                                    ),
                                    color: snapshot.cpuOnline(cpu)
                                        ? (cpu == 7
                                              ? const Color(0xFFFF8E3C)
                                              : (cpu >= 4
                                                    ? const Color(0xFFA066FF)
                                                    : const Color(0xFF4EA8DE)))
                                        : const Color(0xFF222222),
                                  ),
                              ],
                            ),
                          ),
                        ] else ...<Widget>[
                          for (int cpu = 0; cpu < 8; cpu++)
                            Container(
                              width: 8,
                              height: 14,
                              margin: const EdgeInsets.symmetric(
                                horizontal: 2.5,
                              ),
                              decoration: BoxDecoration(
                                color: snapshot.cpuOnline(cpu)
                                    ? (cpu == 7
                                          ? const Color(0xFFFF8E3C)
                                          : (cpu >= 4
                                                ? const Color(0xFFA066FF)
                                                : const Color(0xFF4EA8DE)))
                                    : const Color(0xFF222222),
                                borderRadius: BorderRadius.circular(3),
                                boxShadow: snapshot.cpuOnline(cpu)
                                    ? <BoxShadow>[
                                        BoxShadow(
                                          color:
                                              (cpu == 7
                                                      ? const Color(0xFFFF8E3C)
                                                      : (cpu >= 4
                                                            ? const Color(
                                                                0xFFA066FF,
                                                              )
                                                            : const Color(
                                                                0xFF4EA8DE,
                                                              )))
                                                  .withValues(alpha: 0.45),
                                          blurRadius: 4,
                                        ),
                                      ]
                                    : null,
                              ),
                            ),
                        ],
                      ],
                    ),
                  ),
                  const SizedBox(height: 11),
                  Wrap(
                    spacing: 7,
                    runSpacing: 7,
                    children: <Widget>[
                      _PulseChip(
                        icon: Icons.memory_rounded,
                        label: ready ? '$onlineCores / 8 online' : 'CPU —',
                        accent: const Color(0xFF67C2FF),
                      ),
                      _PulseChip(
                        icon: Icons.palette_rounded,
                        label: _displayMode(snapshot),
                        accent: const Color(0xFFB087FF),
                      ),
                      _PulseChip(
                        icon: Icons.touch_app_rounded,
                        label: 'Touch $touch',
                        accent: const Color(0xFF41C98A),
                      ),
                    ],
                  ),
                  const SizedBox(height: 12),
                  Container(
                    height: 1,
                    color: colors.outline.withValues(alpha: 0.15),
                  ),
                  const SizedBox(height: 11),
                  Row(
                    children: <Widget>[
                      const Icon(
                        Icons.battery_std_rounded,
                        size: 15,
                        color: Color(0xFF41C98A),
                      ),
                      const SizedBox(width: 4),
                      Text(
                        battery,
                        style: const TextStyle(
                          fontSize: 12.5,
                          fontWeight: FontWeight.w800,
                        ),
                      ),
                      const SizedBox(width: 8),
                      Text(
                        '•',
                        style: TextStyle(
                          fontSize: 10,
                          color: colors.onSurfaceVariant,
                        ),
                      ),
                      const SizedBox(width: 8),
                      const Icon(
                        Icons.thermostat_rounded,
                        size: 15,
                        color: Color(0xFF59BCFF),
                      ),
                      const SizedBox(width: 4),
                      Text(
                        temp,
                        style: const TextStyle(
                          fontSize: 12.5,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                      const Spacer(),
                      Text(
                        snapshot.serviceStatusLabel,
                        style: TextStyle(
                          fontSize: 11,
                          fontWeight: FontWeight.w700,
                          color: profileAccent,
                        ),
                      ),
                    ],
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

class _PulseChip extends StatelessWidget {
  const _PulseChip({
    required this.icon,
    required this.label,
    required this.accent,
  });

  final IconData icon;
  final String label;
  final Color accent;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 7),
      decoration: BoxDecoration(
        color: colors.surfaceContainer.withValues(alpha: 0.34),
        borderRadius: BorderRadius.circular(99),
        border: Border.all(color: DashSurfaceLines.inset(colors)),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Icon(icon, size: 14, color: accent),
          const SizedBox(width: 5),
          Text(
            label,
            style: const TextStyle(fontSize: 10.5, fontWeight: FontWeight.w700),
          ),
        ],
      ),
    );
  }
}

class HeroCard extends StatelessWidget {
  const HeroCard({
    required this.icon,
    required this.accent,
    required this.title,
    required this.subtitle,
    this.leading,
    super.key,
  });

  final IconData icon;
  final Color accent;
  final String title;
  final String subtitle;
  final Widget? leading;

  @override
  Widget build(BuildContext context) {
    final bool dark = Theme.of(context).brightness == Brightness.dark;
    final ColorScheme colors = Theme.of(context).colorScheme;

    return Container(
      width: double.infinity,
      padding: const EdgeInsets.fromLTRB(15, 15, 15, 14),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(24),
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: <Color>[
            Color.alphaBlend(
              accent.withValues(alpha: dark ? 0.20 : 0.12),
              colors.surface,
            ),
            colors.surface,
            Color.alphaBlend(
              colors.secondary.withValues(alpha: dark ? 0.05 : 0.03),
              colors.surface,
            ),
          ],
          stops: const <double>[0, 0.60, 1],
        ),
        border: Border.all(color: accent.withValues(alpha: 0.23)),
        boxShadow: <BoxShadow>[
          BoxShadow(
            color: accent.withValues(alpha: 0.10),
            blurRadius: 24,
            spreadRadius: -7,
            offset: const Offset(0, 10),
          ),
        ],
      ),
      child: Row(
        children: <Widget>[
          leading ?? IconTile(icon: icon, accent: accent, size: 54),
          const SizedBox(width: 13),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Text(
                  title,
                  style: const TextStyle(
                    fontSize: 18.5,
                    fontWeight: FontWeight.w800,
                    letterSpacing: -0.25,
                  ),
                ),
                const SizedBox(height: 4),
                Text(
                  subtitle,
                  style: TextStyle(
                    height: 1.25,
                    fontSize: 12.3,
                    color: colors.onSurfaceVariant,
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

class GithubIcon extends StatelessWidget {
  const GithubIcon({required this.color, this.size = 23, super.key});

  final Color color;
  final double size;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: size,
      height: size,
      child: CustomPaint(painter: _GithubPainter(color: color)),
    );
  }
}

class _GithubPainter extends CustomPainter {
  const _GithubPainter({required this.color});

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final Paint paint = Paint()
      ..color = color
      ..style = PaintingStyle.fill;

    final double scale = size.width / 16.0;
    canvas.save();
    canvas.scale(scale, scale);

    final Path path = Path();
    path.moveTo(8, 0);
    path.cubicTo(3.58, 0, 0, 3.58, 0, 8);
    path.cubicTo(0, 11.54, 2.29, 14.53, 5.47, 15.59);
    path.cubicTo(5.87, 15.66, 6.02, 15.42, 6.02, 15.21);
    path.cubicTo(6.02, 15.02, 6.01, 14.39, 6.01, 13.72);
    path.cubicTo(4, 14.09, 3.48, 13.23, 3.32, 12.78);
    path.cubicTo(3.23, 12.55, 2.84, 11.84, 2.5, 11.65);
    path.cubicTo(2.22, 11.5, 1.82, 11.13, 2.49, 11.12);
    path.cubicTo(3.12, 11.11, 3.57, 11.7, 3.72, 11.94);
    path.cubicTo(4.44, 13.15, 5.59, 12.81, 6.05, 12.6);
    path.cubicTo(6.12, 12.08, 6.33, 11.73, 6.56, 11.53);
    path.cubicTo(4.78, 11.33, 2.92, 10.64, 2.92, 7.58);
    path.cubicTo(2.92, 6.71, 3.23, 5.99, 3.74, 5.43);
    path.cubicTo(3.66, 5.23, 3.38, 4.41, 3.82, 3.31);
    path.cubicTo(3.82, 3.31, 4.49, 3.1, 6.02, 4.13);
    path.cubicTo(6.66, 3.95, 7.34, 3.86, 8.02, 3.86);
    path.cubicTo(8.7, 3.86, 9.38, 3.95, 10.02, 4.13);
    path.cubicTo(11.55, 3.1, 12.22, 3.31, 12.22, 3.31);
    path.cubicTo(12.66, 4.41, 12.38, 5.23, 12.3, 5.43);
    path.cubicTo(12.81, 5.99, 13.12, 6.71, 13.12, 7.58);
    path.cubicTo(13.12, 10.65, 11.25, 11.33, 9.47, 11.53);
    path.cubicTo(9.76, 11.78, 10.01, 12.26, 10.01, 13.01);
    path.cubicTo(10.01, 14.08, 10, 14.94, 10, 15.21);
    path.cubicTo(10, 15.42, 10.15, 15.67, 10.55, 15.59);
    path.cubicTo(13.71, 14.53, 16, 11.54, 16, 8);
    path.cubicTo(16, 3.58, 12.42, 0, 8, 0);
    path.close();

    canvas.drawPath(path, paint);
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _GithubPainter oldDelegate) =>
      oldDelegate.color != color;
}

class FeatureCard extends StatelessWidget {
  const FeatureCard({
    required this.title,
    required this.subtitle,
    required this.accent,
    required this.onTap,
    this.icon,
    this.customIcon,
    super.key,
  });

  final String title;
  final String subtitle;
  final IconData? icon;
  final Widget? customIcon;
  final Color accent;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return PressScale(
      onTap: onTap,
      child: SurfaceCard(
        padding: const EdgeInsets.fromLTRB(14, 12, 13, 12),
        child: Row(
          children: <Widget>[
            IconTile(icon: icon, child: customIcon, accent: accent, size: 46),
            const SizedBox(width: 12),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Text(
                    title,
                    style: const TextStyle(
                      fontSize: 15.5,
                      fontWeight: FontWeight.w700,
                      letterSpacing: -0.15,
                    ),
                  ),
                  const SizedBox(height: 3),
                  Text(
                    subtitle,
                    style: TextStyle(
                      fontSize: 12,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 8),
            Container(
              width: 31,
              height: 31,
              decoration: BoxDecoration(
                color: accent.withValues(alpha: 0.075),
                borderRadius: BorderRadius.circular(11),
              ),
              child: Icon(
                Icons.arrow_forward_ios_rounded,
                size: 13,
                color: accent,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class HubRow extends StatelessWidget {
  const HubRow({
    required this.title,
    required this.subtitle,
    required this.icon,
    required this.accent,
    required this.onTap,
    super.key,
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
        padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 6),
        decoration: BoxDecoration(borderRadius: BorderRadius.circular(17)),
        child: Row(
          children: <Widget>[
            IconTile(icon: icon, accent: accent, size: 42),
            const SizedBox(width: 11),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Text(
                    title,
                    style: const TextStyle(
                      fontSize: 14,
                      fontWeight: FontWeight.w700,
                    ),
                  ),
                  const SizedBox(height: 2),
                  Text(
                    subtitle,
                    style: TextStyle(
                      fontSize: 11.5,
                      height: 1.35,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
            Icon(
              Icons.chevron_right_rounded,
              size: 19,
              color: colors.onSurfaceVariant.withValues(alpha: 0.72),
            ),
          ],
        ),
      ),
    );
  }
}

class SurfaceCard extends StatelessWidget {
  const SurfaceCard({
    required this.child,
    this.padding = const EdgeInsets.all(14),
    this.accent,
    super.key,
  });

  final Widget child;
  final EdgeInsetsGeometry padding;
  final Color? accent;

  @override
  Widget build(BuildContext context) {
    final ThemeData theme = Theme.of(context);
    final bool dark = theme.brightness == Brightness.dark;
    final ColorScheme colors = theme.colorScheme;
    final DashAppearanceConfig config = DashAppearanceScope.of(context);
    final Color activeAccent = accent ?? config.activeAccent;
    final double radius = config.cardRadius;

    final BoxDecoration decoration = switch (config.cardStyle) {
      1 => BoxDecoration(
        // Frosted Glass
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: <Color>[
            colors.surface.withValues(alpha: dark ? 0.68 : 0.80),
            Color.alphaBlend(
              activeAccent.withValues(alpha: dark ? 0.075 : 0.045),
              colors.surface.withValues(alpha: dark ? 0.64 : 0.76),
            ),
            colors.surface.withValues(alpha: dark ? 0.48 : 0.66),
          ],
          stops: const <double>[0, 0.56, 1],
        ),
        borderRadius: BorderRadius.circular(radius),
        border: Border.all(color: DashSurfaceLines.border(colors), width: 0.85),
        boxShadow: <BoxShadow>[
          BoxShadow(
            color: dark
                ? Colors.black.withValues(alpha: 0.24)
                : const Color(0x1A0C2943),
            blurRadius: 24,
            spreadRadius: -8,
            offset: const Offset(0, 11),
          ),
        ],
      ),
      2 => BoxDecoration(
        // Neon Ambient Edge
        color: dark ? const Color(0xFF000000) : null,
        gradient: dark
            ? null
            : const LinearGradient(
                begin: Alignment.topLeft,
                end: Alignment.bottomRight,
                colors: <Color>[Color(0xFFFFFFFF), Color(0xFFF7FAFE)],
              ),
        borderRadius: BorderRadius.circular(radius),
        border: Border.all(
          color: dark
              ? activeAccent.withValues(alpha: 0.45)
              : activeAccent.withValues(alpha: 0.35),
          width: 1.1,
        ),
        boxShadow: <BoxShadow>[
          BoxShadow(
            color: activeAccent.withValues(alpha: dark ? 0.10 : 0.06),
            blurRadius: 14,
            spreadRadius: 0.5,
          ),
        ],
      ),
      3 => BoxDecoration(
        // Minimal Slate
        color: dark ? const Color(0xFF101419) : const Color(0xFFF0F4F8),
        borderRadius: BorderRadius.circular(radius),
        border: Border.all(color: DashSurfaceLines.border(colors)),
        boxShadow: dark
            ? const <BoxShadow>[]
            : const <BoxShadow>[
                BoxShadow(
                  color: Color(0x140C2943),
                  blurRadius: 18,
                  offset: Offset(0, 7),
                ),
              ],
      ),
      _ => BoxDecoration(
        // AMOLED Deep (Default)
        color: dark ? const Color(0xFF000000) : null,
        gradient: dark
            ? null
            : const LinearGradient(
                begin: Alignment.topLeft,
                end: Alignment.bottomRight,
                colors: <Color>[Color(0xFFFFFFFF), Color(0xFFF7FAFE)],
              ),
        borderRadius: BorderRadius.circular(radius),
        border: Border.all(color: DashSurfaceLines.border(colors)),
        boxShadow: dark
            ? const <BoxShadow>[]
            : const <BoxShadow>[
                BoxShadow(
                  color: Color(0x140C2943),
                  blurRadius: 18,
                  offset: Offset(0, 7),
                ),
              ],
      ),
    };

    final Widget card = Container(
      width: double.infinity,
      padding: padding,
      decoration: decoration,
      // A transparent Material sits inside the decoration so a ListTile in a
      // card paints its ink on the card itself instead of asserting that the
      // decorated box would hide it. The surface color is not painted twice.
      child: Material(type: MaterialType.transparency, child: child),
    );

    return card;
  }
}

class IconTile extends StatelessWidget {
  const IconTile({
    required this.accent,
    this.icon,
    this.child,
    this.size = 46,
    super.key,
  });

  final IconData? icon;
  final Widget? child;
  final Color accent;
  final double size;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;

    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: <Color>[
            Color.alphaBlend(accent.withValues(alpha: 0.30), colors.surface),
            Color.alphaBlend(accent.withValues(alpha: 0.12), colors.surface),
          ],
        ),
        borderRadius: BorderRadius.circular(size * 0.30),
        border: Border.all(color: accent.withValues(alpha: 0.32), width: 0.85),
        boxShadow: <BoxShadow>[
          BoxShadow(
            color: Colors.black.withValues(alpha: 0.045),
            blurRadius: 10,
            spreadRadius: -6,
            offset: const Offset(0, 4),
          ),
        ],
      ),
      alignment: Alignment.center,
      child:
          child ??
          (icon != null
              ? Icon(icon, color: accent, size: size * 0.49)
              : const SizedBox.shrink()),
    );
  }
}

class SummaryChip extends StatelessWidget {
  const SummaryChip({
    required this.title,
    required this.subtitle,
    required this.accent,
    this.onTap,
    super.key,
  });

  final String title;
  final String subtitle;
  final Color accent;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final ThemeData theme = Theme.of(context);
    final ColorScheme colors = theme.colorScheme;
    final bool dark = theme.brightness == Brightness.dark;

    Widget chip = Container(
      constraints: const BoxConstraints(minHeight: 58),
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
      decoration: BoxDecoration(
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: <Color>[
            colors.surface.withValues(alpha: dark ? 0.74 : 0.94),
            accent.withValues(alpha: dark ? 0.055 : 0.035),
          ],
        ),
        borderRadius: BorderRadius.circular(16),
        border: Border.all(
          color: colors.outline.withValues(alpha: dark ? 0.58 : 0.44),
          width: 0.7,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisAlignment: MainAxisAlignment.center,
        children: <Widget>[
          Text(
            title,
            maxLines: 1,
            style: TextStyle(
              fontSize: 10,
              fontWeight: FontWeight.w700,
              color: accent,
            ),
          ),
          const SizedBox(height: 3),
          Text(
            subtitle,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(fontSize: 12.2, fontWeight: FontWeight.w700),
          ),
        ],
      ),
    );

    if (onTap != null) {
      chip = PressScale(onTap: onTap, child: chip);
    }

    return chip;
  }
}

class StatusPill extends StatelessWidget {
  const StatusPill({required this.label, required this.accent, super.key});

  final String label;
  final Color accent;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
      decoration: BoxDecoration(
        color: accent.withValues(alpha: 0.12),
        borderRadius: BorderRadius.circular(999),
      ),
      child: Text(
        label,
        style: TextStyle(
          color: accent,
          fontSize: 10,
          fontWeight: FontWeight.w800,
          letterSpacing: 0.5,
        ),
      ),
    );
  }
}

class SectionLabel extends StatelessWidget {
  const SectionLabel(this.label, {super.key});

  final String label;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(left: 2),
      child: Text(
        label.toUpperCase(),
        style: TextStyle(
          fontSize: 10.5,
          fontWeight: FontWeight.w800,
          letterSpacing: 0.82,
          color: Theme.of(
            context,
          ).colorScheme.onSurfaceVariant.withValues(alpha: 0.78),
        ),
      ),
    );
  }
}

class DashHaptics {
  const DashHaptics._();

  static final DashBackend _backend = DashBackend.instance;

  static void _send(int kind) {
    if (!DashInteractionSettings.hapticsEnabled) return;
    _backend.haptic(kind);
  }

  static void tap() => _send(1);
  static void context() => _send(2);
  static void toggle(bool enabled) => _send(enabled ? 3 : 4);
  static void segment() => _send(5);
  static void frequentSegment() => _send(6);
  static void confirm() => _send(7);
  static void reject() => _send(8);
  static void back() => _send(9);

  static ValueChanged<bool>? toggleCallback(ValueChanged<bool>? callback) {
    if (callback == null) return null;
    return (bool enabled) {
      toggle(enabled);
      callback(enabled);
    };
  }
}

class DashInteractionSettings {
  const DashInteractionSettings._();

  static const int _motionModelVersion = 6;

  static final ValueNotifier<int> revision = ValueNotifier<int>(0);

  static double motionSpeed = 1.00;
  static bool hapticsEnabled = true;
  static bool _loaded = false;

  static File get _file {
    final Directory parent = Directory.systemTemp.parent;

    return File('${parent.path}/files/dash-interaction.json');
  }

  static double get motionProgress {
    return ((motionSpeed.clamp(0.75, 1.35) - 0.75) / 0.60).toDouble();
  }

  static String get motionLabel {
    if (motionSpeed < 0.90) return 'Relaxed and cinematic';
    if (motionSpeed > 1.15) return 'Direct and responsive';
    return 'Balanced and fluid';
  }

  static double _mix(double relaxed, double direct) {
    return relaxed + (direct - relaxed) * motionProgress;
  }

  static Curve get pressCurve =>
      Cubic(_mix(0.16, 0.28), _mix(1.00, 0.00), _mix(0.30, 0.18), 1.00);

  static Curve get transitionCurve =>
      Cubic(_mix(0.16, 0.26), _mix(1.00, 0.00), _mix(0.30, 0.16), 1.00);

  static double get pressScale => _mix(0.985, 0.965);

  static double get pressOpacity => _mix(0.975, 0.935);

  static double get detailSlideDistance => _mix(0.035, 0.065);

  static double get pageScale => _mix(0.985, 0.992);

  static SpringDescription get interactionSpring =>
      SpringDescription.withDampingRatio(
        mass: 0.8,
        stiffness: _mix(430, 560),
        ratio: 0.78,
      );

  static Duration motionDuration(int baseMilliseconds) {
    final double speed = motionSpeed.clamp(0.75, 1.35).toDouble();
    final int milliseconds = (baseMilliseconds / speed).round().clamp(70, 900);

    return Duration(milliseconds: milliseconds);
  }

  static Future<void> load() async {
    if (_loaded) {
      return;
    }

    _loaded = true;

    try {
      final File file = _file;

      if (!await file.exists()) {
        revision.value += 1;
        return;
      }

      final Object? decoded = jsonDecode(await file.readAsString());

      if (decoded is! Map<String, dynamic>) {
        revision.value += 1;
        return;
      }

      final int version = (decoded['motionModelVersion'] as num?)?.toInt() ?? 0;

      if (version >= _motionModelVersion) {
        final num? raw = decoded['motionSpeed'] as num?;
        motionSpeed = (raw?.toDouble() ?? 1.00).clamp(0.75, 1.35).toDouble();
      } else {
        motionSpeed = 1.00;
      }

      final Object? hapticRaw = decoded['hapticsEnabled'];

      if (hapticRaw is bool) {
        hapticsEnabled = hapticRaw;
      }

      revision.value += 1;

      if (version != _motionModelVersion) {
        await _persist();
      }
    } catch (_) {
      revision.value += 1;
    }
  }

  static void previewMotionSpeed(double value) {
    motionSpeed = value.clamp(0.75, 1.35).toDouble();
  }

  static Future<void> commitMotionSpeed(double value) async {
    previewMotionSpeed(value);
    revision.value += 1;
    await _persist();
  }

  static Future<void> resetMotion() async {
    motionSpeed = 1.00;
    revision.value += 1;
    await _persist();
  }

  static Future<void> setHaptics(bool enabled) async {
    hapticsEnabled = enabled;
    revision.value += 1;
    await _persist();
  }

  /// Replaces both settings from an import. Import replaces everything, and
  /// marking `_loaded` keeps a later `load()` from overwriting the replacement
  /// with whatever file the boot gate had already read.
  static Future<void> replace({
    double motionSpeed = 1.00,
    bool haptics = true,
  }) async {
    previewMotionSpeed(motionSpeed);
    hapticsEnabled = haptics;
    _loaded = true;
    revision.value += 1;
    await _persist();
  }

  /// The persisted shape of both settings, shared by `_persist` and export.
  static Map<String, Object> toJson() {
    return <String, Object>{
      'motionModelVersion': _motionModelVersion,
      'motionSpeed': motionSpeed,
      'hapticsEnabled': hapticsEnabled,
    };
  }

  static Future<void> _persist() async {
    try {
      final File file = _file;

      await file.parent.create(recursive: true);

      await file.writeAsString(
        jsonEncode(toJson()),
        flush: false,
      );
    } catch (_) {}
  }
}

class PressScale extends StatefulWidget {
  const PressScale({
    required this.child,
    this.onTap,
    this.enableHaptics = true,
    this.enableLight = true,
    super.key,
  });

  final Widget child;
  final VoidCallback? onTap;
  final bool enableHaptics;
  final bool enableLight;

  @override
  State<PressScale> createState() => _PressScaleState();
}

class _PressScaleState extends State<PressScale>
    with SingleTickerProviderStateMixin {
  Offset _pressPoint = Offset.zero;
  final GlobalKey<DashTouchLightState> _lightKey =
      GlobalKey<DashTouchLightState>();
  late final AnimationController _depth;
  @override
  void initState() {
    super.initState();
    _depth = AnimationController.unbounded(vsync: this, value: 0);
  }

  void _press(TapDownDetails details) {
    if (MediaQuery.disableAnimationsOf(context)) return;
    final size = context.size;
    if (size != null && size.width > 0 && size.height > 0) {
      setState(
        () => _pressPoint = Offset(
          (details.localPosition.dx / size.width * 2 - 1).clamp(-1.0, 1.0),
          (details.localPosition.dy / size.height * 2 - 1).clamp(-1.0, 1.0),
        ),
      );
    }
    _depth.animateWith(
      SpringSimulation(
        DashInteractionSettings.interactionSpring,
        _depth.value,
        1,
        _depth.velocity.clamp(-4.0, 4.0) + 5,
      ),
    );
  }

  void _release() {
    _lightKey.currentState?.cancel();
    if (MediaQuery.disableAnimationsOf(context)) {
      _depth.value = 0;
      return;
    }
    final double start = _depth.value;
    _depth.animateWith(
      SpringSimulation(
        DashInteractionSettings.interactionSpring,
        start,
        0,
        _depth.velocity.clamp(-4.0, 4.0),
      ),
    );
  }

  @override
  void dispose() {
    _depth.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (widget.onTap == null) {
      return widget.child;
    }

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTapDown: _press,
      onTapCancel: _release,
      onTapUp: (_) {
        _release();
        if (widget.enableHaptics) DashHaptics.tap();
        widget.onTap?.call();
      },
      child: AnimatedBuilder(
        animation: _depth,
        child: widget.enableLight
            ? DashTouchLight(
                key: _lightKey,
                enabled: widget.enableLight,
                accent: DashAppearanceScope.of(context).activeAccent,
                radius: DashAppearanceScope.of(context).cardRadius,
                child: widget.child,
              )
            : widget.child,
        builder: (BuildContext context, Widget? child) {
          final double depth = MediaQuery.disableAnimationsOf(context)
              ? 0
              : _depth.value.clamp(-0.08, 1.04).toDouble();
          final double scale = ui.lerpDouble(
            1,
            DashInteractionSettings.pressScale,
            depth,
          )!;
          final double opacity = ui
              .lerpDouble(
                1,
                DashInteractionSettings.pressOpacity,
                depth.clamp(0, 1).toDouble(),
              )!
              .clamp(0, 1)
              .toDouble();

          return Transform.scale(
            scale: scale,
            child: Transform(
              alignment: Alignment.center,
              transform: Matrix4.identity()
                ..setEntry(3, 2, 0.001)
                ..rotateX(-_pressPoint.dy * depth * 0.006)
                ..rotateY(_pressPoint.dx * depth * 0.006),
              child: Opacity(opacity: opacity, child: child),
            ),
          );
        },
      ),
    );
  }
}

class DashBottomBar extends StatefulWidget {
  const DashBottomBar({
    required this.controller,
    required this.currentRoot,
    required this.onSelect,
    this.onDragStart,
    super.key,
  });

  final PageController controller;
  final DashScreen currentRoot;
  final ValueChanged<DashScreen> onSelect;
  final VoidCallback? onDragStart;

  @override
  State<DashBottomBar> createState() => _DashBottomBarState();
}

class _DashBottomBarState extends State<DashBottomBar>
    with SingleTickerProviderStateMixin {
  late final AnimationController _elasticity = AnimationController.unbounded(
    vsync: this,
    value: 0,
  );

  double _dragPage = 0;
  Drag? _dockDrag;
  int? _lastDragIndex;
  bool _dragging = false;

  static const List<DashScreen> _screens = <DashScreen>[
    DashScreen.home,
    DashScreen.hubs,
    DashScreen.support,
    DashScreen.settings,
  ];

  static const List<String> _labels = <String>[
    'Home',
    'Hubs',
    'Support',
    'Settings',
  ];

  static const List<IconData> _icons = <IconData>[
    Icons.home_rounded,
    Icons.grid_view_rounded,
    Icons.favorite_rounded,
    Icons.settings_rounded,
  ];

  static const List<Color> _sectionColors = <Color>[
    Color(0xFF2563EB), // Home: Electric Azure
    Color(0xFF10B981), // Hubs: Vivid Emerald
    Color(0xFFF43F5E), // Support: Neon Rose
    Color(0xFF8B5CF6), // Settings: Cyber Violet
  ];

  int _selectedIndex() {
    final int index = _screens.indexOf(widget.currentRoot);
    return index < 0 ? 0 : index;
  }

  double _pageForPosition(double dx, double width) {
    final double itemWidth = width / _screens.length;
    return ((dx / itemWidth) - 0.5)
        .clamp(0.0, _screens.length - 1.0)
        .toDouble();
  }

  void _beginDrag(double dx, double width) {
    widget.onDragStart?.call();
    if (!widget.controller.hasClients) return;
    _dragging = true;
    _lastDragIndex = null;
    _elasticity
      ..stop()
      ..value = 0;
    DashHaptics.segment();
    // Keep one real drag activity alive until release. jumpTo() starts a
    // ballistic page snap after EVERY update, fighting a stationary finger.
    _dockDrag = widget.controller.position.drag(
      DragStartDetails(localPosition: Offset(dx, 0)),
      () => _dockDrag = null,
    );
    _updateDrag(dx, width, 0);
  }

  void _updateDrag(double dx, double width, double delta) {
    if (!widget.controller.hasClients) {
      return;
    }

    final double page = _pageForPosition(dx, width);
    final int index = page.round().clamp(0, _screens.length - 1);
    final ScrollPosition position = widget.controller.position;
    final double pixels = (page * position.viewportDimension)
        .clamp(position.minScrollExtent, position.maxScrollExtent)
        .toDouble();

    _dragPage = page;
    final double targetElasticity = (delta / 13).clamp(-1.0, 1.0).toDouble();
    if (MediaQuery.disableAnimationsOf(context)) {
      _elasticity.value = 0;
    } else {
      // Ease the decorative stretch, never the finger-owned page position.
      _elasticity.animateTo(
        targetElasticity,
        duration: const Duration(milliseconds: 90),
        curve: Curves.easeOutCubic,
      );
    }
    final reversed =
        position.axisDirection == AxisDirection.left ||
        position.axisDirection == AxisDirection.up;
    final offset = (position.pixels - pixels) * (reversed ? -1 : 1);
    _dockDrag?.update(
      DragUpdateDetails(
        delta: Offset(offset, 0),
        primaryDelta: offset,
        globalPosition: Offset(dx, 0),
      ),
    );

    if (_lastDragIndex != index) {
      if (_lastDragIndex != null) {
        DashHaptics.frequentSegment();
      }
      _lastDragIndex = index;
    }
  }

  void _settleDrag([double velocity = 0, double width = 1]) {
    if (!_dragging) {
      return;
    }

    final double projected =
        _dragPage +
        (velocity / (width / _screens.length) * 0.06).clamp(-0.5, 0.5);
    final int target = projected.round().clamp(0, _screens.length - 1);
    _dragging = false;
    _lastDragIndex = null;
    if (MediaQuery.disableAnimationsOf(context)) {
      _elasticity.value = 0;
    } else {
      _elasticity.animateWith(
        SpringSimulation(
          const SpringDescription(mass: 1, stiffness: 360, damping: 26),
          _elasticity.value,
          0,
          -_elasticity.value * 0.8,
        ),
      );
    }
    DashHaptics.confirm();
    // onSelect replaces the drag activity with exactly one target animation;
    // cancelling it first would start a second, competing ballistic snap.
    widget.onSelect(_screens[target]);
  }

  @override
  void dispose() {
    _dockDrag?.cancel();
    _elasticity.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ThemeData theme = Theme.of(context);
    final ColorScheme colors = theme.colorScheme;
    final bool dark = theme.brightness == Brightness.dark;

    return Padding(
      // Keep an actual gap above both gesture and three-button navigation.
      // SafeArea.minimum uses max(), rather than adding this floating gap.
      padding: EdgeInsets.fromLTRB(
        10 + MediaQuery.viewPaddingOf(context).left,
        0,
        10 + MediaQuery.viewPaddingOf(context).right,
        DashBottomLayout.navigationClearance(context) +
            DashBottomLayout.dockGap,
      ),
      child: RepaintBoundary(
        child: Container(
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(22),
            boxShadow: <BoxShadow>[
              BoxShadow(
                color: Colors.black.withValues(alpha: dark ? 0.34 : 0.16),
                blurRadius: 30,
                spreadRadius: -10,
                offset: const Offset(0, 11),
              ),
              BoxShadow(
                color: colors.primary.withValues(alpha: dark ? 0.06 : 0.04),
                blurRadius: 18,
                spreadRadius: -10,
                offset: const Offset(0, 3),
              ),
            ],
          ),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(22),
            child: BackdropFilter(
              filter: ui.ImageFilter.blur(
                sigmaX: 12,
                sigmaY: 12,
                tileMode: TileMode.clamp,
              ),
              child: DashTouchLight(
                accent: _sectionColors[_selectedIndex()],
                radius: 22,
                child: Container(
                  height: DashBottomLayout.dockHeight,
                  padding: const EdgeInsets.all(6),
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      begin: Alignment.topLeft,
                      end: Alignment.bottomRight,
                      colors: <Color>[
                        Colors.white.withValues(alpha: dark ? 0.13 : 0.80),
                        colors.surface.withValues(alpha: dark ? 0.66 : 0.64),
                        colors.surfaceContainerHighest.withValues(
                          alpha: dark ? 0.50 : 0.42,
                        ),
                      ],
                      stops: const <double>[0, 0.50, 1],
                    ),
                    borderRadius: BorderRadius.circular(22),
                    border: Border.all(
                      color: dark
                          ? Colors.white.withValues(alpha: 0.19)
                          : Colors.white.withValues(alpha: 0.88),
                      width: 0.9,
                    ),
                  ),
                  foregroundDecoration: BoxDecoration(
                    borderRadius: BorderRadius.circular(22),
                    border: Border(
                      top: BorderSide(
                        color: Colors.white.withValues(
                          alpha: dark ? 0.12 : 0.62,
                        ),
                        width: 0.7,
                      ),
                    ),
                  ),
                  child: AnimatedBuilder(
                    animation: Listenable.merge(<Listenable>[
                      widget.controller,
                      _elasticity,
                    ]),
                    builder: (BuildContext context, Widget? child) {
                      double page = _selectedIndex().toDouble();

                      if (widget.controller.hasClients) {
                        try {
                          page = widget.controller.page ?? page;
                        } catch (_) {}
                      }

                      page = page.clamp(0.0, _screens.length - 1.0).toDouble();
                      final int lower = page.floor().clamp(
                        0,
                        _screens.length - 1,
                      );
                      final int upper = page.ceil().clamp(
                        0,
                        _screens.length - 1,
                      );
                      final Color indicatorColor = Color.lerp(
                        _sectionColors[lower],
                        _sectionColors[upper],
                        page - lower,
                      )!;

                      return LayoutBuilder(
                        builder:
                            (BuildContext context, BoxConstraints constraints) {
                              final double itemWidth =
                                  constraints.maxWidth / _screens.length;

                              Widget navItem(int index) {
                                final double rawFocus =
                                    (1 - (page - index).abs()).clamp(0.0, 1.0);
                                final double focus = DashInteractionSettings
                                    .transitionCurve
                                    .transform(rawFocus);
                                final Color itemColor = _sectionColors[index];
                                final Color foreground = Color.lerp(
                                  colors.onSurfaceVariant.withValues(
                                    alpha: 0.72,
                                  ),
                                  itemColor,
                                  focus,
                                )!;

                                return Expanded(
                                  child: Padding(
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: 2,
                                    ),
                                    child: PressScale(
                                      enableLight: false,
                                      onTap: () =>
                                          widget.onSelect(_screens[index]),
                                      child: SizedBox(
                                        height: 56,
                                        child: Center(
                                          child: Transform.scale(
                                            scale: 0.96 + (0.04 * focus),
                                            child: Column(
                                              mainAxisSize: MainAxisSize.min,
                                              children: <Widget>[
                                                Icon(
                                                  _icons[index],
                                                  size: 21,
                                                  color: foreground,
                                                ),
                                                const SizedBox(height: 2),
                                                Text(
                                                  _labels[index],
                                                  maxLines: 1,
                                                  softWrap: false,
                                                  overflow: TextOverflow.fade,
                                                  style: TextStyle(
                                                    fontSize: 9.5,
                                                    height: 1,
                                                    fontWeight: focus > 0.5
                                                        ? FontWeight.w800
                                                        : FontWeight.w600,
                                                    letterSpacing: -0.08,
                                                    color: foreground,
                                                  ),
                                                ),
                                              ],
                                            ),
                                          ),
                                        ),
                                      ),
                                    ),
                                  ),
                                );
                              }

                              return GestureDetector(
                                behavior: HitTestBehavior.opaque,
                                onHorizontalDragStart:
                                    (DragStartDetails details) {
                                      _beginDrag(
                                        details.localPosition.dx,
                                        constraints.maxWidth,
                                      );
                                    },
                                onHorizontalDragUpdate:
                                    (DragUpdateDetails details) {
                                      _updateDrag(
                                        details.localPosition.dx,
                                        constraints.maxWidth,
                                        details.delta.dx,
                                      );
                                    },
                                onHorizontalDragEnd: (details) => _settleDrag(
                                  details.primaryVelocity ?? 0,
                                  constraints.maxWidth,
                                ),
                                onHorizontalDragCancel: _settleDrag,
                                child: Stack(
                                  clipBehavior: Clip.none,
                                  children: <Widget>[
                                    Positioned(
                                      left:
                                          (itemWidth * page) +
                                          3 -
                                          (_elasticity.value < 0
                                              ? _elasticity.value.abs() * 11
                                              : 0),
                                      top: 1,
                                      width:
                                          itemWidth -
                                          6 +
                                          (_elasticity.value.abs() * 11),
                                      height: 54,
                                      child: Transform.scale(
                                        scaleY:
                                            1 -
                                            (_elasticity.value.abs() * 0.028),
                                        child: DecoratedBox(
                                          decoration: BoxDecoration(
                                            gradient: LinearGradient(
                                              begin: Alignment.topLeft,
                                              end: Alignment.bottomRight,
                                              colors: <Color>[
                                                Colors.white.withValues(
                                                  alpha: dark ? 0.13 : 0.48,
                                                ),
                                                indicatorColor.withValues(
                                                  alpha: dark ? 0.14 : 0.10,
                                                ),
                                                colors.surface.withValues(
                                                  alpha: dark ? 0.28 : 0.34,
                                                ),
                                              ],
                                              stops: const <double>[0, 0.52, 1],
                                            ),
                                            borderRadius: BorderRadius.circular(
                                              17 -
                                                  (_elasticity.value.abs() *
                                                      1.0),
                                            ),
                                            border: Border.all(
                                              color: Color.lerp(
                                                Colors.white.withValues(
                                                  alpha: dark ? 0.14 : 0.52,
                                                ),
                                                indicatorColor.withValues(
                                                  alpha: dark ? 0.24 : 0.20,
                                                ),
                                                0.45,
                                              )!,
                                              width: 0.7,
                                            ),
                                            boxShadow: <BoxShadow>[
                                              BoxShadow(
                                                color: indicatorColor
                                                    .withValues(
                                                      alpha: dark ? 0.10 : 0.07,
                                                    ),
                                                blurRadius: 12,
                                                spreadRadius: -5,
                                                offset: const Offset(0, 4),
                                              ),
                                            ],
                                          ),
                                        ),
                                      ),
                                    ),
                                    Row(
                                      children: List<Widget>.generate(
                                        _screens.length,
                                        navItem,
                                        growable: false,
                                      ),
                                    ),
                                  ],
                                ),
                              );
                            },
                      );
                    },
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class BottomBarItem extends StatelessWidget {
  const BottomBarItem({
    required this.label,
    required this.icon,
    required this.selected,
    required this.onTap,
    super.key,
  });

  final String label;
  final IconData icon;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ColorScheme colors = Theme.of(context).colorScheme;
    final Color foreground = selected
        ? colors.primary
        : colors.onSurfaceVariant;

    return PressScale(
      onTap: onTap,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 180),
        curve: Curves.easeOutCubic,
        decoration: BoxDecoration(
          color: selected
              ? colors.primary.withValues(alpha: 0.11)
              : Colors.transparent,
          borderRadius: BorderRadius.circular(17),
        ),
        child: Column(
          mainAxisAlignment: MainAxisAlignment.center,
          children: <Widget>[
            Icon(icon, color: foreground, size: 21),
            const SizedBox(height: 2),
            Text(
              label,
              style: TextStyle(
                color: foreground,
                fontSize: 10.5,
                fontWeight: selected ? FontWeight.w700 : FontWeight.w600,
              ),
            ),
          ],
        ),
      ),
    );
  }
}
