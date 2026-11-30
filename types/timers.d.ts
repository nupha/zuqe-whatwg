// Type declarations for the zuqe-whatwg timers API.
//
// These declarations match the implementation in `src/timeout.rs`.

// ---------------------------------------------------------------------------
// Timers
// ---------------------------------------------------------------------------

/**
 * Schedule a callback after `delayMs` milliseconds. Returns a timer ID.
 *
 * `callback` is a function or a string of code evaluated when the timer fires
 * (WebIDL `TimerHandler = (Function or DOMString)`; any other value is
 * stringified).
 *
 * Negative delays are clamped to 0. The timer keeps the event loop alive
 * until it fires (ref'd); hosts can unref it (e.g. Deno's `Deno.unrefTimer`).
 */
declare function setTimeout(
  callback: (() => void) | string,
  delayMs?: number,
): number;

/** Schedule a callback repeatedly every `intervalMs` milliseconds. Returns a timer ID. */
declare function setInterval(
  callback: (() => void) | string,
  intervalMs?: number,
): number;

/** Cancel a timer created by setTimeout. A no-op for an unknown/fired id. */
declare function clearTimeout(timerId: number): void;

/** Cancel a timer created by setInterval. A no-op for an unknown/fired id. */
declare function clearInterval(timerId: number): void;
