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
   * Returns the number of code units read and bytes written.
   */
  encodeInto(
    source: string,
    destination: Uint8Array,
  ): { read: number; written: number };
}
