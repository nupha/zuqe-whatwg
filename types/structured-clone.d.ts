// Type declarations for the zuqe-whatwg structured clone API.
//
// These declarations match the implementation in `src/structured_clone.rs`.

/**
 * Deep clone a value using the WHATWG structured clone algorithm. Clones
 * objects, arrays, maps, sets, dates, regexps, errors, ArrayBuffers and typed
 * arrays; cycles and duplicate references are preserved. Symbols, functions,
 * promises, WeakMap/WeakSet and other non-serializable objects throw a
 * `DataCloneError` DOMException. `options.transfer` transfers (detaches) the
 * listed ArrayBuffers instead of cloning them.
 *
 * A `SharedArrayBuffer` (and anything else not listed above) is rejected with
 * a `DataCloneError`; only non-shared `ArrayBuffer`s are transferable.
 */
declare function structuredClone<T>(
  value: T,
  options?: {
    /** ArrayBuffers to transfer (detached in the source) instead of clone. */
    transfer?: ArrayBuffer[];
  },
): T;
