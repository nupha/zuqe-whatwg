// Type declarations for the zuqe-whatwg DOMException API.
//
// These declarations match the implementation in `src/dom.rs`.

// ---------------------------------------------------------------------------
// DOMException
// ---------------------------------------------------------------------------

/**
 * WHATWG DOM `DOMException`. Not an `Error` subclass in this runtime.
 *
 * Abort and fetch reject with a real `DOMException` (`AbortError` /
 * `TimeoutError`) whose `name` and legacy `code` match the spec.
 */
declare class DOMException {
  /**
   * @param message - Error message; defaults to "".
   * @param name - Error name; defaults to "Error".
   */
  constructor(message?: string, name?: string);
  /** Error name, e.g. "AbortError" or "TimeoutError". */
  readonly name: string;
  /** Error message. */
  readonly message: string;
  /** Legacy numeric code derived from `name`; 0 when the name has no code. */
  readonly code: number;
}
