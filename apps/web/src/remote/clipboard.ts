// Remote clipboard -> this computer's.
//
// Browsers limit who may write the clipboard and when. All need the page to
// have focus; Firefox and Safari also need a click or key press just before.
// A copy arrives over the network, so the write can be refused. It is then
// tried again on the next key or click, and a notice offers a Copy button.

import { tr } from './text';
import type { TransferUi } from './files';

export interface ClipItem {
  text?: string;
  png?: Blob;
}

/** A refused write gets this long to succeed on a key or click before the notice. */
const NOTICE_AFTER_MS = 1500;

export class LocalClipboard {
  /** The remote's latest copy while it isn't here yet; 'big': too large to send. */
  private pending: ClipItem | 'big' | null = null;
  /** The browser refused to write `pending` while the page had focus. */
  private refused = false;
  private noticeTimer?: ReturnType<typeof setTimeout>;
  private closeNotice?: () => void;
  /** When this window got focus; null while it doesn't have it. */
  private focusedAt: number | null = document.hasFocus() ? performance.now() : null;

  constructor(private readonly ui: TransferUi) {
    // Capture: before the page's own handlers, so a paste finds it written.
    window.addEventListener('keydown', this.retry, true);
    window.addEventListener('pointerdown', this.retry, true);
    window.addEventListener('pointerup', this.retry, true);
    window.addEventListener('focus', this.onFocus);
    window.addEventListener('blur', this.onBlur);
  }

  dispose() {
    clearTimeout(this.noticeTimer);
    this.closeNotice?.();
    window.removeEventListener('keydown', this.retry, true);
    window.removeEventListener('pointerdown', this.retry, true);
    window.removeEventListener('pointerup', this.retry, true);
    window.removeEventListener('focus', this.onFocus);
    window.removeEventListener('blur', this.onBlur);
  }

  /**
   * The remote clipboard is newer than the local one: a paste must use it as
   * it is, not replace it with the older text from here.
   */
  get remoteNewer(): boolean {
    return this.pending !== null;
  }

  /** For how many ms the window has had focus (so nothing was copied elsewhere), or null. */
  focusedFor(): number | null {
    return this.focusedAt === null ? null : Math.round(performance.now() - this.focusedAt);
  }

  /** Something was copied on the remote. */
  receive(item: ClipItem) {
    this.reset();
    this.pending = item;
    void this.write(item);
  }

  /** Something too large to send was copied on the remote. */
  tooBig() {
    this.reset();
    this.pending = 'big';
    this.ui.notice(tr('clipTooBigHere'));
  }

  /** The user sent the local clipboard to the remote: that is the newest now. */
  sentLocal() {
    this.reset();
    this.pending = null;
  }

  private reset() {
    clearTimeout(this.noticeTimer);
    this.closeNotice?.();
    this.closeNotice = undefined;
    this.refused = false;
  }

  private async write(item: ClipItem) {
    const ok = await writeClipboard(item);
    if (this.pending !== item) return; // newer, or written by another try
    if (ok) {
      this.reset();
      this.pending = null;
    } else if (document.hasFocus() && !this.refused) {
      this.refused = true;
      this.noticeTimer = setTimeout(() => this.offer(item), NOTICE_AFTER_MS);
    }
    // Without focus: written when the window gets it back (onFocus).
  }

  private offer(item: ClipItem) {
    this.closeNotice = this.ui.action(tr('clipWaiting'), tr('copy'), () => {
      void writeClipboard(item).then((ok) => {
        if (!ok) this.ui.notice(tr('clipRefused'));
        else if (this.pending === item) this.pending = null;
      });
    });
  }

  private retry = () => {
    if (this.refused && this.pending && this.pending !== 'big') void this.write(this.pending);
  };

  private onBlur = () => {
    this.focusedAt = null;
  };

  private onFocus = () => {
    this.focusedAt = performance.now();
    const item = this.pending;
    if (!item) return;
    if (item === 'big' || this.refused) {
      // It was waiting before the window lost focus: something newer may have
      // been copied in another program since. Only the notice's button writes it now.
      this.pending = null;
      this.refused = false;
      return;
    }
    void this.write(item);
  };
}

/** Whether the browser took it. Call from a click or key handler where possible. */
async function writeClipboard(item: ClipItem): Promise<boolean> {
  try {
    if (item.png) {
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': item.png })]);
    } else {
      await navigator.clipboard.writeText(item.text ?? '');
    }
    return true;
  } catch {
    return false;
  }
}
