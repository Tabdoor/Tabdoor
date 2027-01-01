import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Assembly, decodeText, MAX_MESSAGE, MAX_TEXT_BYTES, textMessages } from '../src/remote/chunks.ts';

const bytes = (s: string) => Buffer.byteLength(s);
/** `size` bytes of text whose characters straddle the chunks' edges. */
const mixed = (size: number) => {
  const unit = '\ufeff中文 "é" 😀\n';
  const s = unit.repeat(Math.floor(size / bytes(unit)));
  return s + 'x'.repeat(size - bytes(s));
};
const messages = (text: string, chunked = true) => {
  const sent = textMessages(text, chunked);
  assert(Array.isArray(sent), String(sent));
  return sent;
};
const assemble = (sent: string[]) => {
  const a = new Assembly();
  return sent.map((m) => a.add(JSON.parse(m))).findLast((p) => p) ?? null;
};

test('long text survives chunks', () => {
  for (const text of [mixed(MAX_TEXT_BYTES), 'a'.repeat(MAX_TEXT_BYTES), mixed(100_000)]) {
    const sent = messages(text);
    assert(sent.every((m) => JSON.parse(m).t === 'cliptext' && bytes(m) <= MAX_MESSAGE));
    assert(decodeText(assemble(sent)!) === text);
  }
});

test('short text stays one plain message', () => {
  const around = bytes('{"t":"clip","text":""}');
  for (const chunked of [true, false]) {
    assert.deepEqual(messages('hi 中', chunked), ['{"t":"clip","text":"hi 中"}']);
    assert.equal(messages('a'.repeat(MAX_MESSAGE - around), chunked).length, 1);
  }
  assert.deepEqual(messages('a\ud83d'), ['{"t":"clip","text":"a\ufffd"}']);
  // What counts is the message's bytes: a line break takes two, 中 three.
  assert.equal(JSON.parse(messages('\n'.repeat(40_000))[0]).t, 'cliptext');
  assert.equal(JSON.parse(messages('中'.repeat(30_000))[0]).t, 'cliptext');
});

test('says why text can’t go', () => {
  assert.equal(textMessages('a'.repeat(MAX_MESSAGE), false), 'old');
  assert.equal(textMessages(mixed(MAX_TEXT_BYTES + 1), true), 'large');
  assert.equal(textMessages(mixed(MAX_TEXT_BYTES + 1), false), 'large');
});

test('a broken sequence is dropped, and the next one starts over', () => {
  const sent = messages(mixed(100_000));
  assert.equal(assemble(sent.filter((_, n) => n !== 3)), null);
  assert(decodeText(assemble([...sent.slice(0, 3), ...messages('a'.repeat(100_000))])!) === 'a'.repeat(100_000));
});
