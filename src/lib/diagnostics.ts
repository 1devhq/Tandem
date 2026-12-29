/**
 * Project Renaissance — Phase 6: Diagnostics, Redaction, Storage & Privacy Audit
 *
 * Pure, local-only helpers for secret redaction, localStorage usage breakdown,
 * safe cache clearing (never deletes conversations, SQLite data, or settings),
 * memory health checks, portable workspace config snapshots, and permission
 * change audit logs.
 */

export type StorageCategoryId =
  | 'settings'
  | 'conversations'
  | 'collaboration'
  | 'developer'
  | 'tvp'
  | 'caches'
  | 'other';

export interface StorageKeyEntry {
  key: string;
  bytes: number;
  category: StorageCategoryId;
  ephemeralCache: boolean;
}

export interface StorageCategorySummary {
  id: StorageCategoryId;
  label: string;
  bytes: number;
  keyCount: number;
  clearable: boolean;
}

export interface StorageBreakdown {
  totalBytes: number;
  totalKeys: number;
  clearableBytes: number;
  clearableKeys: number;
  categories: StorageCategorySummary[];
  entries: StorageKeyEntry[];
}

export interface RedactionResult {
  text: string;
  redactionCount: number;
}

export interface MemoryHealthSnapshot {
  supported: boolean;
  usedMb: number | null;
  limitMb: number | null;
  thresholdMb: number;
  status: 'ok' | 'warning' | 'unavailable';
  message: string;
}

export interface PermissionAuditEntry {
  id: string;
  timestamp: string;
  action: string;
  detail: string;
}

export interface TempPermissionGrant {
  id: string;
  scope: string;
  grantedAt: string;
  expiresAt: string;
}

export interface DiagnosticCounters {
  chats: number;
  tasks: number;
  terminals: number;
  tvpItems: number;
  agentsOnline: number;
  agentsTotal: number;
}

export const PERMISSION_AUDIT_STORAGE_KEY = 'tandem.privacy.audit.v1';
export const TEMP_GRANTS_STORAGE_KEY = 'tandem.privacy.tempGrants.v1';
export const MAX_AUDIT_ENTRIES = 100;

const CATEGORY_LABELS: Record<StorageCategoryId, string> = {
  settings: 'Settings & Preferences',
  conversations: 'Conversations & Composer',
  collaboration: 'Collaboration & Tasks',
  developer: 'Developer & Terminal',
  tvp: 'TVP & Voice',
  caches: 'Generated Caches & History',
  other: 'Other Local State',
};

