// Type declarations for the zuqe-whatwg TextEncoder API.
//
// These declarations match the implementation in `src/text_encoder.rs`.

// ---------------------------------------------------------------------------
// TextEncoder
// ---------------------------------------------------------------------------

/**
 * Encode text as UTF-8 Uint8Array.
 * Encoding is always "utf-8" per spec.
 */
declare class TextEncoder {
  constructor();
  /** Always "utf-8". */
  readonly encoding: string;
  /** Encode a string into a Uint8Array. */
  encode(input?: string): Uint8Array;
  /**
   * Encode a string into a pre-allocated Uint8Array destination.
   *
   * Implementation note: this runtime truncates the UTF-8 byte stream to the
   * destination length and reports `read === written === min(bytes, length)`;
   * it does not stop on a code-point boundary the way the spec's `read` count
   * does.
   */
  encodeInto(
    source: string,
    destination: Uint8Array,
  ): { read: number; written: number };
}
