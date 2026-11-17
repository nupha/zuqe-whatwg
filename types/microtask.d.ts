// Type declarations for the zuqe-whatwg microtask API.
//
// These declarations match the implementation in `src/microtask.rs`.

// ---------------------------------------------------------------------------
// Microtask
// ---------------------------------------------------------------------------

/**
 * Queue a microtask to run `callback` once the JavaScript execution stack is
 * next empty (before control returns to the event loop). Throws a TypeError
 * if `callback` is not callable. Per WHATWG HTML §8.8 Microtask queuing.
 */
declare function queueMicrotask(callback: () => void): void;
