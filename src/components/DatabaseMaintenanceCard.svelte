<script lang="ts">
  import { resolveBackend } from '../lib/ipc';
  import { formatBytes } from '../lib/diagnostics';
  import type { DbBackupInfo, DbIntegrityReport, SystemDiagnostics, TandemBackend } from '../lib/types';

  let { backend }: { backend?: TandemBackend } = $props();

  const api = $derived(backend ?? resolveBackend());

  let integrity = $state<DbIntegrityReport | null>(null);
  let backups = $state<DbBackupInfo[]>([]);
  let diag = $state<SystemDiagnostics | null>(null);
  let busy = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let err = $state<string | null>(null);
  let confirmRestore = $state<string | null>(null);

  async function runIntegrity(): Promise<void> {
    if (!api.dbIntegrityCheck) {
      err = 'Integrity check unavailable in this runtime.';
      return;
    }
    busy = 'integrity';
    err = null;
    try {
      integrity = await api.dbIntegrityCheck();
      notice = integrity.ok
        ? `Database healthy (${integrity.tables.length} tables, ${formatBytes(integrity.fileSizeBytes)}).`
        : `Integrity check reported issues: ${integrity.integrityMessages.join(', ')}`;
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    } finally {
      busy = null;
    }
  }

  async function loadBackups(): Promise<void> {
    if (!api.dbBackupList) return;
    try {
      backups = await api.dbBackupList();
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    }
  }

  async function createBackup(): Promise<void> {
    if (!api.dbBackupCreate) {
      err = 'Backups unavailable in this runtime.';
      return;
    }
    busy = 'backup';
    err = null;
    try {
      const info = await api.dbBackupCreate();
      notice = `Created verified backup ${info.filename} (${formatBytes(info.sizeBytes)}).`;
      await loadBackups();
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    } finally {
      busy = null;
    }
  }

  async function restoreBackup(filename: string): Promise<void> {
    if (!api.dbBackupRestore) return;
    busy = 'restore';
    err = null;
    confirmRestore = null;
    try {
      integrity = await api.dbBackupRestore(filename);
      notice = `Restored ${filename}. Automatic safety backup saved before swap.`;
      await loadBackups();
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    } finally {
      busy = null;
    }
  }

  async function loadDiagnostics(): Promise<void> {
    if (!api.systemDiagnostics) return;
    try {
      diag = await api.systemDiagnostics();
    } catch {
      // Non-fatal
    }
  }

  $effect(() => {
    void loadBackups();
    void loadDiagnostics();
  });
</script>

<section class="db-card" aria-label="SQLite Database Integrity and Backups">
  <div class="db-head">
    <div>
      <h4>SQLite Database &amp; Recovery</h4>
      <p class="db-sub">Verify database integrity, create atomic <code>VACUUM INTO</code> snapshots, and restore safely.</p>
    </div>
    <div class="db-actions">
      <button type="button" class="btn btn-sm" disabled={busy !== null} onclick={() => void runIntegrity()}>
        {busy === 'integrity' ? 'Checking…' : 'Check Integrity'}
      </button>
      <button type="button" class="btn btn-sm btn-primary" disabled={busy !== null} onclick={() => void createBackup()}>
        {busy === 'backup' ? 'Backing up…' : 'Create Backup'}
      </button>
    </div>
  </div>

  {#if notice}
    <div class="db-banner ok" role="status">{notice}</div>
  {/if}
  {#if err}
    <div class="db-banner err" role="alert">{err}</div>
  {/if}

  {#if diag}
    <div class="db-meta-row">
      <span>PID <code>{diag.pid}</code></span>
      <span>{diag.os}/{diag.arch}</span>
      <span>v{diag.version}</span>
      <span>DB {formatBytes(diag.dbSizeBytes)}</span>
      <span>{diag.backupCount} backup(s)</span>
    </div>
  {/if}

  {#if integrity}
    <div class="db-report">
      <div class="db-report-head">
        <span class={['db-status', integrity.ok ? 'ok' : 'err']}>
          {integrity.ok ? '✓ PRAGMA integrity_check: OK' : '⚠ Integrity issue detected'}
        </span>
        <span class="mono">journal={integrity.journalMode} · fk_issues={integrity.foreignKeyIssues}</span>
      </div>
      <div class="db-tables">
        {#each integrity.tables as t (t.name)}
          <span class="db-table-chip">
            <span>{t.name}</span>
            <strong>{t.rows}</strong>
          </span>
        {/each}
      </div>
    </div>
  {/if}

  <div class="db-backups">
    <div class="db-backups-head">
      <span>Saved Backups ({backups.length})</span>
      <button type="button" class="db-link" onclick={() => void loadBackups()}>Refresh</button>
    </div>
    {#if backups.length === 0}
      <p class="db-empty">No backups created yet. Snapshots are stored locally with 0600 permissions.</p>
    {:else}
      <ul class="db-backup-list">
        {#each backups.slice(0, 8) as b (b.filename)}
          <li class="db-backup-item">
            <span class="mono db-bname">{b.filename}</span>
            <span class="db-bsize">{formatBytes(b.sizeBytes)}</span>
            {#if confirmRestore === b.filename}
              <span class="db-confirm">
                <button type="button" class="btn btn-sm btn-danger" disabled={busy !== null} onclick={() => void restoreBackup(b.filename)}>
                  Confirm Restore
                </button>
                <button type="button" class="btn btn-sm" onclick={() => (confirmRestore = null)}>Cancel</button>
              </span>
            {:else}
              <button type="button" class="btn btn-sm" disabled={busy !== null} onclick={() => (confirmRestore = b.filename)}>
                Restore
              </button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>

<style>
  .db-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 16px;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border);
    background: var(--bg-surface);
  }

  .db-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .db-head h4 {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .db-sub {
    margin: 3px 0 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .db-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .db-banner {
    padding: 7px 10px;
    border-radius: var(--radius-md);
    font-size: 11.5px;
  }

  .db-banner.ok {
    background: var(--gemini-bg);
    border: 1px solid var(--gemini-border);
    color: var(--gemini-fg);
  }

  .db-banner.err {
    background: var(--err-bg);
    border: 1px solid var(--err-border);
    color: var(--err-fg);
  }

  .db-meta-row {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    font-size: 11px;
    color: var(--text-secondary);
  }

  .db-report {
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .db-report-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    font-size: 11.5px;
  }

  .db-status.ok {
    color: var(--gemini-fg);
    font-weight: 600;
  }

  .db-status.err {
    color: var(--err-fg);
    font-weight: 600;
  }

  .db-tables {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .db-table-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 8px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--bg-surface);
    font-size: 11px;
    color: var(--text-secondary);
  }

  .db-table-chip strong {
    color: var(--text-primary);
    font-family: var(--font-mono);
  }

  .db-backups-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
    margin-bottom: 6px;
  }

  .db-link {
    border: none;
    background: transparent;
    color: var(--accent-fg);
    font-size: 11px;
    cursor: pointer;
  }

  .db-empty {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .db-backup-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .db-backup-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 9px;
    border-radius: var(--radius-md);
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    font-size: 11.5px;
  }

  .db-bname {
    flex: 1;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .db-bsize {
    color: var(--text-muted);
    font-size: 11px;
  }

  .db-confirm {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .btn-danger {
    background: var(--err-bg);
    border-color: var(--err-border);
    color: var(--err-fg);
  }
</style>
