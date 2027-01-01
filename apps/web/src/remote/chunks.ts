// Clipboard content in pieces (protocol: see agent/src/chunks.rs). A data
// channel message may hold 64 KB here, as the agent's offer doesn't allow more:
// text that fits goes as it is, longer text in chunks, like images.

export const CHUNK = 12 * 1024;
export const MAX_TEXT_BYTES = 1 << 20; // as on the agent
/** Largest message sent in one piece, in bytes. */
export const MAX_MESSAGE = 64 * 1024;

let lastId = 0;

/** What to send to put `text` on the remote clipboard, or why it can't go:
 *  'large', or 'old' (the agent doesn't take chunks yet). */
export function textMessages(text: string, chunked: boolean): string[] | 'large' | 'old' {
  const utf8 = new TextEncoder().encode(text);
  if (utf8.length > MAX_TEXT_BYTES) return 'large';
  // Half an emoji (a cut pair) has no UTF-8, and the agent couldn't read it.
  const plain = JSON.stringify({ t: 'clip', text: decodeText([utf8]) });
  // No character takes more than 3 bytes per UTF-16 unit.
  if (plain.length * 3 <= MAX_MESSAGE || new TextEncoder().encode(plain).length <= MAX_MESSAGE) return [plain];
  if (!chunked) return 'old';
  const id = ++lastId;
  const of = Math.ceil(utf8.length / CHUNK);
  return Array.from({ length: of }, (_, n) =>
    JSON.stringify({ t: 'cliptext', id, n, of, d: toBase64(utf8.subarray(n * CHUNK, (n + 1) * CHUNK)) }),
  );
}

export interface ChunkMsg {
  id: number;
  n: number;
  of: number;
  d: string;
}

/** Puts chunks from the agent back together. */
export class Assembly {
  private id: number | null = null;
  private parts: Uint8Array<ArrayBuffer>[] = [];

  /** Add a chunk; returns all parts after the last one. */
  add(msg: ChunkMsg): Uint8Array<ArrayBuffer>[] | null {
    if (msg.n === 0) {
      this.id = msg.id;
      this.parts = [];
    }
    if (msg.id !== this.id || msg.n !== this.parts.length) return null; // out of sequence
    this.parts.push(Uint8Array.from(atob(msg.d), (c) => c.charCodeAt(0)));
    if (this.parts.length < msg.of) return null;
    const parts = this.parts;
    this.parts = [];
    return parts;
  }
}

/** The text in an assembled message. */
export function decodeText(parts: Uint8Array<ArrayBuffer>[]): string {
  const dec = new TextDecoder('utf-8', { ignoreBOM: true }); // keep a BOM that was copied
  return parts.map((p) => dec.decode(p, { stream: true })).join('') + dec.decode();
}

export function toBase64(bytes: Uint8Array): string {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}
