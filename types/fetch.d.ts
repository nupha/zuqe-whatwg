// Type declarations for the zuqe-whatwg fetch API.
//
// These declarations match the implementation in `src/fetch/` (the public
// surface is installed by `src/fetch/fetch.rs`).

// ---------------------------------------------------------------------------
// WHATWG Fetch — Headers / Request / Response / fetch
// ---------------------------------------------------------------------------

/** A header name/value pair, or any iterable of such pairs. */
type HeadersInit =
  | Headers
  | Record<string, string>
  | Iterable<[string, string]>;

/**
 * Request/response body source: a string, a binary buffer, a `Blob`, a
 * `FormData`, a `URLSearchParams`, or a byte `ReadableStream`.
 *
 * A `ReadableStream` body is only accepted by `new Request()` together with
 * `duplex: "half"`.
 */
type BodyInit =
  | string
  | ArrayBufferView
  | ArrayBuffer
  | Blob
  | FormData
  | URLSearchParams
  | ReadableStream<Uint8Array>;

/**
 * Fetch input: a `Request` object, a URL string, or (runtime extension) any
 * object with a `href` property such as a `URL` instance.
 */
type RequestInfo = Request | string | { href: string };

/**
 * WHATWG Fetch `Headers` class (per the Fetch Standard).
 *
 * Throws `TypeError` on an invalid header name (must be a token) or value
 * (no control characters). `set`/`append` strip leading/trailing whitespace
 * from the value. The constructor accepts an iterable of `[name, value]` pairs
 * (each exactly two elements), a record, another `Headers`, or `undefined`
 * (`null` throws).
 */
declare class Headers {
  /** Construct from name/value pairs, a record, or another Headers. */
  constructor(init?: HeadersInit);
  /** Append a value (comma-joined if the name already exists). */
  append(name: string, value: string): void;
  /** Delete all values for a name. */
  delete(name: string): void;
  /** Get the combined value for a name, or null if absent. */
  get(name: string): string | null;
  /** Check if a name exists. */
  has(name: string): boolean;
  /** Set a name to a single value (replacing any existing values). */
  set(name: string, value: string): void;
  /** Iterate as (value, key, headers). */
  forEach(
    callback: (value: string, key: string, parent: Headers) => void,
  ): void;
  /** Returns an iterator over header names (`Headers Iterator`). */
  keys(): IterableIterator<string>;
  /** Returns an iterator over header values (`Headers Iterator`). */
  values(): IterableIterator<string>;
  /** Returns an iterator over [name, value] pairs (`Headers Iterator`). */
  entries(): IterableIterator<[string, string]>;
  /**
   * Returns every `Set-Cookie` value as a separate array element.
   *
   * `get("set-cookie")` cannot express several cookies — each value may itself
   * contain a comma (`Expires=Wed, 21 Oct 2035 07:28:00 GMT`), so the
   * comma-joined result is not splittable.
   */
  getSetCookie(): string[];
  /** Default iterator yields [name, value] pairs. */
  [Symbol.iterator](): IterableIterator<[string, string]>;
}

