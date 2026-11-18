// Type declarations for the zuqe-whatwg WebSocket client.
//
// These declarations match the implementation in `src/websocket.rs`, which
// is backed by tokio-tungstenite. They deliberately also describe the known
// intentional differences from the WHATWG/HTML Standard and from the Web IDL
// bindings browsers produce: see the `Implementation notes` section of each
// declaration. Where the implementation diverges from the standard, the
// types below intentionally model the implementation, not the spec.

// ---------------------------------------------------------------------------
// Event objects
// ---------------------------------------------------------------------------

/**
 * Base object dispatched for every WebSocket event. Not an instance of the
 * DOM `Event` class; it is a plain object with the following own properties.
 */
interface WebSocketEvent {
  /** Event type: "open" | "message" | "error" | "close". */
  readonly type: string;
  /** The WebSocket that dispatched the event. */
  readonly target: WebSocket;
}

/** Plain object dispatched for the `message` event. */
interface WebSocketMessageEvent extends WebSocketEvent {
  /**
   * Message payload. A `string` for text frames; for binary frames a `Blob`
   * when `binaryType` is `"blob"` or an `ArrayBuffer` otherwise.
   */
  readonly data: string | Blob | ArrayBuffer;
  /**
   * Origin of the connection URL (e.g. "https://example.com"). The spec
   * defines an `origin` attribute on the message event; the implementation
   * always sets it to the serialized origin of the WebSocket URL.
   */
  readonly origin: string;
}

/** Plain object dispatched for the `error` event. */
interface WebSocketErrorEvent extends WebSocketEvent {
  /**
   * Human-readable diagnostic. Empty for the spec's opaque `error` event, but
   * this implementation always fills it in: the handshake failure, protocol
   * error, capacity limit or I/O fault that ended the connection.
   */
  readonly message: string;
}

/** Plain object dispatched for the `close` event. */
interface WebSocketCloseEvent extends WebSocketEvent {
  /** True if the connection was closed after a `close()` call was answered. */
  readonly wasClean: boolean;
  /**
   * Close code received from the peer, or `1006` for an abnormal closure
   * (no close frame was sent). `1005` is reported when the peer sent a close
   * frame with no status code.
   */
  readonly code: number;
  /** Reason field of the peer's close frame, or "". */
  readonly reason: string;
}

// ---------------------------------------------------------------------------
// Constructor options
// ---------------------------------------------------------------------------

/**
 * Dictionary argument for the WebSocket constructor (the second argument
 * accepts a `string | string[] | WebSocketOptions`):
 *
 * - `protocols` is a sequence of subprotocol names. Each name must be a valid
 *   RFC 7230 `token`, empty names are rejected, and duplicates are rejected
 *   case-insensitively.
 * - `targetAddressSpace` is accepted for forward compatibility with the
 *   address-space proposal. `"loopback"` behaves as normal; `"local"` and
 *   `"public"` fail the connection asynchronously (error then close,
 *   `1006`); `"private"` (a legacy alias) throws a `TypeError`; any other
 *   value throws a `TypeError`.
 */
interface WebSocketOptions {
  protocols?: string[];
  targetAddressSpace?: "loopback" | "local" | "private" | "public" | string;
}

/** Union accepted as the `protocols` argument of the WebSocket constructor. */
type WebSocketProtocols = string | string[] | WebSocketOptions;

// ---------------------------------------------------------------------------
// WebSocket
// ---------------------------------------------------------------------------

