<script lang="ts">
  import { onMount } from 'svelte';
  import AgentPulseDrawer from './components/AgentPulseDrawer.svelte';
  import AgentsView from './components/AgentsView.svelte';
  import ChatsView from './components/ChatsView.svelte';
  import CommandPalette from './components/CommandPalette.svelte';
  import DevView from './components/DevView.svelte';
  import ExternalConfirmModal from './components/ExternalConfirmModal.svelte';
  import HandoffDeliveryModal from './components/HandoffDeliveryModal.svelte';
  import HandoffView from './components/HandoffView.svelte';
  import LocalModelsView from './components/LocalModelsView.svelte';
  import SettingsView from './components/SettingsView.svelte';
  import ShortcutsModal from './components/ShortcutsModal.svelte';
  import StudioDock from './components/StudioDock.svelte';
  import TasksView from './components/TasksView.svelte';
  import TerminalsView from './components/TerminalsView.svelte';
  import VisualsView from './components/VisualsView.svelte';
  import { appendPermissionAuditEntry } from './lib/diagnostics';
  import { resolveBackend } from './lib/ipc';
  import {
    applyAppearanceSettings,
    importSettingsJson,
    loadSettings,
    saveSettings,
    type SettingsValues,
  } from './lib/settings';
  import { createTandemStore } from './lib/store.svelte';
  import type { TerminalFactory } from './lib/terminalAdapter';
  import type { DensityMode, TandemBackend, TimestampFormat, WorkspaceView } from './lib/types';

  let {
    backend,
    terminalFactory,
  }: {
    backend?: TandemBackend;
    terminalFactory?: TerminalFactory;
  } = $props();

  const store = $derived(createTandemStore(backend ?? resolveBackend()));

  let settings = $state<SettingsValues>(loadSettings());
  let paletteOpen = $state(false);
  let pulseOpen = $state(false);
  let settingsJumpQuery = $state('');
  let persistTimer: ReturnType<typeof setTimeout> | null = null;

  const sidebarCollapsed = $derived(settings['appearance.sidebarLayout'] === 'collapsed');
  const currentTheme = $derived(String(settings['appearance.theme'] ?? 'dark'));

  function scheduleBackendSettingsSave(next: SettingsValues): void {
    const activeBackend = backend ?? resolveBackend();
    if (!activeBackend.saveAppSettings) return;
    if (persistTimer) clearTimeout(persistTimer);
    persistTimer = setTimeout(() => {
      void activeBackend.saveAppSettings?.(JSON.stringify(next)).catch(() => {
        // Non-fatal: localStorage retains immediate settings copy.
      });
    }, 300);
  }

  function updateSetting(id: string, value: boolean | string | number): void {
    const previous = settings[id];
    settings = { ...settings, [id]: value };
    saveSettings(settings);
    applyAppearanceSettings(settings);
    scheduleBackendSettingsSave(settings);
    if (id.startsWith('privacy.') && previous !== value) {
      appendPermissionAuditEntry(id, `Changed from "${String(previous)}" to "${String(value)}".`);
    }
    if (id === 'appearance.density') {
      store.density = value as DensityMode;
    } else if (id === 'conversations.timestampFormat') {
      store.timestampFormat = value as TimestampFormat;
    }
  }

  function replaceSettings(next: SettingsValues): void {
    settings = next;
    saveSettings(settings);
    applyAppearanceSettings(settings);
    scheduleBackendSettingsSave(next);
    store.density = (next['appearance.density'] as DensityMode) ?? 'comfortable';
    store.timestampFormat = (next['conversations.timestampFormat'] as TimestampFormat) ?? 'utc';
  }

  function toggleSidebar(): void {
    updateSetting('appearance.sidebarLayout', sidebarCollapsed ? 'expanded' : 'collapsed');
  }

  function cycleTheme(): void {
    const order = ['dark', 'light', 'system'];
    const idx = order.indexOf(currentTheme);
    const next = order[(idx + 1) % order.length];
    updateSetting('appearance.theme', next);
  }

  function jumpToSetting(query: string): void {
    settingsJumpQuery = query;
    store.activeView = 'settings';
  }

  const viewByKey: Record<string, WorkspaceView> = {
    '1': 'chats',
    '2': 'terminals',
    '3': 'handoffs',
    '4': 'models',
    '5': 'agents',
    '6': 'settings',
    '7': 'tasks',
    '8': 'dev',
    '9': 'visuals',
  };

  function isInsideTerminal(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    return Boolean(target.closest('.terminal-viewport') || target.closest('.xterm'));
  }

  function isEditableElement(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    const tag = target.tagName;
    return (
      tag === 'INPUT' ||
      tag === 'TEXTAREA' ||
      tag === 'SELECT' ||
      target.isContentEditable ||
      isInsideTerminal(target)
    );
  }

  function handleGlobalKeydown(event: KeyboardEvent): void {
    const inTerminal = isInsideTerminal(event.target);

    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      paletteOpen = !paletteOpen;
      return;
    }

    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'b' && !inTerminal) {
      event.preventDefault();
      toggleSidebar();
      return;
    }

    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'j' && !inTerminal) {
      event.preventDefault();
      pulseOpen = !pulseOpen;
      return;
    }

    if (event.key === 'Escape') {
      if (paletteOpen) {
        paletteOpen = false;
        event.preventDefault();
        return;
      }
      if (pulseOpen) {
        pulseOpen = false;
        event.preventDefault();
        return;
      }
      if (store.pendingExternalConfirm) {
        store.cancelExternalAction();
        event.preventDefault();
        return;
      }
      if (store.handoffPreview && !store.handoffSending) {
        store.cancelHandoffPreview();
        event.preventDefault();
        return;
      }
      if (store.shortcutsOpen) {
        store.shortcutsOpen = false;
        event.preventDefault();
        return;
      }
      if (inTerminal) {
        return;
      }
      if (document.activeElement instanceof HTMLElement && isEditableElement(document.activeElement)) {
        document.activeElement.blur();
      }
      return;
    }

    if (
      event.altKey &&
      !event.metaKey &&
      !event.ctrlKey &&
      store.activeView === 'terminals'
    ) {
      if (event.code === 'Digit1' || event.key === '1') {
        event.preventDefault();
        store.focusPane('codex', true);
        return;
      }
      if (event.code === 'Digit2' || event.key === '2') {
        event.preventDefault();
        store.focusPane('gemini', true);
        return;
      }
    }

    if (inTerminal) {
      return;
    }

    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'r') {
      event.preventDefault();
      void store.refreshAll();
      return;
    }

    if ((event.metaKey || event.ctrlKey) && event.shiftKey && event.key.toLowerCase() === 's') {
      event.preventDefault();
      store.swapDirection();
      return;
    }

    if (isEditableElement(event.target) || event.metaKey || event.ctrlKey || event.altKey) {
      return;
    }

    if (event.key === '?') {
      event.preventDefault();
      store.shortcutsOpen = !store.shortcutsOpen;
      return;
    }

    if (event.key === '/' && store.activeView === 'handoffs') {
      const input = document.getElementById('handoff-filter-input');
      if (input instanceof HTMLInputElement) {
        event.preventDefault();
        input.focus();
      }
      return;
    }

    const nextView = viewByKey[event.key];
    if (nextView) {
      event.preventDefault();
      store.activeView = nextView;
    }
  }

  onMount(() => {
    const activeStore = store;
    const activeBackend = backend ?? resolveBackend();
    applyAppearanceSettings(settings);
    activeStore.density = (settings['appearance.density'] as DensityMode) ?? activeStore.density;
    activeStore.timestampFormat =
      (settings['conversations.timestampFormat'] as TimestampFormat) ?? activeStore.timestampFormat;

    // Hydrate persisted settings from SQLite preferences table if available.
    if (activeBackend.loadAppSettings) {
      void activeBackend
        .loadAppSettings()
        .then((raw) => {
          if (!raw) return;
          const parsed = importSettingsJson(raw, settings);
          if (parsed.ok && parsed.updatedCount > 0) {
            settings = parsed.values;
            saveSettings(settings);
            applyAppearanceSettings(settings);
            activeStore.density = (settings['appearance.density'] as DensityMode) ?? 'comfortable';
            activeStore.timestampFormat =
              (settings['conversations.timestampFormat'] as TimestampFormat) ?? 'utc';
          }
        })
        .catch(() => {
          // Graceful fallback to localStorage settings.
        });
    }

    void activeStore.init();
    return () => {
      if (persistTimer) clearTimeout(persistTimer);
      activeStore.dispose();
    };
  });