/** Options for `fetch()` and `new Request()`. */
interface RequestInit {
  /** HTTP method. Defaults to "GET". */
  method?: string;
  /** Request headers. */
  headers?: HeadersInit;
  /**
   * Request body (string, BufferSource, Blob, FormData, URLSearchParams, or a
   * byte stream). A `GET`/`HEAD` request with a body throws; a `ReadableStream`
   * body requires `duplex: "half"` and must be unlocked, and is rejected with
   * `keepalive: true`.
   */
  body?: BodyInit;
  /** Redirect mode: "follow" | "error" | "manual". Default "follow". */
  redirect?: "follow" | "error" | "manual";
  /** AbortSignal to cancel the request. */
  signal?: AbortSignal;
  /**
   * Body duplex mode. `"half"` is the only accepted value. `new Request()`
   * rejects any other value outright; `fetch()` requires it when `body` is a
   * `ReadableStream`.
   */
  duplex?: "half";
  /** Aike extension: timeout in seconds (>0 overrides the 30s default). */
  timeout?: number;
  /**
   * Request mode: "same-origin" | "no-cors" | "cors" | "websocket". Default
   * "cors". "navigate" is rejected at construction (it is never constructible).
   */
  mode?: "same-origin" | "no-cors" | "cors" | "websocket";
  /**
   * Credentials mode: "omit" | "same-origin" | "include". Default "same-origin".
   *
   * Without the `fetch_cors_cookie` feature "same-origin" also behaves as
   * "include", as there is no client origin to scope cookies to.
   */
  credentials?: "omit" | "same-origin" | "include";
  /**
   * Cache mode: "default" | "no-store" | "reload" | "no-cache" |
   * "force-cache" | "only-if-cached". Default "default".
   * "only-if-cached" additionally requires `mode: "same-origin"`.
   */
  cache?:
    | "default"
    | "no-store"
    | "reload"
    | "no-cache"
    | "force-cache"
    | "only-if-cached";
  /** Referrer URL, or "about:client" for none. Default "about:client". */
  referrer?: string;
  /**
   * Referrer policy. Default `""`. Validated against the Fetch set:
   * "" | "no-referrer" | "no-referrer-when-downgrade" | "same-origin" |
   * "origin" | "strict-origin" | "origin-when-cross-origin" |
   * "strict-origin-when-cross-origin" | "unsafe-url".
   */
  referrerPolicy?: string;
  /** Subresource integrity metadata (structural only). */
  integrity?: string;
  /** Keep-alive flag. Validated but carries no network-lifetime guarantee. */
  keepalive?: boolean;
  /** Request priority: "high" | "low" | "auto". Validated; used only as a hint. */
  priority?: "high" | "low" | "auto";
  /** Forbidden legacy option: only `null` is allowed. */
  window?: null;
  /** Whether the request is a reload navigation (structural flag). */
  isReloadNavigation?: boolean;
  /** Whether the request is a history navigation (structural flag). */
  isHistoryNavigation?: boolean;
}

/**
 * WHATWG Fetch `Request` class.
 */
declare class Request {
  constructor(input: RequestInfo, init?: RequestInit);
  /** HTTP method. */
  readonly method: string;
  /** Request URL. */
  readonly url: string;
  /** Request destination (always ""). */
  readonly destination: string;
  /** Referrer URL resolved/validated against the Fetch rules; "about:client" by default. */
  readonly referrer: string;
  /** Referrer policy: `""` or one of the Fetch values listed on {@link RequestInit.referrerPolicy}. */
  readonly referrerPolicy: string;
  /** Request mode. One of the `RequestInit.mode` values; default "cors". */
  readonly mode: string;
  /** Credentials mode, as given. See {@link RequestInit.credentials}. */
  readonly credentials: string;
  /** Cache mode: `"default" | "no-store" | "reload" | "no-cache" | "force-cache" | "only-if-cached"`. */
  readonly cache: string;
  /** Redirect mode. */
  readonly redirect: "follow" | "error" | "manual";
  /** Integrity metadata. */
  readonly integrity: string;
  /** Keep-alive flag. */
  readonly keepalive: boolean;
  /** AbortSignal, or null. */
  readonly signal: AbortSignal | null;
  /** Request headers. */
  readonly headers: Headers;
  /** Whether the body has been consumed. */
  readonly bodyUsed: boolean;
  /** Body duplex mode. Always `"half"`: any other value is rejected at construction. */
  readonly duplex: "half";
  /** Whether this is a reload navigation request. `RequestInit.isReloadNavigation`, default false. */
  readonly isReloadNavigation: boolean;
  /** Whether this is a history navigation request. `RequestInit.isHistoryNavigation`, default false. */
  readonly isHistoryNavigation: boolean;
  /** ReadableStream over request body chunks, or null if none. */
  readonly body: ReadableStream<Uint8Array> | null;
  /** Read the body as bytes. */
  bytes(): Promise<Uint8Array>;
  /** Read the body as an ArrayBuffer. */
  arrayBuffer(): Promise<ArrayBuffer>;
  /** Read the body as a string. */
  text(): Promise<string>;
  /** Read and parse the body as JSON. */
  json(): Promise<any>;
  /** Read the body as a `Blob`, typed with the request's Content-Type. */
  blob(): Promise<Blob>;
  /** Read and parse the body as `multipart/form-data`. */
  formData(): Promise<FormData>;
  /** Read the body as a `ReadableStream` of decoded string chunks. */
  textStream(): ReadableStream<string>;
  /** Clone the request (fails if the body was already consumed). */
  clone(): Request;
}