/**
 * WHATWG `WebSocket` (client only). Server-side WebSocket support is not part
 * of zuqe-whatwg; see the `aike` HTTP server WS integration instead.
 *
 * **Constructor**
 *
 * - `url` is parsed with the document base (`self.location.href`, or
 *   `__wptClientUrl` / `__wptClientOrigin` when set by the WPT harness), so
 *   relative URLs and `http:`/`https:` URLs (mapped to `ws:`/`wss:`) are
 *   accepted. `ws:`, `wss:`, `http:` and `https:` are the supported schemes.
 *   Fragments are rejected. Throws a `SyntaxError` DOMException when the URL
 *   is not valid, uses an unsupported scheme, contains a fragment, or the
 *   scheme is not allowed.
 * - An insecure `ws:` URL opened from an `https:` document fails the
 *   connection asynchronously (mixed content), matching browser behavior.
 * - Subprotocol names are validated as RFC 7230 tokens; invalid or
 *   case-insensitively duplicated names throw a `SyntaxError` DOMException.
 * - userinfo in the URL (`ws://user:pass@host/`) is stripped from the
 *   request URL and sent as HTTP Basic auth.
 *
 * **Error model** — the constructor and `send()` / `close()` throw real
 * `DOMException`s:
 *
 * - `SyntaxError` (code 12): invalid URL/scheme/fragment/subprotocol; or a
 *   close `reason` longer than 123 bytes (UTF-8).
 * - `InvalidAccessError` (code 15): a close `code` that is not `1000` and not
 *   inside 3000–4999.
 * - `InvalidStateError` (code 11): `send()` called while `readyState` is
 *   `CONNECTING`.
 * - `TypeError`: invalid `WebSocketOptions` values (`targetAddressSpace`).
 *
 * **Event model**
 *
 * Events are dispatched with plain event-like objects (`WebSocketEvent`),
 * *not* instances of the DOM `Event` class; there is no DOM in zuqe-whatwg.
 * Handler attributes are null when unset.
 *
 * **Differences from the spec and the browsers**
 *
 * - `addEventListener` keeps multiple listeners per type, in registration
 *   order (a duplicate `(type, function)` pair is ignored). Setting the
 *   `on<type>` handler attribute dispatches in addition to these listeners,
 *   with the handler attribute called first.
 * - `removeEventListener` removes a previously added listener (no-op when the
 *   pair is not registered).
 * - `dispatchEvent` dispatches to the handler attribute and listeners and
 *   returns `true`; it returns `false` for a non-object event, or one whose
 *   `type` is not one of open/message/error/close.
 * - `onmessage`/`onopen`/`onerror`/`onclose` cannot be set to non-callable
 *   values (setting a non-callable value clears the handler to `null`, like
 *   the spec's `[TreatNonCallableAsNull]`).
 * - `binaryType` ignores values other than `"blob"` / `"arraybuffer"`
 *   silently (it does **not** throw), which matches the WPT suite's
 *   expectations.
 * - `bufferedAmount` counts bytes accepted by `send()` that have not yet been
 *   written to the socket. Bytes written by the network task are subtracted
 *   only when the event loop advances, so a `send()` followed by a synchronous
 *   read of `bufferedAmount` in the same task always includes the bytes just
 *   queued (spec: "increase bufferedAmount by the number of bytes"). It is
 *   not a promise about kernel/TCP buffering.
 * - `extensions` is the extensions negotiated during the opening handshake
 *   (`Sec-WebSocket-Extensions`), e.g. `"permessage-deflate"` when the server
 *   accepted the RFC 7692 permessage-deflate offer; `""` when none was
 *   negotiated.
 * - `protocol` is the server-selected subprotocol, `""` when none was
 *   negotiated.
 * - There is no `WebSocketStream` / `WebSocketError` 3:
 *   that stream-based proposal is **not** implemented.
 * - `terminate()` (force-abort without a close handshake) is **not**
 *   implemented; `close()` performs the closing handshake.
 * - `permessage-deflate` (RFC 7692) is negotiated when the server accepts the
 *   offered extension; negotiated parameters (window bits, context takeover)
 *   apply and compressed frames use the RSV1 compressed bit. `extensions`
 *   reports the negotiated value. The offer is always sent — the WHATWG API
 *   exposes no compression control parameter, matching browsers — with a
 *   15-bit window, context takeover enabled and the zlib default compression
 *   level (performance-leaning: better ratio, ~32 KiB of compressor/decompressor
 *   state per direction). A server may reply with `server_no_context_takeover`,
 *   `client_no_context_takeover` or a smaller `server_max_window_bits` to trade
 *   compression ratio for memory; those negotiated values bound the
 *   per-message compression state.
 * - No compression/extension negotiation happens from `close()`; a received
 *   protocol error simply yields `code = 1006` (abnormal) and `wasClean =
 *   false`. A peer that sends a close frame without a status code produces
 *   `1005`.
 * - Binary messages arriving as blobs are created via `blob_from_bytes`
 *   with MIME type `""`.
 *
 * **Resource limits** (on by default; not exposed as JS options — the spec has
 * no configuration surface for them)
 *
 * | Limit | Default | Behaviour when exceeded |
 * | --- | --- | --- |
 * | `max_message_size` | 64 MiB | connection fails, `code = 1006`, `error` message names the limit |
 * | `max_frame_size` | 16 MiB | same |
 * | outbound queue (`bufferedAmount`) | 8 MiB | `send()` does not enqueue; connection fails with `1006` and a `bufferedAmount exceeds …` diagnostic |
 * | handshake timeout | 30 s | connection fails with `1006`, `error.message` reports the timeout |
 * | close-handshake timeout | 10 s | after `close()` sends its frame, an unanswered peer close fails the connection with `1006` |
 *
 * There is deliberately **no idle timeout**: an idle but open connection stays
 * open (the WPT `keeping-connection-open` expectation), and protocol-level
 * pings are answered but not generated.
 */
