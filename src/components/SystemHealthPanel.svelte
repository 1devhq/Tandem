<script lang="ts">
  import DatabaseMaintenanceCard from './DatabaseMaintenanceCard.svelte';
  import {
    buildDiagnosticReport,
    buildPortableWorkspaceConfig,
    clearGeneratedCaches,
    computeLocalStorageBreakdown,
    evaluateMemoryHealth,
    formatBytes,
    loadPermissionAuditLog,
    loadTempPermissionGrants,
    revokeAllTempPermissions,
    type PermissionAuditEntry,
    type StorageBreakdown,
  } from '../lib/diagnostics';
  import type { SettingsValues } from '../lib/settings';
  import type { TandemStore } from '../lib/store.svelte';

  let {
    store,
    settings,
  }: {
    store: TandemStore;
    settings: SettingsValues;
  } = $props();

  let storage = $state<StorageBreakdown>(computeLocalStorageBreakdown());
  let auditLog = $state<PermissionAuditEntry[]>(loadPermissionAuditLog());
  let tempGrantCount = $state<number>(loadTempPermissionGrants().length);
  let showAuditLog = $state(false);
  let showDiagnosticPreview = $state(false);
  let diagnosticPreview = $state('');
  let lastRedactionCount = $state<number | null>(null);
  let feedback = $state<string | null>(null);
  let feedbackError = $state<string | null>(null);

  const memoryThresholdMb = $derived(Number(settings['data.memoryWarningThresholdMb'] ?? 1024));
  const maxLiveTraceEvents = $derived(Number(settings['data.maxLiveTraceEvents'] ?? 200));
  const streamRenderIntervalMs = $derived(Number(settings['data.streamRenderIntervalMs'] ?? 50));
  const permissionProfile = $derived(String(settings['privacy.workspacePermissionProfile'] ?? 'balanced'));

  const memory = $derived(evaluateMemoryHealth(memoryThresholdMb));

  const counters = $derived({
    chats: store.chats.length,
    tasks: store.tasks.length,
    terminals: Object.keys(store.panes ?? {}).length,
    tvpItems: store.tvpItems.length,
    agentsOnline: store.agents.filter((a) => a.available).length,
    agentsTotal: store.agents.length,
  });

  function refreshMetrics(): void {
    storage = computeLocalStorageBreakdown();
    auditLog = loadPermissionAuditLog();
    tempGrantCount = loadTempPermissionGrants().length;
    flash('Metrics refreshed.');
  }

  function flash(msg: string): void {
    feedbackError = null;
    feedback = msg;
  }

  function flashErr(msg: string): void {
    feedback = null;
    feedbackError = msg;
  }

  function downloadJson(filename: string, content: string): void {
    const blob = new Blob([content], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.click();
    URL.revokeObjectURL(url);
  }

  function handleExportDiagnostics(): void {
    try {
      storage = computeLocalStorageBreakdown();
      const report = buildDiagnosticReport({
        mode: store.mode,
        counters,
        settings,
        memory,
        storage,
        auditLog,
      });
      diagnosticPreview = report.json;
      lastRedactionCount = report.redactionCount;
      downloadJson(
        `tandem-diagnostics-${new Date().toISOString().slice(0, 10)}.json`,
        report.json
      );
      flash(
        `Exported redacted diagnostics (${report.redactionCount} secret pattern(s) redacted).`
      );
    } catch {
      flashErr('Failed to export diagnostics.');
    }
  }

  async function handleCopyDiagnostics(): Promise<void> {
    try {
      storage = computeLocalStorageBreakdown();
      const report = buildDiagnosticReport({
        mode: store.mode,
        counters,
        settings,
        memory,
        storage,
        auditLog,
      });
      diagnosticPreview = report.json;
      lastRedactionCount = report.redactionCount;
      await navigator.clipboard.writeText(report.json);
      flash(`Copied redacted diagnostics (${report.redactionCount} redaction(s)).`);
    } catch {
      flashErr('Clipboard unavailable. Use Export JSON instead.');
    }
  }

  function handlePreviewDiagnostics(): void {
    if (showDiagnosticPreview) {
      showDiagnosticPreview = false;
      return;
    }
    storage = computeLocalStorageBreakdown();
    const report = buildDiagnosticReport({
      mode: store.mode,
      counters,
      settings,
      memory,
      storage,
      auditLog,
    });
    diagnosticPreview = report.json;
    lastRedactionCount = report.redactionCount;
    showDiagnosticPreview = true;
  }

  function handleClearCaches(): void {
    const result = clearGeneratedCaches();
    storage = computeLocalStorageBreakdown();
    if (result.removedKeys.length === 0) {
      flash('No generated cache or history keys to clear.');
      return;
    }
    flash(
      `Cleared ${result.removedKeys.length} cache/history item(s) (${formatBytes(result.freedBytes)}). Conversations, SQLite data, and settings were untouched.`
    );
  }

  function handleExportWorkspaceConfig(): void {
    try {
      const exported = buildPortableWorkspaceConfig({ settings });
      downloadJson(
        `tandem-workspace-config-${new Date().toISOString().slice(0, 10)}.json`,
        exported.json
      );
      flash(
        `Exported portable workspace config (${exported.redactionCount} redaction(s)).`
      );
    } catch {
      flashErr('Failed to export portable workspace config.');
    }
  }

  function handleRevokeTempGrants(): void {
    const result = revokeAllTempPermissions();
    auditLog = result.auditLog;
    tempGrantCount = 0;
    flash(
      result.revokedCount > 0
        ? `Revoked ${result.revokedCount} temporary permission grant(s).`
        : 'No active temporary permission grants found.'
    );
  }

  function barWidthPct(bytes: number): number {
    if (storage.totalBytes <= 0 || bytes <= 0) return 0;
    return Math.max(2, Math.min(100, Math.round((bytes / storage.totalBytes) * 100)));
  }
</script>

<section class="health-panel" aria-label="System health, storage, and diagnostics" data-testid="system-health-panel">
  <div class="group-header">
    <div>
      <h3>System Health, Storage &amp; Diagnostics</h3>
      <p class="group-desc">
        Local-only telemetry, secret-redacted diagnostic exports, safe cache cleanup, and permission audit log.
      </p>
    </div>
    <button type="button" class="btn btn-xs" onclick={refreshMetrics}>
      Refresh
    </button>
  </div>

  {#if feedbackError}
    <div class="alert alert-error" role="alert">
      <span>{feedbackError}</span>
      <button type="button" class="btn btn-xs" onclick={() => (feedbackError = null)}>Dismiss</button>
    </div>
  {:else if feedback}
    <div class="alert status-banner" role="status" aria-live="polite">
      <span>{feedback}</span>
      <button type="button" class="btn btn-ghost btn-xs" onclick={() => (feedback = null)}>Dismiss</button>
    </div>
  {/if}

  <!-- Native SQLite Integrity, Backups & Recovery -->
  <DatabaseMaintenanceCard />

  <!-- Performance & Memory Monitor -->
  <div class="health-card">
    <div class="card-head">
      <span class="card-title">Performance &amp; Memory</span>
      <span
        class={['status-chip', memory.status === 'warning' ? 'is-warn' : memory.status === 'ok' ? 'is-ok' : '']}
      >
        {memory.status === 'warning'
          ? 'Warning'
          : memory.status === 'ok'
            ? 'Healthy'
            : 'N/A'}
      </span>
    </div>
    <p class="card-note">{memory.message}</p>
    <div class="metric-row">
      <div class="metric-box">
        <span class="metric-val mono">{counters.chats}</span>
        <span class="metric-lbl">Chats</span>
      </div>
      <div class="metric-box">
        <span class="metric-val mono">{counters.tasks}</span>
        <span class="metric-lbl">Tasks</span>
      </div>
      <div class="metric-box">
        <span class="metric-val mono">{counters.terminals}</span>
        <span class="metric-lbl">Terminals</span>
      </div>
      <div class="metric-box">
        <span class="metric-val mono">{counters.tvpItems}</span>
        <span class="metric-lbl">TVP Items</span>
      </div>
      <div class="metric-box">
        <span class="metric-val mono">{counters.agentsOnline}/{counters.agentsTotal}</span>
        <span class="metric-lbl">Agents Ready</span>
      </div>
      <div class="metric-box">
        <span class="metric-val mono">{maxLiveTraceEvents}</span>
        <span class="metric-lbl">Trace Cap</span>
      </div>
      <div class="metric-box">
        <span class="metric-val mono">{streamRenderIntervalMs}ms</span>
        <span class="metric-lbl">Render Tick</span>
      </div>
    </div>
  </div>

  <!-- Storage Breakdown & Cache Clearing -->
  <div class="health-card">
    <div class="card-head">
      <div>
        <span class="card-title">Browser Local Storage Breakdown</span>
        <span class="meta-inline mono">{formatBytes(storage.totalBytes)} across {storage.totalKeys} keys</span>
      </div>
      <button
        type="button"
        class="btn btn-xs"
        data-testid="clear-caches-btn"
        onclick={handleClearCaches}
        disabled={storage.clearableKeys === 0}
      >
        Clear Generated Caches ({formatBytes(storage.clearableBytes)})
      </button>
    </div>
    <p class="card-note">
      Clears only ephemeral history &amp; cache keys. Never deletes conversations, SQLite records, settings, saved teams, templates, or visual layouts.
    </p>

    <div class="storage-list">
      {#each storage.categories as cat (cat.id)}
        <div class="storage-row">
          <div class="storage-label">
            <span>{cat.label}</span>
            {#if cat.clearable}
              <span class="clearable-pill">Clearable</span>
            {/if}
          </div>
          <div class="storage-bar-wrap" aria-hidden="true">
            <div class={['storage-bar', { clearable: cat.clearable }]} style="width: {barWidthPct(cat.bytes)}%"></div>
          </div>
          <span class="storage-bytes mono">{formatBytes(cat.bytes)} ({cat.keyCount})</span>
        </div>
      {/each}
    </div>
  </div>

  <!-- Diagnostics & Portable Config -->
  <div class="health-card">
    <div class="card-head">
      <span class="card-title">Diagnostics &amp; Portable Config</span>
      {#if lastRedactionCount !== null}
        <span class="meta-inline mono">{lastRedactionCount} secret redaction(s)</span>
      {/if}
    </div>
    <p class="card-note">
      All exports run through secret redaction (API keys, bearer tokens, private keys, password/secret assignments) locally before download or copy.
    </p>
    <div class="action-row">
      <button type="button" class="btn btn-xs" data-testid="export-diagnostics-btn" onclick={handleExportDiagnostics}>
        Export Redacted Diagnostics
      </button>
      <button type="button" class="btn btn-xs" onclick={handleCopyDiagnostics}>
        Copy Redacted Summary
      </button>
      <button type="button" class="btn btn-ghost btn-xs" onclick={handlePreviewDiagnostics}>
        {showDiagnosticPreview ? 'Hide Preview' : 'Preview JSON'}
      </button>
      <button type="button" class="btn btn-xs" onclick={handleExportWorkspaceConfig}>
        Export Workspace Config
      </button>
    </div>

    {#if showDiagnosticPreview}
      <pre class="diag-preview mono">{diagnosticPreview}</pre>
    {/if}
  </div>

  <!-- Privacy & Permission Audit -->
  <div class="health-card">
    <div class="card-head">
      <div>
        <span class="card-title">Privacy &amp; Permission Audit</span>
        <span class="meta-inline">Profile: <strong class="mono">{permissionProfile}</strong> · Temp grants: <strong class="mono">{tempGrantCount}</strong></span>
      </div>
      <div class="action-inline">
        <button type="button" class="btn btn-xs" data-testid="revoke-grants-btn" onclick={handleRevokeTempGrants}>
          Revoke Temp Grants
        </button>
        <button type="button" class="btn btn-ghost btn-xs" onclick={() => (showAuditLog = !showAuditLog)}>
          {showAuditLog ? 'Hide Log' : `Audit Log (${auditLog.length})`}
        </button>
      </div>
    </div>

    {#if showAuditLog}
      {#if auditLog.length === 0}
        <p class="card-note">No permission changes recorded locally yet.</p>
      {:else}
        <ul class="audit-list">
          {#each auditLog.slice(0, 15) as entry (entry.id)}
            <li class="audit-item">
              <span class="audit-time mono">{entry.timestamp.slice(0, 19).replace('T', ' ')}</span>
              <span class="audit-action mono">{entry.action}</span>
              <span class="audit-detail">{entry.detail}</span>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </div>

  <!-- Runtime & Backend Toolchain Status -->
  <div class="health-card">
    <div class="card-head">
      <span class="card-title">Runtime &amp; IPC Contract</span>
    </div>
    <dl class="diag-list">
      <div class="diag-row">
        <dt>Transport Mode</dt>
        <dd class="mono">
          {store.mode === 'live'
            ? 'live (Tauri IPC -> SQLite + PTYs)'
            : 'browser-fixture (isolated, in-memory)'}
        </dd>
      </div>
      <div class="diag-row">
        <dt>Authentication</dt>
        <dd>Existing local CLI logins only. No provider API keys or credential storage.</dd>
      </div>
      <div class="diag-row">
        <dt>Security Invariant</dt>
        <dd>Settings never expand access modes, filesystem scope, or OS permissions.</dd>
      </div>
      <div class="diag-row">
        <dt>Native Rust IPC</dt>
        <dd>SQLite integrity checks, automated backups, and native updates await host <code>libgit2</code>/<code>llhttp</code> dylib repair.</dd>
      </div>
    </dl>
  </div>
</section>

<style>
  .health-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-top: 8px;
  }

  .group-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  h3 {
    margin: 0;
    font-size: 13px;
    font-weight: 650;
  }

  .group-desc {
    margin: 2px 0 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .alert {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    font-size: 12px;
  }

  .alert-error {
    background: color-mix(in srgb, var(--danger, #ef4444) 14%, transparent);
    border: 1px solid color-mix(in srgb, var(--danger, #ef4444) 36%, transparent);
    color: var(--text-primary);
  }

  .status-banner {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 30%, transparent);
    color: var(--text-primary);
  }

  .health-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
  }

  .card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .card-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .meta-inline {
    margin-left: 8px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .card-note {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.4;
  }

  .status-chip {
    font-size: 10.5px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--bg-elevated, var(--bg-canvas));
    border: 1px solid var(--border);
    color: var(--text-muted);
  }

  .status-chip.is-ok {
    color: var(--success, #22c55e);
    border-color: color-mix(in srgb, var(--success, #22c55e) 35%, transparent);
  }

  .status-chip.is-warn {
    color: var(--warning, #f59e0b);
    border-color: color-mix(in srgb, var(--warning, #f59e0b) 45%, transparent);
  }

  .metric-row {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(84px, 1fr));
    gap: 6px;
  }

  .metric-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 6px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-canvas);
  }

  .metric-val {
    font-size: 13px;
    font-weight: 650;
    color: var(--text-primary);
  }

  .metric-lbl {
    font-size: 10px;
    color: var(--text-muted);
  }

  .storage-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .storage-row {
    display: grid;
    grid-template-columns: minmax(150px, 1.2fr) 1.5fr auto;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
  }

  .storage-label {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-primary);
  }

  .clearable-pill {
    font-size: 9.5px;
    padding: 1px 5px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--warning, #f59e0b) 16%, transparent);
    color: var(--warning, #f59e0b);
  }

  .storage-bar-wrap {
    height: 6px;
    border-radius: 999px;
    background: var(--bg-canvas);
    overflow: hidden;
    border: 1px solid var(--border);
  }

  .storage-bar {
    height: 100%;
    background: var(--accent);
    border-radius: 999px;
  }

  .storage-bar.clearable {
    background: var(--warning, #f59e0b);
  }

  .storage-bytes {
    font-size: 10.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .action-row,
  .action-inline {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .diag-preview {
    margin: 0;
    max-height: 220px;
    overflow: auto;
    padding: 8px 10px;
    font-size: 10.5px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-canvas);
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
  }

  .audit-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 180px;
    overflow-y: auto;
  }

  .audit-item {
    display: grid;
    grid-template-columns: 128px 145px 1fr;
    gap: 8px;
    font-size: 11px;
    padding: 4px 6px;
    border-radius: var(--radius-sm);
    background: var(--bg-canvas);
    border: 1px solid var(--border);
  }

  .audit-time {
    color: var(--text-muted);
  }

  .audit-action {
    color: var(--accent);
    font-weight: 600;
  }

  .audit-detail {
    color: var(--text-primary);
  }

  .diag-list {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .diag-row {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 10px;
    font-size: 11.5px;
  }

  .diag-row dt {
    color: var(--text-muted);
    font-weight: 500;
  }

  .diag-row dd {
    margin: 0;
    color: var(--text-primary);
  }
</style>