/**
 * WHATWG Fetch `Response` class (strict spec subset, no aike extensions).
 */
declare class Response {
  /**
   * @param body - Response body (null/undefined for a null body). 204/205/304
   *   reject a body with a `TypeError`; a stream body must be unlocked.
   * @param init - `status` must be 200–599 (else `RangeError`; 204/205/304 may
   *   not carry a body), `statusText` must be a valid reason phrase.
   */
  constructor(
    body?: BodyInit,
    init?: { status?: number; statusText?: string; headers?: HeadersInit },
  );
  /** Response type: "basic" | "cors" | "default" | "error" | "opaque" | "opaqueredirect". */
  readonly type: string;
  /** Response URL. */
  readonly url: string;
  /** Whether the request was redirected. */
  readonly redirected: boolean;
  /** HTTP status code. */
  readonly status: number;
  /** Whether status is in the 2xx range. */
  readonly ok: boolean;
  /** HTTP status text. */
  readonly statusText: string;
  /** Response headers. */
  readonly headers: Headers;
  /** Whether the body has been consumed. */
  readonly bodyUsed: boolean;
  /** ReadableStream over response body chunks, or null for null-body responses. */
  readonly body: ReadableStream<Uint8Array> | null;
  /** Read the entire body as bytes. */
  bytes(): Promise<Uint8Array>;
  /** Read the entire body as a string. */
  text(): Promise<string>;
  /** Read and parse the entire body as JSON. */
  json(): Promise<any>;
  /** Read the entire body as an ArrayBuffer. */
  arrayBuffer(): Promise<ArrayBuffer>;
  /** Read the entire body as a `Blob`, typed with the response Content-Type. */
  blob(): Promise<Blob>;
  /** Read and parse the body as `multipart/form-data`. */
  formData(): Promise<FormData>;
  /** Read the body as a `ReadableStream` of decoded string chunks. */
  textStream(): ReadableStream<string>;
  /** Clone the response (fails if the body was already consumed). */
  clone(): Response;
  /** Returns a network-error response (type "error", null body). */
  static error(): Response;
  /**
   * Returns a redirect response with a Location header.
   * @param url - Redirect target (resolved against the module base URL when relative).
   * @param status - One of 301, 302, 303, 307 or 308; defaults to 302. Any other
   *   value throws a `RangeError`; an unresolvable url throws a `TypeError`.
   */
  static redirect(url: string, status?: number): Response;
  /** Returns a JSON response with Content-Type: application/json. */
  static json(
    data: any,
    init?: { status?: number; statusText?: string; headers?: HeadersInit },
  ): Response;
}

/**
 * Fetch a resource. Resolves to a `Response` once response headers arrive.
 *
 * `fetch()` never throws synchronously: request-construction errors (bad URL,
 * invalid `RequestInit` value, invalid header) reject the promise. If the
 * request is aborted via `init.signal`, the promise rejects with the signal's
 * `reason` (a `DOMException` named `"AbortError"` by default). Network/timeout
 * failures reject with a `TypeError` carrying an extra `code` member
 * (`"timeout" | "connect" | "dns" | "tls" | "redirect" | "integrity" | "other"`).
 *
 * @param input - A `Request` object or a URL string.
 * @param init - Optional `RequestInit`.
 */
declare function fetch(
  input: RequestInfo,
  init?: RequestInit,
): Promise<Response>;

/**
 * Runtime-level switch on `fetch` itself (aike extension, not per-request).
 * Browser CORS/cookie semantics have no switch — they follow the compile-time
 * `fetch_cors_cookie` feature (off by default; WPT builds enable it).
 */
declare namespace fetch {
  /**
   * Whether this runtime's `fetch()` skips TLS certificate
   * validation. A test/dev escape hatch for self-signed servers; default off.
   */
  let allowInsecureTLS: boolean;
}
