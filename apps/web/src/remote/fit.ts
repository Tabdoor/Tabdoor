// When to ask the agent for a new screen size, so the remote screen fills this
// window. The picture follows a request only after a while (a second or more on
// a slow link), so what was last asked for counts, not what the picture still
// shows: going to fullscreen and back before the first new picture arrives
// must ask for the old size again.

export interface Size {
  w: number;
  h: number;
}

/** Closer than this is good enough (sizes are rounded, encoders crop). */
const CLOSE_PX = 32;
/** The picture should have followed a request by then; if not, ask once more. */
export const CHECK_AFTER_MS = 3000;

const close = (a: Size, b: Size) => Math.abs(a.w - b.w) <= CLOSE_PX && Math.abs(a.h - b.h) <= CLOSE_PX;

export class ScreenFit {
  /** The size last asked for, or settled on without asking. */
  private asked: Size | null = null;
  private retried = false;

  /**
   * Whether to ask for `want` now. Counts as asked if so. `changed`: the window
   * was just resized, or the others left. Otherwise (a new connection) a size
   * asked for already isn't asked for again: the agent did what it could, and
   * where the screen can't have that size it would go on for ever.
   */
  ask(want: Size, picture: Size, changed: boolean): boolean {
    const pictureOff = !close(picture, want);
    const otherAsked = this.asked !== null && !close(this.asked, want); // it may still be on its way
    if (!otherAsked && !(pictureOff && (changed || !this.asked))) return false;
    this.settle(want);
    return true;
  }

  /** Take `want` as dealt with: asked for by other means, or not to be asked for. */
  settle(want: Size) {
    this.asked = want;
    this.retried = false;
  }

  /** A while after a request: whether to ask once more, as the picture didn't follow. */
  retry(want: Size, picture: Size): boolean {
    if (this.retried || !this.asked || !close(this.asked, want) || close(picture, want)) return false;
    this.retried = true;
    return true;
  }
}