</script>

<svelte:window onkeydown={handleGlobalKeydown} />

<div class="t2-shell">
  <StudioDock
    {store}
    theme={currentTheme}
    {pulseOpen}
    threadsCollapsed={sidebarCollapsed}
    onTogglePulse={() => (pulseOpen = !pulseOpen)}
    onOpenPalette={() => (paletteOpen = true)}
    onCycleTheme={cycleTheme}
    onToggleThreads={toggleSidebar}
  />

  {#if store.mode === 'browser-fixture'}
    <div class="fixture-banner" role="status" data-testid="browser-fixture-banner">
      <span>
        <strong>Browser Fixture Mode:</strong> Simulated in-memory workspace — changes are not persisted to SQLite.
      </span>
      <span class="mono">Isolated preview</span>
    </div>
  {/if}

  <div class="t2-body-row">
    <main class="t2-stage">
      {#key store.activeView}
        <div class="t2-view-enter">
          {#if store.activeView === 'chats'}
            <ChatsView {store} />
          {:else if store.activeView === 'tasks'}
            <TasksView {store} />
          {:else if store.activeView === 'dev'}
            <DevView {store} />
          {:else if store.activeView === 'visuals'}
            <VisualsView {store} {settings} onUpdateSetting={updateSetting} />
          {:else if store.activeView === 'terminals'}
            <TerminalsView {store} {terminalFactory} />
          {:else if store.activeView === 'handoffs'}
            <HandoffView {store} />
          {:else if store.activeView === 'models'}
            <LocalModelsView {store} />
          {:else if store.activeView === 'agents'}
            <AgentsView {store} />
          {:else}
            <SettingsView
              {store}
              {settings}
              initialQuery={settingsJumpQuery}
              onUpdateSetting={updateSetting}
              onReplaceSettings={replaceSettings}
            />
          {/if}
        </div>
      {/key}
    </main>

    <AgentPulseDrawer {store} open={pulseOpen} onClose={() => (pulseOpen = false)} />
  </div>

  <HandoffDeliveryModal {store} />
  <ExternalConfirmModal {store} />
  <ShortcutsModal open={store.shortcutsOpen} onclose={() => (store.shortcutsOpen = false)} />
  <CommandPalette
    open={paletteOpen}
    {store}
    onclose={() => (paletteOpen = false)}
    onToggleSidebar={toggleSidebar}
    onToggleTheme={cycleTheme}
    onSelectSetting={jumpToSetting}
  />
</div>
