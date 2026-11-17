// Type declarations for the zuqe-whatwg timers API.
//
// These declarations match the implementation in `src/timeout.rs`.

// ---------------------------------------------------------------------------
// Timers
// ---------------------------------------------------------------------------

/** Schedule a callback after `delayMs` milliseconds. Returns a timer ID. */
declare function setTimeout(callback: () => void, delayMs?: number): number;

/** Schedule a callback repeatedly every `intervalMs` milliseconds. Returns a timer ID. */
declare function setInterval(callback: () => void, intervalMs?: number): number;

/** Cancel a timer created by setTimeout. */
declare function clearTimeout(timerId: number): void;

/** Cancel a timer created by setInterval. */
declare function clearInterval(timerId: number): void;
