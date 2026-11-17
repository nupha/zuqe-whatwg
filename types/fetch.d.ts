// Type declarations for the zuqe-whatwg fetch API.
//
// These declarations match the implementation in `src/fetch/mod.rs`.

// ---------------------------------------------------------------------------
// WHATWG Fetch — Headers / Request / Response / fetch
// ---------------------------------------------------------------------------

/** A header name/value pair. */
type HeadersInit = Headers | Record<string, string> | Array<[string, string]>;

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

/** Fetch input: a `Request` object or a URL string. */
type RequestInfo = Request | string;

/**
 * WHATWG Fetch `Headers` class (per the Fetch Standard).
 *
 * Throws `TypeError` on an invalid header name (must be a token) or value
 * (no control characters). `set`/`append` strip leading/trailing whitespace
 * from the value.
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
  /** Returns an array of header names. */
  keys(): string[];
  /** Returns an array of header values. */
  values(): string[];
  /** Returns an array of [name, value] pairs. */
  entries(): Array<[string, string]>;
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
  /** Request body (string or TypedArray). */
  body?: BodyInit;
  /** Redirect mode: "follow" | "error" | "manual". Default "follow". */
  redirect?: "follow" | "error" | "manual";
  /** AbortSignal to cancel the request. */
  signal?: AbortSignal;
  /**
   * Body duplex mode. Only `"half"` is accepted; required when `body` is a
   * `ReadableStream`, rejected otherwise.
   */
  duplex?: "half";
  /** Aike extension: timeout in seconds (>0 overrides the 30s default). */
  timeout?: number;
  /** Request mode (structural only): "cors" | "no-cors" | "same-origin" | "navigate". */
  mode?: string;
  /**
   * Credentials mode: "omit" | "same-origin" | "include". Default "include".
   *
   * Aike default (no `fetch_cors` feature): "same-origin" also behaves as
   * "include", as there is no client origin to scope cookies to.
   */
  credentials?: "omit" | "same-origin" | "include";
  /** Cache mode (structural only). */
  cache?: string;
  /** Referrer URL, or "about:client" for none. */
  referrer?: string;
  /** Referrer policy (structural only). */
  referrerPolicy?: string;
  /** Subresource integrity metadata (structural only). */
  integrity?: string;
  /** Keep-alive flag. */
  keepalive?: boolean;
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
  /** Referrer URL. */
  readonly referrer: string;
  /** Referrer policy. */
  readonly referrerPolicy: string;
  /** Request mode. Default "cors"; not enforced without `fetch_cors`. */
  readonly mode: string;
  /** Credentials mode, as given. See {@link RequestInit.credentials}. */
  readonly credentials: string;
  /** Cache mode. */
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
  /** Body duplex mode (empty string unless set to "half"). */
  readonly duplex: string;
  /** Whether this is a reload navigation request. Always false here. */
  readonly isReloadNavigation: boolean;
  /** Whether this is a history navigation request. Always false here. */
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
  constructor(
    body?: BodyInit,
    init?: { status?: number; statusText?: string; headers?: HeadersInit },
  );
  /** Response type: "default" | "basic" | "error" | "opaqueredirect". */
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
   * Returns a redirect response (status 301/302/303/307/308) with a Location header.
   * @param url - Redirect target.
   * @param status - Redirect status; defaults to 302.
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
 * If the request is aborted via `init.signal`, the returned Promise rejects
 * with a `TypeError` whose `name` is "AbortError".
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
