// Type declarations for the zuqe-whatwg CookieStore API.
//
// These declarations match the implementation in `src/cookie_store.rs`.

// ---------------------------------------------------------------------------
// Cookie Store API — https://cookiestore.spec.whatwg.org/
// ---------------------------------------------------------------------------

/** Options for `CookieStore.get()` / `getAll()`. */
interface CookieStoreGetOptions {
  name?: string;
  url?: string;
}

/** `CookieInit.sameSite` enum. */
type CookieSameSite = "strict" | "lax" | "none";

/** Options for `CookieStore.set()`. */
interface CookieInit {
  name: string;
  value: string;
  /** Expiry as a DOMHighResTimeStamp (ms since epoch); `null` = session. */
  expires?: number | null;
  domain?: string | null;
  path?: string;
  sameSite?: CookieSameSite;
  partitioned?: boolean;
  /** Lifetime in seconds; mutually exclusive with `expires`. */
  maxAge?: number | null;
}

/** Options for `CookieStore.delete()`. */
interface CookieStoreDeleteOptions {
  name: string;
  domain?: string | null;
  path?: string;
  partitioned?: boolean;
}

/** A cookie as returned by `get()` / `getAll()`. */
interface CookieListItem {
  name: string;
  value: string;
}

type CookieList = CookieListItem[];

/**
 * WHATWG `CookieStore`: asynchronous cookie access. Operates on the same
 * cookie store as `fetch()`.
 *
 * Only present in `fetch_cors_cookie` builds (off in the default lean build).
 *
 * aike has no `Document`; the "current URL" is the running script/module URL
 * (`import.meta.url`). A `file://` script has an opaque origin, so the methods
 * reject with a `SecurityError` — run under an `http(s)` base URL (e.g. via
 * `Aike.evalModule(code, baseUrl)`) to use it.
 */
declare class CookieStore {
  get(name: string): Promise<CookieListItem | null>;
  get(options: CookieStoreGetOptions): Promise<CookieListItem | null>;
  getAll(name: string): Promise<CookieList>;
  getAll(options?: CookieStoreGetOptions): Promise<CookieList>;
  set(name: string, value: string): Promise<void>;
  set(options: CookieInit): Promise<void>;
  delete(name: string): Promise<void>;
  delete(options: CookieStoreDeleteOptions): Promise<void>;
}

/** The global `CookieStore` instance. */
declare const cookieStore: CookieStore;