const SECRET_PATTERNS: RegExp[] = [
  // OpenAI / Anthropic / similar API keys
  /\bsk-(?:ant-)?[A-Za-z0-9_-]{16,}\b/g,
  // GitHub tokens
  /\b(?:ghp|gho|ghu|ghs|ghr|github_pat)_[A-Za-z0-9_]{16,}\b/g,
  // Google API keys
  /\bAIza[0-9A-Za-z_-]{20,}\b/g,
  // Bearer headers
  /(\bBearer\s+)[A-Za-z0-9._~+/=-]{12,}/gi,
  // PEM private keys
  /-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----/g,
  // Generic key=value / token: value assignments
  /((?:api[_-]?key|access[_-]?token|refresh[_-]?token|auth[_-]?token|client[_-]?secret|password|secret)\s*[:=]\s*["']?)[^\s"',;]{6,}/gi,
];

/**
 * Redacts common secret patterns (API keys, bearer tokens, private keys, and
 * key/token/password assignments) before diagnostic output leaves memory.
 */
export function redactSecrets(input: string): RedactionResult {
  if (!input) return { text: '', redactionCount: 0 };
  let count = 0;
  let text = input;

  text = text.replace(SECRET_PATTERNS[4], () => {
    count += 1;
    return '[REDACTED_PRIVATE_KEY]';
  });

  text = text.replace(SECRET_PATTERNS[3], (_match, prefix: string) => {
    count += 1;
    return `${prefix}[REDACTED]`;
  });

  text = text.replace(SECRET_PATTERNS[5], (_match, prefix: string) => {
    count += 1;
    return `${prefix}[REDACTED]`;
  });

  for (const idx of [0, 1, 2]) {
    text = text.replace(SECRET_PATTERNS[idx], () => {
      count += 1;
      return '[REDACTED_SECRET]';
    });
  }

  return { text, redactionCount: count };
}

export function classifyStorageKey(key: string): {
  category: StorageCategoryId;
  ephemeralCache: boolean;
} {
  const lower = key.toLowerCase();

  // Ephemeral caches & bounded histories that are safe to clear anytime
  if (
    lower.includes('.history') ||
    lower.includes('history.') ||
    lower.includes('cmdhistory') ||
    lower.includes('cache') ||
    lower.includes('recent')
  ) {
    return { category: 'caches', ephemeralCache: true };
  }

  if (lower.startsWith('tandem.renaissance.settings')) {
    return { category: 'settings', ephemeralCache: false };
  }

  if (
    lower.startsWith('tandem.chat') ||
    lower.startsWith('tandem.conversation') ||
    lower.startsWith('tandem.composer') ||
    lower.startsWith('tandem.templates') ||
    lower === 'tandem.modelchoices' ||
    lower === 'tandem.conversationmode' ||
    lower === 'tandem.peercalllimit'
  ) {
    return { category: 'conversations', ephemeralCache: false };
  }

  if (lower.startsWith('tandem.collaboration') || lower.startsWith('tandem.tasks')) {
    return { category: 'collaboration', ephemeralCache: false };
  }

  if (lower.startsWith('tandem.dev') || lower.startsWith('tandem.terminal')) {
    return { category: 'developer', ephemeralCache: false };
  }

  if (
    lower.startsWith('tandem.tvp') ||
    lower.startsWith('tandem.voice') ||
    lower === 'tandem.tvpenabled'
  ) {
    return { category: 'tvp', ephemeralCache: false };
  }

  return { category: 'other', ephemeralCache: false };
}

function approxUtf8Bytes(value: string): number {
  if (typeof TextEncoder !== 'undefined') {
    return new TextEncoder().encode(value).length;
  }
  return value.length * 2;
}

function getSafeStorage(): Storage | null {
  try {
    if (typeof window !== 'undefined' && window.localStorage) {
      return window.localStorage;
    }
    if (typeof localStorage !== 'undefined') {
      return localStorage;
    }
  } catch {
    return null;
  }
  return null;
}

export function computeLocalStorageBreakdown(storageArg?: Storage | null): StorageBreakdown {
  const storage = storageArg ?? getSafeStorage();
  const entries: StorageKeyEntry[] = [];

  if (storage) {
    try {
      for (let i = 0; i < storage.length; i += 1) {
        const key = storage.key(i);
        if (!key) continue;
        const val = storage.getItem(key) ?? '';
        const { category, ephemeralCache } = classifyStorageKey(key);
        entries.push({
          key,
          bytes: approxUtf8Bytes(key) + approxUtf8Bytes(val),
          category,
          ephemeralCache,
        });
      }
    } catch {
      // Ignore restricted storage environments.
    }
  }

  const buckets = new Map<StorageCategoryId, StorageCategorySummary>();
  for (const id of Object.keys(CATEGORY_LABELS) as StorageCategoryId[]) {
    buckets.set(id, {
      id,
      label: CATEGORY_LABELS[id],
      bytes: 0,
      keyCount: 0,
      clearable: id === 'caches',
    });
  }

  let totalBytes = 0;
  let clearableBytes = 0;
  let clearableKeys = 0;

  for (const entry of entries) {
    totalBytes += entry.bytes;
    const bucket = buckets.get(entry.category)!;
    bucket.bytes += entry.bytes;
    bucket.keyCount += 1;
    if (entry.ephemeralCache) {
      clearableBytes += entry.bytes;
      clearableKeys += 1;
    }
  }

  entries.sort((a, b) => b.bytes - a.bytes);
  const categories = Array.from(buckets.values()).filter((c) => c.keyCount > 0 || c.id === 'caches');

  return {
    totalBytes,
    totalKeys: entries.length,
    clearableBytes,
    clearableKeys,
    categories,
    entries,
  };
}

/**
 * Clears ONLY ephemeral cache and history keys from localStorage.
 * Never removes conversations, SQLite records, settings, templates, teams, or TVP layouts.
 */
export function clearGeneratedCaches(storageArg?: Storage | null): {
  removedKeys: string[];
  freedBytes: number;
} {
  const storage = storageArg ?? getSafeStorage();
  if (!storage) return { removedKeys: [], freedBytes: 0 };

  const breakdown = computeLocalStorageBreakdown(storage);
  const targets = breakdown.entries.filter((e) => e.ephemeralCache);
  const removedKeys: string[] = [];
  let freedBytes = 0;

  for (const entry of targets) {
    try {
      storage.removeItem(entry.key);
      removedKeys.push(entry.key);
      freedBytes += entry.bytes;
    } catch {
      // Skip keys that cannot be removed.
    }
  }

  return { removedKeys, freedBytes };
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function evaluateMemoryHealth(thresholdMb: number): MemoryHealthSnapshot {
  const safeThreshold = Number.isFinite(thresholdMb) && thresholdMb > 0 ? thresholdMb : 1024;
  const perf = typeof performance !== 'undefined' ? (performance as unknown as {
    memory?: { usedJSHeapSize: number; jsHeapSizeLimit: number };
  }) : undefined;

  if (!perf?.memory || !Number.isFinite(perf.memory.usedJSHeapSize)) {
    return {
      supported: false,
      usedMb: null,
      limitMb: null,
      thresholdMb: safeThreshold,
      status: 'unavailable',
      message: 'This runtime does not expose JS heap telemetry.',
    };
  }

  const usedMb = Math.round((perf.memory.usedJSHeapSize / (1024 * 1024)) * 10) / 10;
  const limitMb = Math.round((perf.memory.jsHeapSizeLimit / (1024 * 1024)) * 10) / 10;
  const isWarning = usedMb >= safeThreshold;

  return {
    supported: true,
    usedMb,
    limitMb,
    thresholdMb: safeThreshold,
    status: isWarning ? 'warning' : 'ok',
    message: isWarning
      ? `JS heap (${usedMb} MB) exceeds warning threshold (${safeThreshold} MB).`
      : `JS heap (${usedMb} MB) within threshold (${safeThreshold} MB).`,
  };
}

export function loadPermissionAuditLog(storageArg?: Storage | null): PermissionAuditEntry[] {
  const storage = storageArg ?? getSafeStorage();
  if (!storage) return [];
  try {
    const raw = storage.getItem(PERMISSION_AUDIT_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.slice(0, MAX_AUDIT_ENTRIES) : [];
  } catch {
    return [];
  }
}

export function appendPermissionAuditEntry(
  action: string,
  detail: string,
  storageArg?: Storage | null
): PermissionAuditEntry[] {
  const storage = storageArg ?? getSafeStorage();
  const entry: PermissionAuditEntry = {
    id: `audit-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    timestamp: new Date().toISOString(),
    action: redactSecrets(action).text,
    detail: redactSecrets(detail).text,
  };
  const next = [entry, ...loadPermissionAuditLog(storage)].slice(0, MAX_AUDIT_ENTRIES);
  if (storage) {
    try {
      storage.setItem(PERMISSION_AUDIT_STORAGE_KEY, JSON.stringify(next));
    } catch {
      // Ignore storage quota errors.
    }
  }
  return next;
}

export function loadTempPermissionGrants(storageArg?: Storage | null): TempPermissionGrant[] {
  const storage = storageArg ?? getSafeStorage();
  if (!storage) return [];
  try {
    const raw = storage.getItem(TEMP_GRANTS_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export function revokeAllTempPermissions(storageArg?: Storage | null): {
  revokedCount: number;
  auditLog: PermissionAuditEntry[];
} {
  const storage = storageArg ?? getSafeStorage();
  const grants = loadTempPermissionGrants(storage);
  if (storage) {
    try {
      storage.removeItem(TEMP_GRANTS_STORAGE_KEY);
    } catch {
      // Ignore.
    }
  }
  const auditLog = appendPermissionAuditEntry(
    'permissions.revoke_all',
    grants.length > 0
      ? `Revoked ${grants.length} temporary permission grant(s).`
      : 'Verified no active temporary permission grants.',
    storage
  );
  return { revokedCount: grants.length, auditLog };
}

export function buildDiagnosticReport(params: {
  mode: string;
  counters: DiagnosticCounters;
  settings: Record<string, boolean | string | number>;
  memory: MemoryHealthSnapshot;
  storage: StorageBreakdown;
  auditLog: PermissionAuditEntry[];
}): { json: string; redactionCount: number } {
  const rawPayload = {
    schema: 'tandem.diagnostics.v1',
    generatedAt: new Date().toISOString(),
    transportMode: params.mode,
    counters: params.counters,
    memory: params.memory,
    storage: {
      totalBytes: params.storage.totalBytes,
      totalKeys: params.storage.totalKeys,
      clearableBytes: params.storage.clearableBytes,
      categories: params.storage.categories,
    },
    settings: params.settings,
    permissionAudit: params.auditLog.slice(0, 25),
    backendToolchainNote:
      'SQLite integrity check and native backup scheduling require Rust IPC (blocked on host libgit2/llhttp dylib mismatch).',
  };

  const serialized = JSON.stringify(rawPayload, null, 2);
  const redacted = redactSecrets(serialized);
  return {
    json: redacted.text,
    redactionCount: redacted.redactionCount,
  };
}

export function buildPortableWorkspaceConfig(params: {
  settings: Record<string, boolean | string | number>;
  storageArg?: Storage | null;
}): { json: string; redactionCount: number } {
  const storage = params.storageArg ?? getSafeStorage();
  const includedKeys: Record<string, unknown> = {};

  if (storage) {
    try {
      for (let i = 0; i < storage.length; i += 1) {
        const key = storage.key(i);
        if (!key) continue;
        if (
          key.startsWith('tandem.collaboration.teams') ||
          key.startsWith('tandem.tasks.templates') ||
          key.startsWith('tandem.tvp.layouts')
        ) {
          const raw = storage.getItem(key);
          if (!raw) continue;
          try {
            includedKeys[key] = JSON.parse(raw);
          } catch {
            includedKeys[key] = raw;
          }
        }
      }
    } catch {
      // Ignore storage access errors.
    }
  }

  const raw = JSON.stringify(
    {
      schema: 'tandem.workspace-config.v1',
      exportedAt: new Date().toISOString(),
      settings: params.settings,
      presets: includedKeys,
    },
    null,
    2
  );
  const redacted = redactSecrets(raw);
  return { json: redacted.text, redactionCount: redacted.redactionCount };
}
