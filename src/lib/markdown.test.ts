import { describe, expect, it } from 'vitest';
import { parseMarkdownBlocks } from './markdown';

describe('parseMarkdownBlocks', () => {
  it('terminates cleanly on partial streaming prefixes that previously caused an infinite loop', () => {
    const partialInputs = [
      '# ',
      '## ',
      '### ',
      '- ',
      '* ',
      '1. ',
      '  - ',
      '  12. ',
      '```',
      '````',
      '```ts title="demo"',
      'Hello\n### ',
      'Hello\n- ',
      'Hello\n1. ',
      'Hello\n````\nfoo',
      '### Heading\n\n- item 1\n- ',
    ];

    for (const input of partialInputs) {
      const blocks = parseMarkdownBlocks(input);
      expect(blocks.length).toBeGreaterThan(0);
      expect(blocks.length).toBeLessThanOrEqual(input.split('\n').length + 1);
    }
  });

  it('safely parses every single character prefix of a realistic streamed reply', () => {
    const sample = [
      '### Summary',
      '',
      '- First **bold** bullet',
      '- Second `inline` bullet',
      '',
      '1. Step one',
      '2. Step two',
      '',
      '> Quoted note',
      '',
      '````markdown',
      '```ts title="example.ts"',
      'const x = 42;',
      '```',
      '````',
    ].join('\n');

    for (let len = 1; len <= sample.length; len += 1) {
      const blocks = parseMarkdownBlocks(sample.slice(0, len));
      expect(Array.isArray(blocks)).toBe(true);
      expect(blocks.length).toBeLessThanOrEqual(sample.split('\n').length + 1);
    }

    const full = parseMarkdownBlocks(sample);
    expect(full.map((b) => b.type)).toEqual([
      'heading',
      'list',
      'list',
      'blockquote',
      'code',
    ]);
    const codeBlock = full[4];
    expect(codeBlock.type).toBe('code');
    if (codeBlock.type === 'code') {
      expect(codeBlock.lang).toBe('markdown');
      expect(codeBlock.code).toContain('const x = 42;');
    }
  });
});
