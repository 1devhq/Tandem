<script lang="ts">
  import { onDestroy } from 'svelte';
  import TvpCard from './TvpCard.svelte';
  import type { SettingsValues } from '../lib/settings';
  import type { TandemStore } from '../lib/store.svelte';
  import {
    buildDuplicatePayload,
    buildPlane1Svg,
    computeAlignmentGuides,
    createGroupId,
    createLayoutSnapshot,
    DEFAULT_GRID_STEP,
    getItemGroupId,
    isAgentMuted,
    isItemLocked,
    loadMutedAgents,
    loadSavedLayouts,
    saveLayouts,
    saveMutedAgents,
    slugifyFilename,
    snapPoint,
    triggerFileDownload,
    type AlignmentGuide,
    type TvpLayoutSnapshot,
  } from '../lib/tvpTools';
  import type { TvpItem, WindowAnchor } from '../lib/types';

  let {
    store,
    settings = {},
    onUpdateSetting,
  }: {
    store: TandemStore;
    settings?: SettingsValues;
    onUpdateSetting?: (id: string, value: boolean | string | number) => void;
  } = $props();

  let activePlane = $state<1 | 2>(1);

  // Plane 1 controls (cursors & desktop annotations)
  let p1Author = $state('gemini');
  let p1Kind = $state<'cursor' | 'rect' | 'arrow' | 'label' | 'highlight' | 'freehand'>('cursor');
  let p1Title = $state('');
  let p1SourceRef = $state('');
  let selectedAnchorIdx = $state<string>('');
  let drawingStroke = $state<Array<[number, number]>>([]);
  let isDrawing = $state(false);
  let activeGuides = $state<AlignmentGuide[]>([]);
  let layerFilterAuthor = $state<string>('all');
  let selectedLayerIds = $state<string[]>([]);
  let statusNotice = $state<string | null>(null);

  // Local fallback toggles when VisualsView is mounted without App settings wiring
  let localSnap = $state<boolean | null>(null);
  let localGuides = $state<boolean | null>(null);
  let screenShareHidden = $state(false);
  let localLiveCaptions = $state<boolean | null>(null);
  let localSpeechSpeed = $state<number | null>(null);
  let localSpeechVoice = $state<string | null>(null);
  let localPttShortcut = $state<string | null>(null);
  let localAudioInput = $state<string | null>(null);

  const gridSnapping = $derived(localSnap ?? settings['visuals.gridSnapping'] === true);
  const alignmentGuidesEnabled = $derived(
    localGuides ?? settings['visuals.alignmentGuides'] !== false
  );
  const hideDuringScreenShare = $derived(screenShareHidden);
  const liveCaptions = $derived(localLiveCaptions ?? settings['voice.liveCaptions'] === true);
  const speechSpeed = $derived(
    localSpeechSpeed ??
      (typeof settings['voice.speechSpeed'] === 'number' ? settings['voice.speechSpeed'] : 1.0)
  );
  const speechVoice = $derived(
    localSpeechVoice ??
      (typeof settings['voice.speechVoice'] === 'string' ? settings['voice.speechVoice'] : 'system')
  );
  const pttShortcut = $derived(
    localPttShortcut ??
      (typeof settings['voice.pushToTalkShortcut'] === 'string'
        ? settings['voice.pushToTalkShortcut']
        : 'Alt+Space')
  );
  const audioInputDevice = $derived(
    localAudioInput ??
      (typeof settings['voice.audioInputDevice'] === 'string'
        ? settings['voice.audioInputDevice']
        : 'default')
  );

  // Saved layouts
  let layoutsOpen = $state(false);
  let layoutName = $state('');
  let savedLayouts = $state<TvpLayoutSnapshot[]>([]);

  // Voice & accessibility panel (strictly opt-in)
  let voiceOpen = $state(false);
  let mutedAgents = $state<Record<string, boolean>>(loadMutedAgents());
  let micActive = $state(false);
  let micLevel = $state(0);
  let micError = $state<string | null>(null);
  let audioDevices = $state<Array<{ deviceId: string; label: string }>>([]);
  let captionText = $state('');
  let micStream: MediaStream | null = null;
  let audioCtx: AudioContext | null = null;
  let micRafId: number | null = null;

  $effect(() => {
    const ws = store.workspace;
    savedLayouts = ws ? loadSavedLayouts(ws) : [];
  });

  function flashNotice(msg: string): void {
    statusNotice = msg;
    setTimeout(() => {
      if (statusNotice === msg) statusNotice = null;
    }, 2600);
  }

  function setGridSnapping(next: boolean): void {
    localSnap = next;
    onUpdateSetting?.('visuals.gridSnapping', next);
  }

  function setAlignmentGuides(next: boolean): void {
    localGuides = next;
    onUpdateSetting?.('visuals.alignmentGuides', next);
    if (!next) activeGuides = [];
  }

  async function setHideDuringScreenShare(next: boolean): Promise<void> {
    screenShareHidden = next;
    if (next) {
      onUpdateSetting?.('visuals.hideDuringScreenShare', true);
      if (store.overlayOpen) {
        await store.toggleTvpOverlay(false);
      }
      flashNotice('Desktop overlay hidden for screen sharing.');
    }
  }

  function toggleAgentMute(agent: string): void {
    const key = agent.toLowerCase();
    mutedAgents = { ...mutedAgents, [key]: !mutedAgents[key] };
    saveMutedAgents(mutedAgents);
  }

  function setVoiceSetting(key: string, value: boolean | string | number): void {
    if (key === 'voice.liveCaptions') localLiveCaptions = Boolean(value);
    else if (key === 'voice.speechSpeed') localSpeechSpeed = Number(value);
    else if (key === 'voice.speechVoice') localSpeechVoice = String(value);
    else if (key === 'voice.pushToTalkShortcut') localPttShortcut = String(value);
    else if (key === 'voice.audioInputDevice') localAudioInput = String(value);
    onUpdateSetting?.(key, value);
  }

  function stopMicMonitor(): void {
    if (micRafId !== null) {
      cancelAnimationFrame(micRafId);
      micRafId = null;
    }
    if (micStream) {
      for (const track of micStream.getTracks()) track.stop();
      micStream = null;
    }
    if (audioCtx) {
      void audioCtx.close().catch(() => {});
      audioCtx = null;
    }
    micActive = false;
    micLevel = 0;
  }

  async function toggleMicMonitor(): Promise<void> {
    if (micActive) {
      stopMicMonitor();
      return;
    }
    micError = null;
    if (typeof navigator === 'undefined' || !navigator.mediaDevices?.getUserMedia) {
      micError = 'Microphone API is unavailable in this environment.';
      return;
    }
    try {
      const constraints: MediaStreamConstraints =
        audioInputDevice && audioInputDevice !== 'default'
          ? { audio: { deviceId: { exact: audioInputDevice } } }
          : { audio: true };
      const stream = await navigator.mediaDevices.getUserMedia(constraints);
      micStream = stream;
      const devices = await navigator.mediaDevices.enumerateDevices?.();
      if (Array.isArray(devices)) {
        audioDevices = devices
          .filter((d) => d.kind === 'audioinput')
          .map((d, idx) => ({
            deviceId: d.deviceId || `input-${idx}`,
            label: d.label || `Microphone ${idx + 1}`,
          }));
      }
      const Ctx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      const ctx = new Ctx();
      audioCtx = ctx;
      const source = ctx.createMediaStreamSource(stream);
      const analyser = ctx.createAnalyser();
      analyser.fftSize = 256;
      source.connect(analyser);
      const data = new Uint8Array(analyser.frequencyBinCount);
      micActive = true;
      const tick = () => {
        if (!micActive) return;
        analyser.getByteFrequencyData(data);
        let sum = 0;
        for (let i = 0; i < data.length; i++) sum += data[i];
        micLevel = Math.min(100, Math.round((sum / Math.max(1, data.length)) * 1.4));
        micRafId = requestAnimationFrame(tick);
      };
      micRafId = requestAnimationFrame(tick);
    } catch (err) {
      stopMicMonitor();
      micError = err instanceof Error ? err.message : 'Microphone permission denied.';
    }
  }

  onDestroy(() => {
    stopMicMonitor();
  });

  const filteredPlane1Items = $derived(
    layerFilterAuthor === 'all'
      ? store.tvpPlane1Items
      : store.tvpPlane1Items.filter((item) => item.author.toLowerCase() === layerFilterAuthor)
  );

  // Plane 2 controls (charts, graphs, dashboards, infographics)
  let p2Author = $state('gemini');
  let p2Kind = $state<'bar_chart' | 'line_chart' | 'metric_grid' | 'graph' | 'infographic' | 'dashboard'>(
    'bar_chart'
  );
  let p2Title = $state('');
  let p2Json = $state(
    JSON.stringify(
      {
        unit: 'tok',
        bars: [
          { label: 'Full prompt', value: 1840, color: '#f0a875' },
          { label: 'Compact mode', value: 920, color: '#38bdf8' },
          { label: 'Delta resume', value: 210, color: '#56d364' },
        ],
      },
      null,
      2
    )
  );
  let p2JsonError = $state<string | null>(null);

  const authorColors: Record<string, string> = {
    codex: '#38bdf8',
    gemini: '#56d364',
    claude: '#f0a875',
    user: '#c084fc',
  };

  const selectedAnchor = $derived.by((): WindowAnchor | null => {
    if (!selectedAnchorIdx) return null;
    const idx = Number(selectedAnchorIdx);
    return Number.isInteger(idx) && store.desktopWindows[idx] ? store.desktopWindows[idx] : null;
  });

  function colorFor(author: string): string {
    return authorColors[author] ?? '#c084fc';
  }

  function coord(payload: Record<string, unknown>, key: string, fallback: number): number {
    const val = Number(payload[key]);
    if (!Number.isFinite(val)) return fallback;
    return Math.max(0.02, Math.min(0.98, val));
  }

  function freehandPoints(payload: Record<string, unknown>): string {
    const raw = payload.points;
    if (!Array.isArray(raw)) return '';
    const coords: string[] = [];
    for (const pt of raw) {
      let x = NaN;
      let y = NaN;
      if (Array.isArray(pt) && pt.length >= 2) {
        x = Number(pt[0]);
        y = Number(pt[1]);
      } else if (pt && typeof pt === 'object') {
        const obj = pt as Record<string, unknown>;
        x = Number(obj.x);
        y = Number(obj.y);
      }
      if (Number.isFinite(x) && Number.isFinite(y)) {
        coords.push(`${(Math.max(0, Math.min(1, x)) * 1000).toFixed(1)},${(Math.max(0, Math.min(1, y)) * 600).toFixed(1)}`);
      }
    }
    return coords.join(' ');
  }

  function stageRelativePoint(event: PointerEvent | MouseEvent): [number, number] | null {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    const rawX = Math.max(0.01, Math.min(0.99, (event.clientX - rect.left) / rect.width));
    const rawY = Math.max(0.01, Math.min(0.99, (event.clientY - rect.top) / rect.height));
    const [sx, sy] = snapPoint(rawX, rawY, gridSnapping, DEFAULT_GRID_STEP);
    return [Number(sx.toFixed(3)), Number(sy.toFixed(3))];
  }

  function handlePointerDown(event: PointerEvent): void {
    if (p1Kind !== 'freehand' || !store.workspace) return;
    const pt = stageRelativePoint(event);
    if (!pt) return;
    isDrawing = true;
    drawingStroke = [pt];
  }

  function handlePointerMove(event: PointerEvent): void {
    const pt = stageRelativePoint(event);
    if (!pt) return;
    if (alignmentGuidesEnabled) {
      activeGuides = computeAlignmentGuides(store.tvpPlane1Items, pt[0], pt[1]);
    } else if (activeGuides.length > 0) {
      activeGuides = [];
    }
    if (!isDrawing || p1Kind !== 'freehand') return;
    const last = drawingStroke[drawingStroke.length - 1];
    if (!last || Math.hypot(pt[0] - last[0], pt[1] - last[1]) >= 0.008) {
      drawingStroke = [...drawingStroke.slice(-250), pt];
    }
  }

  function handlePointerLeave(): void {
    activeGuides = [];
    void handlePointerUp();
  }

  async function handlePointerUp(): Promise<void> {
    if (!isDrawing) return;
    isDrawing = false;
    const pts = drawingStroke;
    drawingStroke = [];
    if (pts.length < 2 || !store.workspace) return;
    await store.upsertTvpItem({
      plane: 1,
      kind: 'freehand',
      author: p1Author,
      title: p1Title.trim() || `${p1Author} sketch`,
      color: colorFor(p1Author),
      windowAnchor: selectedAnchor,
      payload: { points: pts, strokeWidth: 4, sourceRef: p1SourceRef.trim() || undefined },
      visible: true,
    });
  }

  async function handleCanvasClick(event: MouseEvent): Promise<void> {
    if (!store.workspace || p1Kind === 'freehand') return;
    const pt = stageRelativePoint(event);
    if (!pt) return;
    const [x, y] = pt;
    if (p1Kind === 'cursor') {
      const existingCursor = store.tvpPlane1Items.find((i) => i.id === `cursor:${p1Author}`);
      if (existingCursor && isItemLocked(existingCursor)) {
        flashNotice(`${p1Author} cursor is locked. Unlock it in Layers first.`);
        return;
      }
    }
    const title =
      p1Title.trim() ||
      (p1Kind === 'cursor'
        ? `${p1Author} pointer`
        : p1Kind === 'label'
          ? 'Annotation'
          : `${p1Kind} highlight`);
    const payload: Record<string, unknown> =
      p1Kind === 'rect' || p1Kind === 'highlight'
        ? { x, y, w: 0.22, h: 0.14, sourceRef: p1SourceRef.trim() || undefined }
        : p1Kind === 'arrow'
          ? {
              x,
              y,
              x2: Math.min(0.95, Number((x + 0.14).toFixed(3))),
              y2: Math.max(0.05, Number((y - 0.1).toFixed(3))),
              sourceRef: p1SourceRef.trim() || undefined,
            }
          : { x, y, sourceRef: p1SourceRef.trim() || undefined };

    await store.upsertTvpItem({
      id: p1Kind === 'cursor' ? `cursor:${p1Author}` : undefined,
      plane: 1,
      kind: p1Kind,
      author: p1Author,
      title,
      color: colorFor(p1Author),
      windowAnchor: selectedAnchor,
      payload,
      visible: true,
    });
  }

  async function toggleVisible(item: TvpItem): Promise<void> {
    await store.upsertTvpItem({
      id: item.id,
      plane: item.plane,
      kind: item.kind,
      author: item.author,
      title: item.title,
      color: item.color,
      windowAnchor: item.windowAnchor,
      payload: item.payload,
      visible: !item.visible,
    });
  }

  async function toggleLock(item: TvpItem): Promise<void> {
    const locked = !isItemLocked(item);
    await store.upsertTvpItem({
      id: item.id,
      plane: item.plane,
      kind: item.kind,
      author: item.author,
      title: item.title,
      color: item.color,
      windowAnchor: item.windowAnchor,
      payload: { ...item.payload, locked },
      visible: item.visible,
    });
  }

  async function duplicateItem(item: TvpItem): Promise<void> {
    const nextPayload = buildDuplicatePayload(item, 0.03);
    await store.upsertTvpItem({
      plane: item.plane,
      kind: item.kind,
      author: item.author,
      title: `${item.title} (copy)`,
      color: item.color,
      windowAnchor: item.windowAnchor,
      payload: nextPayload,
      visible: true,
    });
    flashNotice(`Duplicated "${item.title}"`);
  }

  function toggleLayerSelection(id: string): void {
    selectedLayerIds = selectedLayerIds.includes(id)
      ? selectedLayerIds.filter((item) => item !== id)
      : [...selectedLayerIds, id];
  }

  async function groupSelectedLayers(): Promise<void> {
    if (selectedLayerIds.length < 2) return;
    const gid = createGroupId('grp');
    const targets = store.tvpPlane1Items.filter(
      (item) => selectedLayerIds.includes(item.id) && !isItemLocked(item)
    );
    for (const item of targets) {
      await store.upsertTvpItem({
        id: item.id,
        plane: item.plane,
        kind: item.kind,
        author: item.author,
        title: item.title,
        color: item.color,
        windowAnchor: item.windowAnchor,
        payload: { ...item.payload, groupId: gid },
        visible: item.visible,
      });
    }
    selectedLayerIds = [];
    flashNotice(`Grouped ${targets.length} layers (${gid}).`);
  }

  async function ungroupSelectedLayers(): Promise<void> {
    const targets = store.tvpPlane1Items.filter(
      (item) => selectedLayerIds.includes(item.id) && getItemGroupId(item) && !isItemLocked(item)
    );
    for (const item of targets) {
      const next = { ...item.payload };
      delete next.groupId;
      await store.upsertTvpItem({
        id: item.id,
        plane: item.plane,
        kind: item.kind,
        author: item.author,
        title: item.title,
        color: item.color,
        windowAnchor: item.windowAnchor,
        payload: next,
        visible: item.visible,
      });
    }
    selectedLayerIds = [];
    if (targets.length > 0) flashNotice(`Ungrouped ${targets.length} layers.`);
  }

  function handleExportPlane1Svg(): void {
    const svg = buildPlane1Svg(filteredPlane1Items, 1000, 600);
    const name = slugifyFilename(store.workspace?.split('/').pop() || 'tandem-plane1', 'tandem-plane1');
    triggerFileDownload(`${name}-plane1.svg`, svg, 'image/svg+xml;charset=utf-8');
    flashNotice('Exported Plane 1 SVG.');
  }

  function handleSaveLayout(): void {
    if (!store.workspace) return;
    const snap = createLayoutSnapshot(
      layoutName.trim() || `Layout ${savedLayouts.length + 1}`,
      store.tvpPlane1Items,
      store.tvpPlane2Items
    );
    savedLayouts = [snap, ...savedLayouts].slice(0, 15);
    saveLayouts(store.workspace, savedLayouts);
    layoutName = '';
    flashNotice(`Saved layout "${snap.name}".`);
  }

  async function handleRestoreLayout(snap: TvpLayoutSnapshot): Promise<void> {
    if (!store.workspace) return;
    for (const item of [...snap.plane1, ...snap.plane2]) {
      await store.upsertTvpItem({
        id: item.id,
        plane: item.plane,
        kind: item.kind,
        author: item.author,
        title: item.title,
        color: item.color,
        windowAnchor: item.windowAnchor,
        payload: item.payload,
        visible: item.visible,
      });
    }
    flashNotice(`Restored layout "${snap.name}".`);
  }

  function handleDeleteLayout(id: string): void {
    if (!store.workspace) return;
    savedLayouts = savedLayouts.filter((l) => l.id !== id);
    saveLayouts(store.workspace, savedLayouts);
  }

  function applyPreset(preset: 'tokens' | 'arch' | 'metrics' | 'steps'): void {
    p2JsonError = null;
    if (preset === 'tokens') {
      p2Kind = 'bar_chart';
      p2Title = 'Token Efficiency Comparison';
      p2Json = JSON.stringify(
        {
          unit: 'tok',
          bars: [
            { label: 'Full prompt', value: 1840, color: '#f0a875' },
            { label: 'Compact mode', value: 920, color: '#38bdf8' },
            { label: 'Delta resume', value: 210, color: '#56d364' },
          ],
        },
        null,
        2
      );
    } else if (preset === 'arch') {
      p2Kind = 'graph';
      p2Title = 'Tandem Multi-Agent Architecture';
      p2Json = JSON.stringify(
        {
          nodes: [
            { id: 'ui', label: 'Svelte 5 UI', color: '#56d364' },
            { id: 'ipc', label: 'Tauri IPC', color: '#38bdf8' },
            { id: 'codex', label: 'Codex CLI', color: '#38bdf8' },
            { id: 'agy', label: 'Antigravity', color: '#56d364' },
            { id: 'claude', label: 'Claude CLI', color: '#f0a875' },
            { id: 'ollama', label: 'Ollama Local', color: '#c084fc' },
          ],
          edges: [
            { from: 'ui', to: 'ipc', label: 'invoke' },
            { from: 'ipc', to: 'codex', label: 'resume' },
            { from: 'ipc', to: 'agy', label: 'print' },
            { from: 'ipc', to: 'claude', label: 'resume' },
            { from: 'ipc', to: 'ollama', label: 'local' },
          ],
        },
        null,
        2
      );
    } else if (preset === 'metrics') {
      p2Kind = 'dashboard';
      p2Title = 'Workspace Health Dashboard';
      p2Json = JSON.stringify(
        {
          metrics: [
            { label: 'Open Tasks', value: store.openTasksCount, tone: 'info' },
            { label: 'Changed Files', value: store.changedFilesCount, tone: 'warn' },
            { label: 'Active Locks', value: store.reservations.length, tone: 'ok' },
            { label: 'Providers', value: store.providers.filter((p) => p.available).length, tone: 'ok' },
          ],
        },
        null,
        2
      );
    } else {
      p2Kind = 'infographic';
      p2Title = 'TVP Dual-Plane Pipeline';
      p2Json = JSON.stringify(
        {
          sections: [
            { heading: 'Plane 1: Spatial Overlay', badge: 'Live HUD', body: 'Colored agent cursors, boxes, arrows, and window-relative anchors.' },
            { heading: 'Plane 2: Structured Visuals', badge: 'SVG / DOM', body: 'Charts, architecture graphs, infographics, and inline ```tvp``` chat cards.' },
            { heading: 'Desktop Awareness', badge: 'On-Demand', body: 'User-initiated desktop screenshots and window anchors, when supported by the desktop.' },
          ],
        },
        null,
        2
      );
    }
  }

  async function handleAddPlane2(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    p2JsonError = null;
    try {
      const parsed = JSON.parse(p2Json) as Record<string, unknown>;
      if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
        p2JsonError = 'Payload must be a JSON object.';
        return;
      }
      await store.upsertTvpItem({
        plane: 2,
        kind: p2Kind,
        author: p2Author,
        title: p2Title.trim() || `${p2Kind} visual`,
        color: colorFor(p2Author),
        payload: parsed,
        visible: true,
      });
      p2Title = '';
    } catch (err) {
      p2JsonError = err instanceof Error ? err.message : 'Invalid JSON payload.';
    }
  }
