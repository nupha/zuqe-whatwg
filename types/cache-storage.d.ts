// Type declarations for the zuqe-whatwg Cache Storage API.
//
// These declarations match the implementation in `src/cache_storage.rs`,
// which is only compiled with the `fetch_cache` Cargo feature. The classes are
// in-memory only and process-local.
//
// Only the `caches` *instance* is exposed as a global; the `CacheStorage` and
// `Cache` constructors are not exposed to JS, so they are modelled as
// interfaces here rather than `declare class`es.

// ---------------------------------------------------------------------------
// CacheStorage (`caches`)
// ---------------------------------------------------------------------------

/**
 * The Cache Storage API's `CacheStorage` interface, exposed as the global
 * `caches` instance (only with the `fetch_cache` feature).
 *
 * All storage is in-memory and process-local; nothing is persisted.
 */
interface CacheStorage {
  /** Open (creating if needed) the named cache. */
  open(cacheName: string): Promise<Cache>;
  /** Whether a cache with this name exists. */
  has(cacheName: string): Promise<boolean>;
  /** Delete the named cache; resolves to whether it existed. */
  delete(cacheName: string): Promise<boolean>;
  /** Names of all existing caches. */
  keys(): Promise<string[]>;
}

// ---------------------------------------------------------------------------
// Cache
// ---------------------------------------------------------------------------

/**
 * A single named cache. Requests are keyed by `METHOD url`; the response is
 * snapshotted as status/statusText/body on `put()` (headers and URL are not
 * preserved). Rebuilt `Request`/`Response` objects carry only those fields.
 */
interface Cache {
  /** Store `response` under the key derived from `request` (a string is a GET). */
  put(request: RequestInfo, response: Response): Promise<void>;
  /**
   * Resolve to the stored response for `request`, or `undefined` when absent.
   * `request` may be a `RequestInfo` (a bare string means GET for that URL).
   */
  match(request: RequestInfo): Promise<Response | undefined>;
  /** All stored responses, optionally filtered to `request`'s key. */
  matchAll(request?: RequestInfo): Promise<Response[]>;
  /** Delete the entry for `request`; resolves to whether it existed. */
  delete(request: RequestInfo): Promise<boolean>;
  /** Stored requests, optionally filtered to `request`'s key. */
  keys(request?: RequestInfo): Promise<Request[]>;
}

/** The global `CacheStorage` instance (only with the `fetch_cache` feature). */
declare const caches: CacheStorage;
