import { describe, expect, it } from 'vitest';
import {
  appendPermissionAuditEntry,
  buildDiagnosticReport,
  clearGeneratedCaches,
  computeLocalStorageBreakdown,
  evaluateMemoryHealth,
  formatBytes,
  redactSecrets,
  revokeAllTempPermissions,
  TEMP_GRANTS_STORAGE_KEY,
} from './diagnostics';

function createMemoryStorage(initial: Record<string, string> = {}): Storage {
  const map = new Map<string, string>(Object.entries(initial));
  return {
    get length() {
      return map.size;
    },
    clear() {
      map.clear();
    },
    getItem(key: string) {
      return map.has(key) ? map.get(key)! : null;
    },
    key(index: number) {
      return Array.from(map.keys())[index] ?? null;
    },
    removeItem(key: string) {
      map.delete(key);
    },
    setItem(key: string, value: string) {
      map.set(key, String(value));
    },
  };
}

describe('diagnostics helpers', () => {
  it('redacts API keys, bearer tokens, private keys, and secret assignments', () => {
    const sample = [
      'OPENAI=sk-abcdefghijklmnopqrstuvwxyz1234',
      'Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc',
      'ghp_1234567890abcdefghijklmnop',
      'password=supersecretpassword',
      'normal text stays intact',
    ].join('\n');

    const result = redactSecrets(sample);
    expect(result.redactionCount).toBeGreaterThanOrEqual(4);
    expect(result.text).not.toContain('sk-abcdefghijklmnopqrstuvwxyz1234');
    expect(result.text).not.toContain('ghp_1234567890abcdefghijklmnop');
    expect(result.text).not.toContain('supersecretpassword');
    expect(result.text).toContain('normal text stays intact');
  });

  it('computes storage breakdown and clears only ephemeral caches', () => {
    const storage = createMemoryStorage({
      'tandem.renaissance.settings.v1': '{"version":1}',
      'tandem.conversation.meta.v1': '{"folders":{}}',
      'tandem.composer.history.v1': '["hello","world"]',
      'tandem.dev.cmdHistory.v1': '["npm test"]',
    });

    const before = computeLocalStorageBreakdown(storage);
    expect(before.totalKeys).toBe(4);
    expect(before.clearableKeys).toBe(2);

    const cleared = clearGeneratedCaches(storage);
    expect(cleared.removedKeys.sort()).toEqual([
      'tandem.composer.history.v1',
      'tandem.dev.cmdHistory.v1',
    ]);
    expect(storage.getItem('tandem.renaissance.settings.v1')).toBe('{"version":1}');
    expect(storage.getItem('tandem.conversation.meta.v1')).toBe('{"folders":{}}');
  });

  it('formats byte counts cleanly', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(2048)).toBe('2.0 KB');
  });

  it('records permission audit entries and revokes temporary grants', () => {
    const storage = createMemoryStorage({
      [TEMP_GRANTS_STORAGE_KEY]: JSON.stringify([
        { id: 'g1', scope: 'dev.run', grantedAt: '2026-12-23T00:00:00Z', expiresAt: '2026-12-23T01:00:00Z' },
      ]),
    });

    appendPermissionAuditEntry('privacy.profile', 'Switched to strict', storage);
    const revoked = revokeAllTempPermissions(storage);
    expect(revoked.revokedCount).toBe(1);
    expect(storage.getItem(TEMP_GRANTS_STORAGE_KEY)).toBeNull();
    expect(revoked.auditLog[0].action).toBe('permissions.revoke_all');
    expect(revoked.auditLog[1].action).toBe('privacy.profile');
  });

  it('builds redacted diagnostic reports', () => {
    const storage = createMemoryStorage({ 'tandem.renaissance.settings.v1': '{}' });
    const report = buildDiagnosticReport({
      mode: 'browser-fixture',
      counters: { chats: 2, tasks: 3, terminals: 2, tvpItems: 1, agentsOnline: 2, agentsTotal: 3 },
      settings: { 'general.defaultWorkspace': '/tmp/api_key=sk-1234567890abcdefghijklmnop' },
      memory: evaluateMemoryHealth(512),
      storage: computeLocalStorageBreakdown(storage),
      auditLog: [],
    });

    expect(report.redactionCount).toBeGreaterThanOrEqual(1);
    expect(report.json).not.toContain('sk-1234567890abcdefghijklmnop');
    expect(report.json).toContain('tandem.diagnostics.v1');
  });
});