</script>

<section class="visuals-view" data-testid="visuals-view">
  <header class="view-header">
    <div>
      <h2>Visuals · TVP &amp; Desktop Awareness</h2>
      <p class="subtitle">
        Plane 1 spatial cursors, window-relative anchors &amp; click-through overlay · Plane 2 charts, graphs &amp; dashboards.
      </p>
    </div>
    <div class="header-actions">
      <div class="plane-tabs" role="tablist">
        <button
          type="button"
          class={['btn btn-xs', { 'btn-primary': activePlane === 1 }]}
          data-testid="tvp-tab-plane1"
          onclick={() => (activePlane = 1)}
        >
          Plane 1 · Overlay ({store.tvpPlane1Items.length})
        </button>
        <button
          type="button"
          class={['btn btn-xs', { 'btn-primary': activePlane === 2 }]}
          data-testid="tvp-tab-plane2"
          onclick={() => (activePlane = 2)}
        >
          Plane 2 · Visuals ({store.tvpPlane2Items.length})
        </button>
      </div>
      <button
        type="button"
        class={['btn btn-xs', { 'btn-primary': hideDuringScreenShare }]}
        data-testid="tvp-screenshare-hide"
        aria-pressed={hideDuringScreenShare}
        onclick={() => void setHideDuringScreenShare(!hideDuringScreenShare)}
      >
        {hideDuringScreenShare ? 'Screen-Share Hidden' : 'Hide on Share'}
      </button>
      <button
        type="button"
        class={['btn btn-xs', { 'btn-primary': layoutsOpen }]}
        data-testid="tvp-layouts-toggle"
        onclick={() => (layoutsOpen = !layoutsOpen)}
      >
        Layouts ({savedLayouts.length})
      </button>
      <button
        type="button"
        class={['btn btn-xs', { 'btn-primary': voiceOpen || micActive }]}
        data-testid="tvp-voice-toggle"
        onclick={() => (voiceOpen = !voiceOpen)}
      >
        {micActive ? '● Mic Active' : 'Voice & A11y'}
      </button>
      <button
        type="button"
        class={['btn btn-xs', { 'btn-primary': store.overlayOpen }]}
        data-testid="tvp-overlay-toggle"
        disabled={hideDuringScreenShare}
        title={hideDuringScreenShare ? 'Disable Screen-Share Hide to show desktop overlay' : undefined}
        onclick={() => store.toggleTvpOverlay(!store.overlayOpen)}
      >
        {store.overlayOpen ? 'Close Desktop Overlay' : 'Open Click-Through Overlay'}
      </button>
      <button type="button" class="btn btn-xs" onclick={() => store.refreshTvp()}>
        Refresh
      </button>
    </div>
  </header>

  {#if statusNotice}
    <div class="notice-bar status-ok" role="status" aria-live="polite">{statusNotice}</div>
  {/if}

  {#if hideDuringScreenShare}
    <div class="notice-bar privacy-bar" role="status" data-testid="tvp-privacy-banner">
      <strong>Screen-share privacy active:</strong> Desktop overlay is hidden while sharing.
    </div>
  {/if}

  {#if layoutsOpen && store.workspace}
    <div class="panel-drawer" data-testid="tvp-layouts-drawer">
      <div class="drawer-row">
        <strong>Saved Visual Layouts</strong>
        <div class="drawer-inline">
          <input
            type="text"
            class="input-sm"
            placeholder="Layout name…"
            bind:value={layoutName}
            data-testid="tvp-layout-name"
          />
          <button type="button" class="btn btn-primary btn-xs" onclick={handleSaveLayout}>
            Save Current
          </button>
        </div>
      </div>
      {#if savedLayouts.length === 0}
        <p class="muted-note">No saved layouts for this workspace yet.</p>
      {:else}
        <div class="layout-chips">
          {#each savedLayouts as snap (snap.id)}
            <div class="layout-chip">
              <span class="layout-chip-title">{snap.name}</span>
              <span class="mono muted-note">P1:{snap.plane1.length} · P2:{snap.plane2.length}</span>
              <button type="button" class="btn btn-ghost btn-xs" onclick={() => void handleRestoreLayout(snap)}>
                Restore
              </button>
              <button type="button" class="btn btn-ghost btn-xs" onclick={() => handleDeleteLayout(snap.id)}>
                ×
              </button>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  {#if voiceOpen}
    <div class="panel-drawer voice-drawer" data-testid="tvp-voice-drawer">
      <div class="drawer-row">
        <strong>Voice &amp; Accessibility (Opt-In)</strong>
        <div class="drawer-inline">
          <button
            type="button"
            class={['btn btn-xs', { 'btn-primary': micActive }]}
            data-testid="tvp-mic-toggle"
            onclick={() => void toggleMicMonitor()}
          >
            {micActive ? 'Stop Mic Meter' : 'Enable Mic Meter'}
          </button>
          <span class="mic-status mono" aria-live="polite">
            {micActive ? `Mic Active · ${micLevel}%` : 'Mic Off'}
          </span>
        </div>
      </div>
      <div class="mic-meter" role="meter" aria-label="Microphone input level" aria-valuemin="0" aria-valuemax="100" aria-valuenow={micLevel}>
        <div class="mic-meter-fill" style="width: {micLevel}%"></div>
      </div>
      {#if micError}
        <div class="error-inline">{micError}</div>
      {/if}
      <div class="voice-grid">
        <label class="field-inline">
          <span>Push-to-talk</span>
          <input
            type="text"
            class="input-sm mono"
            value={pttShortcut}
            oninput={(e) => setVoiceSetting('voice.pushToTalkShortcut', (e.currentTarget as HTMLInputElement).value)}
          />
        </label>
        <label class="field-inline">
          <span>Input Device</span>
          <select
            value={audioInputDevice}
            onchange={(e) => setVoiceSetting('voice.audioInputDevice', (e.currentTarget as HTMLSelectElement).value)}
          >
            <option value="default">System default</option>
            {#each audioDevices as dev (dev.deviceId)}
              <option value={dev.deviceId}>{dev.label}</option>
            {/each}
          </select>
        </label>
        <label class="field-inline">
          <span>Voice</span>
          <select
            value={speechVoice}
            onchange={(e) => setVoiceSetting('voice.speechVoice', (e.currentTarget as HTMLSelectElement).value)}
          >
            <option value="system">System default</option>
            <option value="alloy">Neutral</option>
            <option value="clear">Clear</option>
            <option value="warm">Warm</option>
          </select>
        </label>
        <label class="field-inline">
          <span>Speed ({speechSpeed.toFixed(1)}×)</span>
          <input
            type="range"
            min="0.6"
            max="2.0"
            step="0.1"
            value={speechSpeed}
            oninput={(e) => setVoiceSetting('voice.speechSpeed', Number((e.currentTarget as HTMLInputElement).value))}
          />
        </label>
        <label class="field-inline">
          <input
            type="checkbox"
            checked={liveCaptions}
            onchange={(e) => setVoiceSetting('voice.liveCaptions', (e.currentTarget as HTMLInputElement).checked)}
          />
          <span>Live Captions</span>
        </label>
      </div>
      <div class="drawer-row">
        <span class="muted-note">Per-agent voice mute:</span>
        <div class="drawer-inline">
          {#each ['gemini', 'codex', 'claude'] as ag (ag)}
            <button
              type="button"
              class={['btn btn-xs', { 'btn-primary': isAgentMuted(mutedAgents, ag) }]}
              aria-pressed={isAgentMuted(mutedAgents, ag)}
              onclick={() => toggleAgentMute(ag)}
            >
              {isAgentMuted(mutedAgents, ag) ? `Muted ${ag}` : `Mute ${ag}`}
            </button>
          {/each}
        </div>
      </div>
    </div>
  {/if}

  {#if liveCaptions}
    <div class="caption-strip" role="status" aria-live="polite" data-testid="tvp-live-captions">
      <span class="badge mono">CC</span>
      <span>{captionText || 'Live captions ready — enable speech input to stream transcripts.'}</span>
      <input
        type="text"
        class="input-sm caption-test"
        placeholder="Test caption preview…"
        bind:value={captionText}
      />
    </div>
  {/if}

  {#if !store.workspace}
    <div class="empty-state">
      Select a project workspace first to persist TVP annotations and visuals.
    </div>
  {:else}
    {#if store.tvpError}
      <div class="error-banner" role="alert" data-testid="tvp-error">
        <span>{store.tvpError}</span>
        <button type="button" class="btn btn-ghost btn-xs" onclick={() => (store.tvpError = null)}>
          Dismiss
        </button>
      </div>
    {/if}

    {#if activePlane === 1}
      <div class="plane1-layout">
        <div class="canvas-column">
          <div class="toolbar">
            <label class="field-inline">
              <span>Agent</span>
              <select bind:value={p1Author} data-testid="tvp-p1-author">
                <option value="gemini">Gemini (#56d364)</option>
                <option value="codex">Codex (#38bdf8)</option>
                <option value="claude">Claude (#f0a875)</option>
                <option value="user">User (#c084fc)</option>
              </select>
            </label>
            <label class="field-inline">
              <span>Tool</span>
              <select bind:value={p1Kind} data-testid="tvp-p1-kind">
                <option value="cursor">Cursor</option>
                <option value="freehand">Freehand</option>
                <option value="rect">Rectangle</option>
                <option value="highlight">Highlight</option>
                <option value="arrow">Arrow</option>
                <option value="label">Label</option>
              </select>
            </label>
            <input
              type="text"
              class="input-sm"
              placeholder="Label / callout text…"
              bind:value={p1Title}
              data-testid="tvp-p1-title"
            />
            <input
              type="text"
              class="input-sm mono"
              placeholder="sourceRef (e.g. App.svelte:42)"
              bind:value={p1SourceRef}
            />
            <span class="divider"></span>
            <button
              type="button"
              class={['btn btn-xs', { 'btn-primary': gridSnapping }]}
              aria-pressed={gridSnapping}
              data-testid="tvp-snap-toggle"
              onclick={() => setGridSnapping(!gridSnapping)}
            >
              Snap Grid
            </button>
            <button
              type="button"
              class={['btn btn-xs', { 'btn-primary': alignmentGuidesEnabled }]}
              aria-pressed={alignmentGuidesEnabled}
              data-testid="tvp-guides-toggle"
              onclick={() => setAlignmentGuides(!alignmentGuidesEnabled)}
            >
              Guides
            </button>
            <button
              type="button"
              class="btn btn-xs"
              data-testid="tvp-export-plane1-svg"
              onclick={handleExportPlane1Svg}
            >
              Export SVG
            </button>
          </div>

          <div class="toolbar desktop-bar">
            <span class="bar-tag">On-demand desktop capture:</span>
            <button
              type="button"
              class="btn btn-xs"
              data-testid="tvp-shot-full"
              disabled={store.capturingScreenshot}
              onclick={() => store.captureScreenshot('full')}
            >
              {store.capturingScreenshot ? 'Capturing…' : 'Capture Screen'}
            </button>
            <button
              type="button"
              class="btn btn-xs"
              disabled={store.capturingScreenshot}
              onclick={() => store.captureScreenshot('window')}
            >
              Capture Window
            </button>
            <button
              type="button"
              class="btn btn-xs"
              disabled={store.capturingScreenshot}
              onclick={() => store.captureScreenshot('selection')}
            >
              Capture Selection
            </button>
            {#if store.screenshot}
              <button type="button" class="btn btn-ghost btn-xs" onclick={() => store.clearScreenshot()}>
                Clear Backdrop
              </button>
            {/if}

            <span class="divider"></span>
            <button
              type="button"
              class="btn btn-xs"
              data-testid="tvp-list-windows"
              onclick={() => store.refreshDesktopWindows()}
            >
              Scan Windows ({store.desktopWindows.length})
            </button>
            <select bind:value={selectedAnchorIdx} aria-label="Window anchor">
              <option value="">No window anchor</option>
              {#each store.desktopWindows as win, i (i)}
                <option value={String(i)}>
                  {win.owner}: {win.title.slice(0, 28)} ({Math.round(win.width)}×{Math.round(win.height)})
                </option>
              {/each}
            </select>
          </div>

          {#if store.desktopWindowsNotice}
            <div class="notice-bar">{store.desktopWindowsNotice}</div>
          {/if}

          <div
            class="stage"
            role="button"
            tabindex="0"
            data-testid="tvp-stage"
            aria-label="Click anywhere on the TVP Plane 1 canvas to place an annotation"
            onclick={handleCanvasClick}
            onpointerdown={handlePointerDown}
            onpointermove={handlePointerMove}
            onpointerup={handlePointerUp}
            onpointerleave={handlePointerLeave}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                void store.upsertTvpItem({
                  id: p1Kind === 'cursor' ? `cursor:${p1Author}` : undefined,
                  plane: 1,
                  kind: p1Kind,
                  author: p1Author,
                  title: p1Title.trim() || `${p1Author} ${p1Kind}`,
                  color: colorFor(p1Author),
                  windowAnchor: selectedAnchor,
                  payload:
                    p1Kind === 'freehand'
                      ? { points: [[0.35, 0.5], [0.5, 0.42], [0.65, 0.5]], strokeWidth: 4 }
                      : { x: 0.5, y: 0.5, sourceRef: p1SourceRef.trim() || undefined },
                  visible: true,
                });
              }
            }}
          >
            {#if store.screenshot}
              <img class="stage-bg" src={store.screenshot.dataUrl} alt="Captured desktop backdrop" />
            {:else}
              <div class={['stage-grid', { 'grid-snapping': gridSnapping }]}>
                <span>
                  Click anywhere to place a colored agent cursor or annotation (Plane 1)
                  {#if gridSnapping} · Snap 5% grid active{/if}
                </span>
              </div>
            {/if}

            <svg class="stage-svg" viewBox="0 0 1000 600" preserveAspectRatio="none">
              {#if alignmentGuidesEnabled}
                {#each activeGuides as guide (`${guide.axis}:${guide.pos}`)}
                  {#if guide.axis === 'x'}
                    <line
                      x1={guide.pos * 1000}
                      y1="0"
                      x2={guide.pos * 1000}
                      y2="600"
                      stroke="#38bdf899"
                      stroke-width="1"
                      stroke-dasharray="5 4"
                    />
                  {:else}
                    <line
                      x1="0"
                      y1={guide.pos * 600}
                      x2="1000"
                      y2={guide.pos * 600}
                      stroke="#38bdf899"
                      stroke-width="1"
                      stroke-dasharray="5 4"
                    />
                  {/if}
                {/each}
              {/if}
              {#each filteredPlane1Items.filter((i) => i.visible) as item (item.id)}
                {#if item.kind === 'rect' || item.kind === 'highlight'}
                  <rect
                    x={coord(item.payload, 'x', 0.3) * 1000}
                    y={coord(item.payload, 'y', 0.3) * 600}
                    width={(Number(item.payload.w) || 0.2) * 1000}
                    height={(Number(item.payload.h) || 0.14) * 600}
                    rx="6"
                    fill={item.kind === 'highlight' ? `${item.color}33` : `${item.color}18`}
                    stroke={item.color}
                    stroke-width="2.5"
                  />
                  <text
                    x={coord(item.payload, 'x', 0.3) * 1000 + 8}
                    y={Math.max(18, coord(item.payload, 'y', 0.3) * 600 - 6)}
                    fill={item.color}
                    font-size="14"
                    font-weight="600"
                  >
                    [{item.author}] {item.title}
                  </text>
                {:else if item.kind === 'arrow'}
                  <line
                    x1={coord(item.payload, 'x', 0.3) * 1000}
                    y1={coord(item.payload, 'y', 0.4) * 600}
                    x2={coord(item.payload, 'x2', 0.48) * 1000}
                    y2={coord(item.payload, 'y2', 0.28) * 600}
                    stroke={item.color}
                    stroke-width="3"
                    stroke-linecap="round"
                  />
                  <circle
                    cx={coord(item.payload, 'x2', 0.48) * 1000}
                    cy={coord(item.payload, 'y2', 0.28) * 600}
                    r="5"
                    fill={item.color}
                  />
                  <text
                    x={coord(item.payload, 'x', 0.3) * 1000}
                    y={coord(item.payload, 'y', 0.4) * 600 + 18}
                    fill={item.color}
                    font-size="13"
                    font-weight="600"
                  >
                    {item.title}
                  </text>
                {:else if item.kind === 'freehand'}
                  {#if freehandPoints(item.payload)}
                    {#if item.payload.closed}
                      <polygon
                        points={freehandPoints(item.payload)}
                        fill={`${item.color}22`}
                        stroke={item.color}
                        stroke-width={Math.max(2, Math.min(12, Number(item.payload.strokeWidth) || 3.5))}
                        stroke-linecap="round"
                        stroke-linejoin="round"
                      />
                    {:else}
                      <polyline
                        points={freehandPoints(item.payload)}
                        fill="none"
                        stroke={item.color}
                        stroke-width={Math.max(2, Math.min(12, Number(item.payload.strokeWidth) || 3.5))}
                        stroke-linecap="round"
                        stroke-linejoin="round"
                      />
                    {/if}
                  {/if}
                {:else if item.kind === 'label'}
                  <g
                    transform="translate({coord(item.payload, 'x', 0.5) * 1000}, {coord(item.payload, 'y', 0.5) * 600})"
                  >
                    <rect x="0" y="-16" width="210" height="28" rx="6" fill="#0d1117e6" stroke={item.color} stroke-width="1.5" />
                    <text x="10" y="3" fill={item.color} font-size="13" font-weight="600">
                      {item.author}: {item.title.slice(0, 26)}
                    </text>
                  </g>
                {:else}
                  <g
                    transform="translate({coord(item.payload, 'x', 0.5) * 1000}, {coord(item.payload, 'y', 0.5) * 600})"
                  >
                    <polygon points="0,0 0,24 7,18 14,26 18,23 11,15 19,14" fill={item.color} stroke="#0b0e12" stroke-width="1.5" />
                    <rect x="20" y="6" width="160" height="22" rx="11" fill={item.color} />
                    <text x="30" y="21" fill="#0b0e12" font-size="12" font-weight="700">
                      {item.author} · {item.title.slice(0, 18)}
                    </text>
                  </g>
                {/if}
              {/each}
              {#if drawingStroke.length > 1}
                <polyline
                  points={drawingStroke.map(([x, y]) => `${(x * 1000).toFixed(1)},${(y * 600).toFixed(1)}`).join(' ')}
                  fill="none"
                  stroke={colorFor(p1Author)}
                  stroke-width="3.5"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              {/if}
            </svg>
          </div>
        </div>

        <aside class="inspector-col">
          <div class="inspector-head">
            <strong>Plane 1 Layers ({filteredPlane1Items.length}/{store.tvpPlane1Items.length})</strong>
            {#if store.tvpPlane1Items.length > 0}
              <button
                type="button"
                class="btn btn-ghost btn-xs"
                data-testid="tvp-clear-plane1"
                onclick={() => store.clearTvpPlane(1)}
              >
                Clear All
              </button>
            {/if}
          </div>
          <div class="layer-filter-row" role="group" aria-label="Filter layers by agent">
            {#each ['all', 'gemini', 'codex', 'claude', 'user'] as agent (agent)}
              <button
                type="button"
                class={['btn btn-xs', { 'btn-primary': layerFilterAuthor === agent }]}
                onclick={() => (layerFilterAuthor = agent)}
              >
                {agent === 'all' ? 'All' : agent}
              </button>
            {/each}
          </div>
          {#if selectedLayerIds.length > 0}
            <div class="group-bar">
              <span class="mono">{selectedLayerIds.length} selected</span>
              <div class="drawer-inline">
                <button
                  type="button"
                  class="btn btn-xs"
                  disabled={selectedLayerIds.length < 2}
                  onclick={() => void groupSelectedLayers()}
                >
                  Group
                </button>
                <button
                  type="button"
                  class="btn btn-xs"
                  onclick={() => void ungroupSelectedLayers()}
                >
                  Ungroup
                </button>
              </div>
            </div>
          {/if}
          {#if filteredPlane1Items.length === 0}
            <p class="muted-note">No spatial annotations match the current filter.</p>
          {:else}
            <ul class="layer-list">
              {#each filteredPlane1Items as item (item.id)}
                <li class={['layer-item', { hidden: !item.visible, locked: isItemLocked(item) }]}>
                  <div class="layer-top">
                    <input
                      type="checkbox"
                      aria-label="Select layer {item.title}"
                      checked={selectedLayerIds.includes(item.id)}
                      onchange={() => toggleLayerSelection(item.id)}
                    />
                    <span class="dot" style="background:{item.color}"></span>
                    <strong class="layer-title">{item.title}</strong>
                    {#if isItemLocked(item)}
                      <span class="badge mono" title="Locked against edits">LOCK</span>
                    {/if}
                    <span class="badge mono">{item.kind}</span>
                  </div>
                  <div class="layer-meta mono">
                    <span>{item.author}</span>
                    {#if getItemGroupId(item)}
                      <span class="badge">{getItemGroupId(item)?.slice(0, 10)}</span>
                    {/if}
                    {#if item.windowAnchor}
                      <span>@ {item.windowAnchor.owner}</span>
                    {/if}
                    {#if typeof item.payload.sourceRef === 'string'}
                      <span>{item.payload.sourceRef}</span>
                    {/if}
                  </div>
                  <div class="layer-actions">
                    <button type="button" class="btn btn-ghost btn-xs" onclick={() => toggleVisible(item)}>
                      {item.visible ? 'Hide' : 'Show'}
                    </button>
                    <button
                      type="button"
                      class="btn btn-ghost btn-xs"
                      aria-label={isItemLocked(item) ? 'Unlock layer' : 'Lock layer'}
                      onclick={() => void toggleLock(item)}
                    >
                      {isItemLocked(item) ? 'Unlock' : 'Lock'}
                    </button>
                    <button type="button" class="btn btn-ghost btn-xs" onclick={() => void duplicateItem(item)}>
                      Dup
                    </button>
                    <button
                      type="button"
                      class="btn btn-ghost btn-xs"
                      disabled={isItemLocked(item)}
                      title={isItemLocked(item) ? 'Unlock before deleting' : 'Delete layer'}
                      onclick={() => store.deleteTvpItem(item.id)}
                    >
                      Delete
                    </button>
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        </aside>
      </div>
    {:else}
      <div class="plane2-layout">
        <form class="p2-form" onsubmit={handleAddPlane2}>
          <div class="form-row">
            <strong>Create Plane 2 Visual</strong>
            <div class="preset-btns">
              <button type="button" class="btn btn-ghost btn-xs" onclick={() => applyPreset('tokens')}>
                Token Chart
              </button>
              <button type="button" class="btn btn-ghost btn-xs" onclick={() => applyPreset('arch')}>
                Architecture Graph
              </button>
              <button type="button" class="btn btn-ghost btn-xs" onclick={() => applyPreset('metrics')}>
                Health Dashboard
              </button>
              <button type="button" class="btn btn-ghost btn-xs" onclick={() => applyPreset('steps')}>
                Infographic
              </button>
            </div>
          </div>
          <div class="form-row">
            <select bind:value={p2Kind} data-testid="tvp-p2-kind">
              <option value="bar_chart">bar_chart</option>
              <option value="line_chart">line_chart</option>
              <option value="metric_grid">metric_grid</option>
              <option value="dashboard">dashboard</option>
              <option value="graph">graph</option>
              <option value="infographic">infographic</option>
            </select>
            <select bind:value={p2Author}>
              <option value="gemini">gemini</option>
              <option value="codex">codex</option>
              <option value="claude">claude</option>
              <option value="user">user</option>
            </select>
            <input
              type="text"
              class="input-flex"
              placeholder="Visual title…"
              bind:value={p2Title}
              data-testid="tvp-p2-title"
            />
            <button type="submit" class="btn btn-primary btn-xs" data-testid="tvp-p2-submit">
              Add Visual
            </button>
          </div>
          <textarea class="json-input mono" rows="5" bind:value={p2Json}></textarea>
          {#if p2JsonError}
            <div class="error-inline">{p2JsonError}</div>
          {/if}
        </form>

        <div class="p2-gallery-head">
          <strong>Workspace Visuals ({store.tvpPlane2Items.length})</strong>
          <span class="muted-note">Agents can also embed inline <code>```tvp</code> JSON blocks directly in chat replies.</span>
          {#if store.tvpPlane2Items.length > 0}
            <button type="button" class="btn btn-ghost btn-xs" onclick={() => store.clearTvpPlane(2)}>
              Clear Plane 2
            </button>
          {/if}
        </div>

        {#if store.tvpPlane2Items.length === 0}
          <div class="empty-state">
            No Plane 2 visuals yet. Pick a preset above or submit a TVP chart/graph payload.
          </div>
        {:else}
          <div class="p2-grid">
            {#each store.tvpPlane2Items as item (item.id)}
              <div class="p2-item-wrap">
                <TvpCard
                  kind={item.kind}
                  title={item.title}
                  author={item.author}
                  color={item.color}
                  payload={item.payload}
                />
                <div class="p2-item-foot">
                  <span class="mono">{item.updatedAt}</span>
                  <button type="button" class="btn btn-ghost btn-xs" onclick={() => store.deleteTvpItem(item.id)}>
                    Delete
                  </button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  {/if}
</section>

<style>
  .visuals-view {
    height: 100%;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    overflow-y: auto;
  }

  .view-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .view-header h2 {
    margin: 0;
    font-size: 15px;
  }

  .subtitle {
    margin: 2px 0 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .plane-tabs {
    display: inline-flex;
    gap: 4px;
  }

  .error-banner {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: var(--err-bg);
    border: 1px solid var(--err-border);
    color: var(--err-fg);
    font-size: 12px;
  }

  .notice-bar {
    padding: 6px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--warn-border);
    color: var(--warn-fg);
    font-size: 11.5px;
  }

  .notice-bar.status-ok {
    border-color: var(--ok-fg);
    color: var(--ok-fg);
  }

  .notice-bar.privacy-bar {
    border-color: var(--accent);
    color: var(--text-primary);
  }

  .panel-drawer {
    padding: 9px 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: 12px;
  }

  .drawer-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .drawer-inline {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .layout-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .layout-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
  }

  .layout-chip-title {
    font-weight: 600;
    font-size: 11.5px;
  }

  .voice-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: center;
  }

  .mic-status {
    font-size: 11px;
    color: var(--text-muted);
  }

  .mic-meter {
    height: 6px;
    border-radius: 999px;
    background: var(--bg-canvas);
    border: 1px solid var(--border);
    overflow: hidden;
  }

  .mic-meter-fill {
    height: 100%;
    background: linear-gradient(90deg, #56d364, #f0a875, #f85149);
    transition: width 80ms linear;
  }

  .caption-strip {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    background: #0d1117f2;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    font-size: 12px;
    color: #e6edf3;
    flex-wrap: wrap;
  }

  .caption-test {
    margin-left: auto;
    min-width: 180px;
  }

  .layer-filter-row {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }

  .group-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 5px 7px;
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--accent);
    font-size: 11px;
  }

  .layer-item.locked {
    border-color: var(--warn-border);
  }

  .layer-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plane1-layout {
    display: grid;
    grid-template-columns: 1fr 260px;
    gap: 12px;
    flex: 1;
    min-height: 440px;
  }

  .canvas-column {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }

  .toolbar {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .desktop-bar {
    padding: 6px 8px;
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font-size: 11.5px;
  }

  .bar-tag {
    color: var(--text-muted);
    font-size: 11px;
  }

  .divider {
    width: 1px;
    height: 16px;
    background: var(--border);
    margin: 0 2px;
  }

  .field-inline {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .input-sm,
  .input-flex,
  select {
    background: var(--bg-canvas);
    color: var(--text-primary);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    padding: 4px 7px;
    font-size: 12px;
  }

  .input-flex {
    flex: 1;
    min-width: 140px;
  }

  .stage {
    position: relative;
    flex: 1;
    min-height: 360px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: #0a0d12;
    overflow: hidden;
    cursor: crosshair;
  }

  .stage-bg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
    pointer-events: none;
  }

  .stage-grid {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    font-size: 12px;
    background-image:
      linear-gradient(to right, rgba(255, 255, 255, 0.03) 1px, transparent 1px),
      linear-gradient(to bottom, rgba(255, 255, 255, 0.03) 1px, transparent 1px);
    background-size: 28px 28px;
    pointer-events: none;
  }

  .stage-grid.grid-snapping {
    background-image:
      linear-gradient(to right, rgba(88, 166, 255, 0.14) 1px, transparent 1px),
      linear-gradient(to bottom, rgba(88, 166, 255, 0.14) 1px, transparent 1px);
    background-size: 5% 5%;
  }

  .stage-svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }

  .inspector-col {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    overflow-y: auto;
  }

  .inspector-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12.5px;
  }

  .layer-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .layer-item {
    padding: 7px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .layer-item.hidden {
    opacity: 0.55;
  }

  .layer-top {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .layer-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .layer-actions {
    display: flex;
    gap: 4px;
  }

  .plane2-layout {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .p2-form {
    padding: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .form-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    flex-wrap: wrap;
  }

  .preset-btns {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }

  .json-input {
    width: 100%;
    background: var(--bg-canvas);
    color: var(--text-primary);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    padding: 8px;
    font-size: 11.5px;
    resize: vertical;
  }

  .error-inline {
    color: var(--err-fg);
    font-size: 11.5px;
  }

  .p2-gallery-head {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    font-size: 12.5px;
  }

  .p2-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
    gap: 10px;
  }

  .p2-item-wrap {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .p2-item-foot {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 10.5px;
    color: var(--text-muted);
    padding: 0 2px;
  }

  .muted-note {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .empty-state {
    padding: 20px;
    text-align: center;
    color: var(--text-muted);
    border: 1px dashed var(--border);
    border-radius: var(--radius-md);
    font-size: 12.5px;
  }

  @media (max-width: 900px) {
    .plane1-layout {
      grid-template-columns: 1fr;
    }
  }
</style>
