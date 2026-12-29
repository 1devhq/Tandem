import type { TimestampFormat } from './types';

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

export function formatTimestamp(rfc3339: string, format: TimestampFormat): string {
  const parsed = new Date(rfc3339);
  if (Number.isNaN(parsed.getTime())) {
    return rfc3339;
  }

  if (format === 'utc') {
    const y = parsed.getUTCFullYear();
    const m = pad2(parsed.getUTCMonth() + 1);
    const d = pad2(parsed.getUTCDate());
    const hh = pad2(parsed.getUTCHours());
    const mm = pad2(parsed.getUTCMinutes());
    const ss = pad2(parsed.getUTCSeconds());
    return `${y}-${m}-${d} ${hh}:${mm}:${ss} UTC`;
  }

  const y = parsed.getFullYear();
  const m = pad2(parsed.getMonth() + 1);
  const d = pad2(parsed.getDate());
  const hh = pad2(parsed.getHours());
  const mm = pad2(parsed.getMinutes());
  const ss = pad2(parsed.getSeconds());
  return `${y}-${m}-${d} ${hh}:${mm}:${ss}`;
}

export function formatShortUtcTime(rfc3339: string): string {
  const parsed = new Date(rfc3339);
  if (Number.isNaN(parsed.getTime())) {
    return rfc3339;
  }
  return `${pad2(parsed.getUTCHours())}:${pad2(parsed.getUTCMinutes())}:${pad2(parsed.getUTCSeconds())} UTC`;
}
