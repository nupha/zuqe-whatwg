// Type declarations for the zuqe-whatwg URL API.
//
// These declarations match the implementation in `src/url.rs`.

// ---------------------------------------------------------------------------
// URL
// ---------------------------------------------------------------------------

/**
 * Parse, construct, and manipulate URLs per the WHATWG URL Standard.
 */
declare class URL {
  constructor(url: string, base?: string | URL);
  /** Complete URL string. */
  href: string;
  /** Read-only origin string (e.g. "https://example.com:8080"). */
  readonly origin: string;
  /** Protocol with trailing colon (e.g. "https:"). */
  protocol: string;
  /** Username portion of the URL. */
  username: string;
  /** Password portion of the URL. */
  password: string;
  /** Host including port (e.g. "example.com:8080"). */
  host: string;
  /** Hostname without port. */
  hostname: string;
  /** Port number as string, or empty string if default. */
  port: string;
  /** Path segment (e.g. "/foo/bar"). */
  pathname: string;
  /** Query string including leading "?", or empty string. */
  search: string;
  /** Fragment including leading "#", or empty string. */
  hash: string;
  /** URLSearchParams object tied to this URL's query. */
  readonly searchParams: URLSearchParams;
  /** Returns the href. */
  toString(): string;
  /** Returns the href (for JSON serialization). */
  toJSON(): string;
  /**
   * Register a `Blob` and return a `blob:` URL that `fetch()` can resolve back
   * to it. Throws a `TypeError` for anything that is not a `Blob`.
   */
  static createObjectURL(blob: Blob): string;
  /** Drop a `blob:` URL created by `createObjectURL`. */
  static revokeObjectURL(url: string): void;
}

// ---------------------------------------------------------------------------
// URLSearchParams
// ---------------------------------------------------------------------------

/**
 * Parse and manipulate URL query strings per the WHATWG URL Standard.
 *
 * Iteration is partial in this runtime: `forEach` works and applies the
 * `[name, value]` pairs, but `entries()`, `keys()` and `values()` throw a
 * `TypeError` ("not yet implemented").
 */
declare class URLSearchParams {
  constructor(init?: string | Record<string, string> | URLSearchParams);
  /** Append a key-value pair. */
  append(name: string, value: string): void;
  /** Delete all entries with the given key. */
  delete(name: string): void;
  /** Get the first value for a key, or null if missing. */
  get(name: string): string | null;
  /** Get all values for a key. */
  getAll(name: string): string[];
  /** Check if a key exists. */
  has(name: string): boolean;
  /** Set a key to a single value (removes duplicates). */
  set(name: string, value: string): void;
  /** Sort all entries by key name. */
  sort(): void;
  /** Serialize to query string (without leading "?"). */
  toString(): string;
  /**
   * Iterate over entries.
   * @param callback - Called as (value, key, searchParams) per spec.
   */
  forEach(
    callback: (value: string, key: string, parent: URLSearchParams) => void,
  ): void;
  /** Get an iterator over all key-value pairs. Not implemented: throws `TypeError`. */
  entries(): IterableIterator<[string, string]>;
  /** Get an iterator over all keys. Not implemented: throws `TypeError`. */
  keys(): IterableIterator<string>;
  /** Get an iterator over all values. Not implemented: throws `TypeError`. */
  values(): IterableIterator<string>;
}
