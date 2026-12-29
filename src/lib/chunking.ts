export const MAX_WRITE_CHUNK_BYTES = 32_768;

const encoder = new TextEncoder();

export function utf8ByteLength(text: string): number {
  return encoder.encode(text).byteLength;
}

/**
 * Splits a string into UTF-8 chunks whose encoded byte length never exceeds
 * `maxBytes`, without splitting Unicode scalar values / surrogate pairs.
 */
export function chunkUtf8(text: string, maxBytes: number = MAX_WRITE_CHUNK_BYTES): string[] {
  if (text.length === 0) return [];
  const limit = Math.max(4, Math.floor(maxBytes));
  if (utf8ByteLength(text) <= limit) {
    return [text];
  }

  const chunks: string[] = [];
  let current = '';
  let currentBytes = 0;

  for (const ch of text) {
    const chBytes = utf8ByteLength(ch);
    if (currentBytes + chBytes > limit && current.length > 0) {
      chunks.push(current);
      current = ch;
      currentBytes = chBytes;
    } else {
      current += ch;
      currentBytes += chBytes;
    }
  }

  if (current.length > 0) {
    chunks.push(current);
  }

  return chunks;
}