declare class WebSocket {
  /** The WebSocket ready state. `0` while connecting, `1` once open. */
  readonly CONNECTING: number;
  /** The WebSocket ready state. `1` while the connection is open. */
  readonly OPEN: number;
  /** The WebSocket ready state. `2` while a close handshake is running. */
  readonly CLOSING: number;
  /** The WebSocket ready state. `3` once the connection is closed. */
  readonly CLOSED: number;

  /** Static ready-state constants (mirror the instance properties). */
  static readonly CONNECTING: number;
  /** Static ready-state constants. */
  static readonly OPEN: number;
  /** Static ready-state constants. */
  static readonly CLOSING: number;
  /** Static ready-state constants. */
  static readonly CLOSED: number;

  /**
   * @param url - ws:, wss:, http:, or https: URL (http/https are translated to
   *   ws/wss). Relative URLs resolve against the document base
   *   (`self.location.href` / `__wptClientUrl`). Fragments are rejected.
   * @param protocols - A subprotocol name, an array of subprotocol names, or a
   *   WebSocketOptions dictionary.
   * @throws DOMException (`SyntaxError`) on invalid URL/scheme/fragment/subprotocol.
   * @throws DOMException (`SyntaxError`) also thrown for an invalid close reason.
   * @throws TypeError for invalid `targetAddressSpace` values.
   */
  constructor(url: string | URL, protocols?: WebSocketProtocols);

  /** Ready state constant (0..3). */
  readonly readyState: number;
  /** The resolved absolute URL of the connection. */
  readonly url: string;
  /** Server-selected subprotocol, or `""` when none. */
  readonly protocol: string;
  /**
   * Extensions negotiated during the opening handshake (e.g. `"permessage-deflate"`
   * when the server accepted the RFC 7692 permessage-deflate offer), or `""`.
   */
  readonly extensions: string;
  /**
   * Bytes accepted by `send()` and not yet written to the socket. Updated
   * synchronously by `send()`; written bytes are subtracted when the event
   * loop advances. See "Implementation notes" above.
   */
  readonly bufferedAmount: number;
  /**
   * Binary data type for incoming binary messages: `"blob"` (default) or
   * `"arraybuffer"`. Assigning any other value is silently ignored.
   */
  binaryType: "blob" | "arraybuffer";

  /** Handler for the `open` event, or `null`. */
  onopen: ((event: WebSocketEvent) => void) | null;
  /** Handler for the `message` event, or `null`. */
  onmessage: ((event: WebSocketMessageEvent) => void) | null;
  /** Handler for the `error` event, or `null`. */
  onerror: ((event: WebSocketErrorEvent) => void) | null;
  /** Handler for the `close` event, or `null`. */
  onclose: ((event: WebSocketCloseEvent) => void) | null;

  /**
   * Send text or binary data.
   *
   * - `Blob`, `ArrayBuffer`, `TypedArray` and `DataView` sources are sent as
   *   a binary frame containing their bytes (a `DataView` sends only its view
   *   window, not the whole backing buffer).
   * - Any other value — including a string — is coerced with `String()` and
   *   sent as a text frame, matching the Web IDL `(USVString or Blob or
   *   ArrayBuffer or ArrayBufferView)` union resolution.
   * - Throws `InvalidStateError` when `readyState` is `CONNECTING`. Sending
   *   while `CLOSING`/`CLOSED` is ignored.
   */
  send(data: string | Blob | ArrayBuffer | ArrayBufferView): void;

  /**
   * Begin the closing handshake.
   *
   * @param code - Close code: one of `1000`, or `3000`–`4999` inclusive.
   * @param reason - UTF-8 reason string, at most 123 bytes.
   * @throws DOMException (`InvalidAccessError`) for a `code` outside those ranges.
   * @throws DOMException (`SyntaxError`) for a `reason` longer than 123 bytes.
   */
  close(code?: number, reason?: string): void;

  /**
   * EventTarget subset. Appends a listener for `type`, keeping any already
   * registered listeners for that type; a duplicate `(type, function)` pair is
   * ignored. Non-callable listeners are ignored.
   */
  addEventListener(
    type: "open" | "message" | "error" | "close" | string,
    listener: ((event: any) => void) | ((event: WebSocketEvent) => void),
    options?: { once?: boolean; capture?: boolean; passive?: boolean },
  ): void;
  /**
   * Remove a listener previously passed to `addEventListener`. No-op when the
   * pair is not registered. Only the first matching pair is relevant; all
   * matching registrations are removed.
   */
  removeEventListener(
    type: string,
    listener: ((event: any) => void) | null,
    options?: { once?: boolean; capture?: boolean; passive?: boolean },
  ): void;
  /**
   * Dispatch `event` to the `on<type>` handler and to the listeners for its
   * `type`. Returns `true` when an event was dispatched, and `false` when the
   * argument is not an object or its `type` is not one of
   * `"open" | "message" | "error" | "close"`.
   */
  dispatchEvent(event: WebSocketEvent): boolean;
}
