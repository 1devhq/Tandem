import { describe, expect, it } from 'vitest';
import {
  computeDiffStats,
  formatDurationCompact,
  joinWorkspacePath,
  parseErrorLocations,
  searchTerminalOutput,
  stripAnsi,
} from './devTools';

describe('devTools helpers', () => {
  it('strips ANSI escape sequences cleanly', () => {
    const raw = '\x1b[31merror:\x1b[0m failed at \x1b[1;36msrc/main.ts:12:4\x1b[0m';
    expect(stripAnsi(raw)).toBe('error: failed at src/main.ts:12:4');
  });

  it('computes diff statistics accurately', () => {
    const diff = [
      'diff --git a/src/a.ts b/src/a.ts',
      '--- a/src/a.ts',
      '+++ b/src/a.ts',
      '@@ -1,2 +1,3 @@',
      ' const x = 1;',
      '-const y = 2;',
      '+const y = 3;',
      '+const z = 4;',
    ].join('\n');
    expect(computeDiffStats(diff)).toEqual({
      files: 1,
      hunks: 1,
      additions: 2,
      deletions: 1,
    });
  });

  it('joins workspace and relative paths safely', () => {
    expect(joinWorkspacePath('/repo/tandem/', '/src/App.svelte')).toBe(
      '/repo/tandem/src/App.svelte'
    );
    expect(joinWorkspacePath('/repo/tandem', 'README.md')).toBe('/repo/tandem/README.md');
  });

  it('searches ANSI-stripped terminal output case-insensitively', () => {
    const out = '\x1b[32mPASS\x1b[0m src/a.test.ts\n\x1b[31mFAIL\x1b[0m src/b.test.ts\nfail again';
    const res = searchTerminalOutput(out, 'fail');
    expect(res.totalMatches).toBe(2);
    expect(res.matches[0]).toEqual({ lineNumber: 2, text: 'FAIL src/b.test.ts' });
    expect(res.matches[1]).toEqual({ lineNumber: 3, text: 'fail again' });
  });

  it('parses unique clickable error locations and ignores URLs', () => {
    const out = [
      'See https://example.com:8080/docs for help',
      'Error in src/components/DevView.svelte:42:9',
      'Duplicate src/components/DevView.svelte:42:9',
      'And lib/index.ts:15',
    ].join('\n');
    expect(parseErrorLocations(out)).toEqual([
      { raw: 'src/components/DevView.svelte:42:9', path: 'src/components/DevView.svelte', line: 42, column: 9 },
      { raw: 'lib/index.ts:15', path: 'lib/index.ts', line: 15, column: null },
    ]);
  });

  it('formats durations compactly', () => {
    expect(formatDurationCompact(245)).toBe('245ms');
    expect(formatDurationCompact(4320)).toBe('4.3s');
    expect(formatDurationCompact(75000)).toBe('1m 15s');
  });
});
