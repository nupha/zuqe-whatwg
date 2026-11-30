// Type declarations for the zuqe-whatwg TextDecoder API.
//
// These declarations match the implementation in `src/text_decoder.rs`.

// ---------------------------------------------------------------------------
// TextDecoder
// ---------------------------------------------------------------------------

interface TextDecoderOptions {
  fatal?: boolean;
  ignoreBOM?: boolean;
}

interface TextDecodeOptions {
  stream?: boolean;
  fatal?: boolean;
}

/**
 * Decode text from binary data.
 *
 * Supported labels (case-insensitive, not the full WHATWG alias table):
 * `"utf-8"`/`"utf8"`, `"utf-16le"`/`"utf16le"`,
 * `"utf-16be"`/`"utf16be"`, `"iso-8859-1"`/`"iso8859-1"`/`"latin1"`.
 * Any other label throws a `RangeError`.
 */
declare class TextDecoder {
  constructor(label?: string, options?: TextDecoderOptions);
  /** The encoding name (normalized). */
  readonly encoding: string;
  /** Whether the decoder throws on invalid sequences. */
  readonly fatal: boolean;
  /** Whether the BOM is ignored. */
  readonly ignoreBOM: boolean;
  /**
   * Decode input bytes to a string.
   * @param input - Uint8Array or ArrayBuffer to decode (other TypedArrays and
   *   DataView are accepted at runtime; a string is returned unchanged).
   * @param options - `stream` keeps trailing state for the next call; `fatal`
   *   overrides the constructor flag for this call.
   */
  decode(input?: Uint8Array | ArrayBuffer, options?: TextDecodeOptions): string;
}
