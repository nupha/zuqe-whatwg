// Type declarations for the zuqe-whatwg abort API.
//
// These declarations match the implementation in `src/abort.rs`.

// ---------------------------------------------------------------------------
// AbortSignal
// ---------------------------------------------------------------------------

/**
 * Represents a signal that can be used to abort asynchronous tasks.
 * Cannot be constructed directly — obtain via AbortController.signal
 * or the AbortSignal.abort()/timeout()/any() statics.
 */
declare class AbortSignal {
  /** Prevent direct construction. */
  private constructor();
  /** Whether the operation has been aborted. */
  readonly aborted: boolean;
  /** The abort reason, or undefined if not aborted. */
  readonly reason: any;
  /**
   * The `onabort` event handler. Reading it when no handler is installed
   * yields `undefined` (the spec says `null`); assigning `null` or
   * `undefined` removes the handler.
   */
  onabort: ((event: unknown) => void) | null | undefined;
  /** Throws the abort reason if this signal has been aborted. */
  throwIfAborted(): void;

  /**
   * EventTarget subset (AbortSignal is an EventTarget per WHATWG). Only the
   * `"abort"` event is dispatched; the listener is called with a minimal
   * `{ type: "abort", target }` event object.
   */
  addEventListener(type: string, callback: (...args: unknown[]) => void): void;
  /** EventTarget subset — remove a listener previously added. */
  removeEventListener(
    type: string,
    callback: (...args: unknown[]) => void,
  ): void;
  /** EventTarget subset — spec-compliant no-op for AbortSignal (returns true). */
  dispatchEvent(event: unknown): boolean;

  /**
   * Returns an AbortSignal that is already aborted with the given reason.
   * @param reason - Optional abort reason.
   */
  static abort(reason?: any): AbortSignal;
  /**
   * Returns an AbortSignal that aborts after the given duration in ms.
   * @param delay - Timeout in milliseconds.
   */
  static timeout(delay: number): AbortSignal;
  /**
   * Returns a signal that aborts as soon as any of `signals` aborts, with
   * that signal's reason. If one of them is already aborted, the result is
   * already aborted with its reason. Inputs are read as an array-like of
   * `AbortSignal`s (index + `length`), not as an arbitrary iterable.
   * @param signals - Signals to combine; a non-object or a non-signal
   *   element throws a `TypeError`.
   */
  static any(signals: AbortSignal[]): AbortSignal;
}

// ---------------------------------------------------------------------------
// AbortController
// ---------------------------------------------------------------------------

/**
 * Controller that creates an AbortSignal and can abort it on demand.
 */
declare class AbortController {
  constructor();
  /** The associated AbortSignal. */
  readonly signal: AbortSignal;
  /**
   * Abort the operation.
   * @param reason - Optional abort reason.
   */
  abort(reason?: any): void;
}
