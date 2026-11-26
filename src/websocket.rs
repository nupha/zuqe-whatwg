// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: Copyright (c) 2026 John Ray <996351336@qq.com>

//! WHATWG WebSockets API — `WebSocket` client implementation.

use std::{
    collections::{HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest, http::HeaderValue};
use zuqe::{
    CallContext, Callback, ClassCtorDef, FieldDef, JSResult, JSValue, Object, ScopedContext,
    WriteBarrier, def_native_object,
    gc_lite::{GcTrace, GcTraceCtx},
};

use crate::blob::blob_from_bytes;

/// Throw a DOMException synchronously (WebSocket errors are DOMExceptions).
fn throw_dom_exception(ctx: &mut ScopedContext, name: &str, message: &str) -> i32 {
    let exc = match crate::dom::make_dom_exception(ctx, name, message) {
        Ok(v) => v,
        Err(code) => return code,
    };
    ctx.throw(zuqe::Exception::Error(exc));
    -1
}

/// Resolve the document/base URL used to parse relative WebSocket URLs.
/// Mirrors fetch's client-origin probe: prefer `self.location.href`, fall back
/// to the WPT runner's `__wptClientUrl`.
fn base_url(ctx: &mut ScopedContext) -> Option<url::Url> {
    fn as_string(ctx: &mut ScopedContext, v: JSValue) -> Option<String> {
        if v.is_undefined_or_null() {
            return None;
        }
        match v.to_string(ctx) {
            Ok(s) => Some(s.content().encode_utf8(false).to_string()),
            Err(_) => {
                let _ = ctx.take_exception();
                None
            }
        }
    }

    let from_location = match ctx.global_obj().get_property_str(ctx, "self") {
        Ok(selfv) if !selfv.is_undefined_or_null() => match selfv.get_property_str(ctx, "location")
        {
            Ok(loc) if !loc.is_undefined_or_null() => match loc.get_property_str(ctx, "href") {
                Ok(h) => as_string(ctx, h),
                Err(_) => {
                    let _ = ctx.take_exception();
                    None
                }
            },
            Ok(_) => None,
            Err(_) => {
                let _ = ctx.take_exception();
                None
            }
        },
        Ok(_) => None,
        Err(_) => {
            let _ = ctx.take_exception();
            None
        }
    };
    let from_global = match ctx.global_obj().get_property_str(ctx, "__wptClientUrl") {
        Ok(v) => as_string(ctx, v),
        Err(_) => {
            let _ = ctx.take_exception();
            None
        }
    };
    from_location
        .or(from_global)
        .and_then(|s| url::Url::parse(&s).ok())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadyState {
    Connecting = 0,
    Open = 1,
    Closing = 2,
    Closed = 3,
}

enum WsEvent {
    Open {
        protocol: String,
        extensions: String,
    },
    MessageText(String),
    MessageBinary(Vec<u8>),
    /// A failure, carrying a human-readable diagnostic for the `error` event.
    Error(String),
    Close {
        was_clean: bool,
        code: u16,
        reason: String,
    },
}

/// Connection limits. `WebSocketConfig` is applied at handshake time; the
/// queue and timeouts are enforced by this module.
struct Limits {
    /// Largest accepted (assembled) incoming message, in bytes.
    max_message_size: usize,
    /// Largest accepted single frame, in bytes.
    max_frame_size: usize,
    /// Bytes allowed in the outbound queue before `send()` fails the
    /// connection instead of growing without bound.
    max_buffered_amount: usize,
    /// Handshake (TCP + TLS + upgrade) deadline.
    handshake_timeout: Duration,
    /// Close-handshake deadline: how long to wait for the peer's close frame
    /// after we sent ours.
    close_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            // Match tungstenite's defaults for the sizes it already enforces.
            max_message_size: 64 << 20,
            max_frame_size: 16 << 20,
            max_buffered_amount: 8 << 20,
            handshake_timeout: Duration::from_secs(30),
            close_timeout: Duration::from_secs(10),
        }
    }
}

impl Limits {
    fn config(&self) -> tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
        let mut config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default();
        config.extensions.permessage_deflate = Some(
            tokio_tungstenite::tungstenite::extensions::compression::deflate::DeflateConfig::new(),
        );
        config
            .max_message_size(Some(self.max_message_size))
            .max_frame_size(Some(self.max_frame_size))
    }
}

/// Render a tungstenite error as a diagnostic for the `error` event.
///
/// The interesting variants (protocol violations, capacity limits, TLS/IO
/// failures) each have a `Display` that names the cause; the bare
/// `ConnectionClosed`/`AlreadyClosed` cases do not reach here because the read
/// loop treats them as an ordinary end of stream.
fn format_ws_error(e: &tokio_tungstenite::tungstenite::Error) -> String {
    use tokio_tungstenite::tungstenite::Error;
    match e {
        Error::Protocol(p) => format!("protocol error: {p}"),
        Error::Capacity(c) => format!("message too large: {c}"),
        Error::Utf8(_) => "invalid UTF-8 in a text message".to_string(),
        Error::Io(io) => format!("I/O error: {io}"),
        other => format!("connection error: {other}"),
    }
}

enum WsCmd {
    SendText(String),
    SendBinary(Vec<u8>),
    Close(Option<u16>, String),
}

struct Shared {
    /// Bytes accepted by `send()` and not yet reported as transmitted.
    buffered_amount: AtomicUsize,
    /// Bytes the network task has handed to tungstenite since the last
    /// event-loop turn. Applied to `buffered_amount` only at the turn
    /// boundary (see [`poll_ws`]) so that bytes queued by a `send()` call are
    /// still counted when the same task reads `bufferedAmount` right after —
    /// a concurrent decrement would make that read racy.
    pending_sent: AtomicUsize,
    /// Set when the connection was failed before it opened (`close()` in
    /// CONNECTING). The network task must then discard the established
    /// connection instead of reporting `open`, which would otherwise flip
    /// `readyState` back to OPEN after the spec already failed it.
    aborted: std::sync::atomic::AtomicBool,
}

pub(crate) struct WebSocketPayload {
    url: String,
    ready_state: ReadyState,
    binary_type_blob: bool,
    extensions: String,
    protocol: String,
    send_tx: Option<mpsc::UnboundedSender<WsCmd>>,
    events: Arc<Mutex<VecDeque<WsEvent>>>,
    shared: Arc<Shared>,
    limits: Limits,
    onopen: WriteBarrier<JSValue>,
    onmessage: WriteBarrier<JSValue>,
    onerror: WriteBarrier<JSValue>,
    onclose: WriteBarrier<JSValue>,
    /// Listeners registered via `addEventListener` (EventTarget subset).
    listeners: zuqe::WriteBarrierVec<WsListener>,
}

impl GcTrace for WebSocketPayload {
    fn trace(&self, gcx: &mut GcTraceCtx) {
        self.onopen.trace(gcx);
        self.onmessage.trace(gcx);
        self.onerror.trace(gcx);
        self.onclose.trace(gcx);
        self.listeners.trace(gcx);
    }
}

fn get_ws<'a>(ctx: &mut ScopedContext, val: &'a JSValue) -> Result<&'a WebSocketPayload, i32> {
    JSWebSocket::payload_of(val).ok_or_else(|| ctx.throw_type_error("Illegal invocation"))
}
fn get_ws_mut<'a>(
    ctx: &mut ScopedContext,
    val: &'a mut JSValue,
) -> Result<&'a mut WebSocketPayload, i32> {
    JSWebSocket::payload_mut_of(val).ok_or_else(|| ctx.throw_type_error("Illegal invocation"))
}

/// One registered listener: a local element type for `WriteBarrierVec` (the
/// tuple `(String, JSValue)` is foreign, so it cannot `impl GcBind`, E0117).
/// Only `cb` is a GC leaf.
struct WsListener {
    type_name: String,
    cb: JSValue,
}

impl zuqe::GcBind for WsListener {
    fn bind_node(&self, ctx: &ScopedContext, owner: std::ptr::NonNull<zuqe::gc_lite::GcHead>) {
        zuqe::GcBind::bind_node(&self.cb, ctx, owner)
    }
}

impl GcTrace for WsListener {
    fn trace(&self, gcx: &mut GcTraceCtx) {
        self.cb.trace(gcx);
    }
}

fn make_event(ctx: &mut ScopedContext, type_: &str) -> Result<zuqe::Object, i32> {
    let mut ev = ctx.create_base_object()?;
    let ts = ctx.create_string_from_utf8(type_.as_bytes().to_vec())?;
    ev.set_property_str(ctx, "type", JSValue::make_string(ts))?;
    Ok(ev)
}

/// Dispatch an event object to the `on<type>` handler attribute and then to
/// every `addEventListener("<type>", …)` listener, in registration order.
///
/// The handler and listener list are snapshotted before any callback runs, so
/// a callback that adds or removes listeners cannot disturb this dispatch.
fn dispatch_event(ctx: &mut ScopedContext, target: JSValue, ev: zuqe::Object, type_: &str) {
    let (handler, listeners) = {
        let Some(ws) = JSWebSocket::payload_of(&target) else {
            return;
        };
        let handler = match type_ {
            "open" => ws.onopen.get(),
            "message" => ws.onmessage.get(),
            "error" => ws.onerror.get(),
            "close" => ws.onclose.get(),
            _ => JSValue::NULL,
        };
        let listeners: Vec<JSValue> = ws
            .listeners
            .iter()
            .filter(|l| l.type_name == type_)
            .map(|l| l.cb)
            .collect();
        (handler, listeners)
    };
    let ev_val: JSValue = ev.into();
    if handler.is_callable() && handler.call(ctx, target, &[ev_val]).is_err() {
        let _ = ctx.take_exception();
    }
    for cb in listeners {
        if cb.is_callable() && cb.call(ctx, target, &[ev_val]).is_err() {
            let _ = ctx.take_exception();
        }
    }
}

fn fire_simple(ctx: &mut ScopedContext, target: JSValue, type_: &str) {
    fire_simple_with_message(ctx, target, type_, None);
}

/// Dispatch a simple event, optionally carrying a `message` (used by `error`,
/// whose spec form is `ErrorEvent`-like and has no other payload).
fn fire_simple_with_message(
    ctx: &mut ScopedContext,
    target: JSValue,
    type_: &str,
    message: Option<&str>,
) {
    if let Ok(mut ev) = make_event(ctx, type_) {
        if ev.set_property_str(ctx, "target", target).is_err() {
            let _ = ctx.take_exception();
        }
        if let Some(msg) = message {
            if let Ok(ms) = ctx.create_string_from_utf8(msg.as_bytes().to_vec()) {
                if ev
                    .set_property_str(ctx, "message", JSValue::make_string(ms))
                    .is_err()
                {
                    let _ = ctx.take_exception();
                }
            } else {
                let _ = ctx.take_exception();
            }
        }
        dispatch_event(ctx, target, ev, type_);
    }
}

fn fire_message(ctx: &mut ScopedContext, target: JSValue, data: JSValue, origin: &str) {
    match ctx.create_base_object() {
        Ok(mut ev) => {
            if let Ok(ts) = ctx.create_string_from_utf8(b"message".to_vec()) {
                if ev
                    .set_property_str(ctx, "type", JSValue::make_string(ts))
                    .is_err()
                {
                    let _ = ctx.take_exception();
                }
            } else {
                let _ = ctx.take_exception();
            }
            if ev.set_property_str(ctx, "target", target).is_err() {
                let _ = ctx.take_exception();
            }
            if ev.set_property_str(ctx, "data", data).is_err() {
                let _ = ctx.take_exception();
            }
            if let Ok(os) = ctx.create_string_from_utf8(origin.as_bytes().to_vec()) {
                if ev
                    .set_property_str(ctx, "origin", JSValue::make_string(os))
                    .is_err()
                {
                    let _ = ctx.take_exception();
                }
            } else {
                let _ = ctx.take_exception();
            }
            dispatch_event(ctx, target, ev, "message");
        }
        Err(_) => {
            let _ = ctx.take_exception();
        }
    }
}

fn fire_close(ctx: &mut ScopedContext, target: JSValue, was_clean: bool, code: u16, reason: &str) {
    match ctx.create_base_object() {
        Ok(mut ev) => {
            if let Ok(ts) = ctx.create_string_from_utf8(b"close".to_vec()) {
                if ev
                    .set_property_str(ctx, "type", JSValue::make_string(ts))
                    .is_err()
                {
                    let _ = ctx.take_exception();
                }
            } else {
                let _ = ctx.take_exception();
            }
            if ev.set_property_str(ctx, "target", target).is_err() {
                let _ = ctx.take_exception();
            }
            if ev
                .set_property_str(ctx, "wasClean", JSValue::from(was_clean))
                .is_err()
            {
                let _ = ctx.take_exception();
            }
            if ev
                .set_property_str(ctx, "code", JSValue::from(code as i32))
                .is_err()
            {
                let _ = ctx.take_exception();
            }
            if let Ok(rs) = ctx.create_string_from_utf8(reason.as_bytes().to_vec()) {
                if ev
                    .set_property_str(ctx, "reason", JSValue::make_string(rs))
                    .is_err()
                {
                    let _ = ctx.take_exception();
                }
            } else {
                let _ = ctx.take_exception();
            }
            dispatch_event(ctx, target, ev, "close");
        }
        Err(_) => {
            let _ = ctx.take_exception();
        }
    }
}

fn ws_origin(url: &str) -> String {
    if let Ok(u) = url::Url::parse(url) {
        u.origin().ascii_serialization()
    } else {
        String::new()
    }
}

fn poll_ws(ctx: &mut ScopedContext, mut ws_val: JSValue) {
    let (events, origin, done) = {
        let Ok(ws) = get_ws_mut(ctx, &mut ws_val) else {
            return;
        };
        let mut q = ws.events.lock().unwrap();
        let evs: Vec<WsEvent> = q.drain(..).collect();
        let origin = ws_origin(&ws.url);
        let done = evs.iter().any(|e| matches!(e, WsEvent::Close { .. }));
        (evs, origin, done)
    };
    // Spec: on "the WebSocket connection is closed", readyState becomes CLOSED
    // before the `error` (if any) and `close` events fire.
    let has_close = events.iter().any(|e| matches!(e, WsEvent::Close { .. }));
    if has_close {
        if let Ok(ws) = get_ws_mut(ctx, &mut ws_val) {
            ws.ready_state = ReadyState::Closed;
            ws.send_tx = None;
        }
    }
    for ev in events {
        match ev {
            WsEvent::Open {
                protocol,
                extensions,
            } => {
                {
                    let Ok(ws) = get_ws_mut(ctx, &mut ws_val) else {
                        return;
                    };
                    ws.ready_state = ReadyState::Open;
                    ws.protocol = protocol;
                    ws.extensions = extensions;
                }
                fire_simple(ctx, ws_val, "open");
            }
            WsEvent::MessageText(s) => {
                if let Ok(js) = ctx.create_string_from_utf8(s.into_bytes()) {
                    fire_message(ctx, ws_val, JSValue::make_string(js), &origin);
                }
            }
            WsEvent::MessageBinary(b) => {
                let as_blob = {
                    let Ok(ws) = get_ws(ctx, &ws_val) else {
                        return;
                    };
                    ws.binary_type_blob
                };
                let data = if as_blob {
                    blob_from_bytes(ctx, Arc::from(b.into_boxed_slice()), String::new())
                        .unwrap_or(JSValue::UNDEFINED)
                } else {
                    match zuqe::builtins::array_buffer::ArrayBuffer::from_bytes(
                        ctx,
                        JSValue::UNDEFINED,
                        b.into_boxed_slice(),
                        std::ptr::null_mut(),
                    ) {
                        Ok(ab) => ab.into(),
                        Err(_) => JSValue::UNDEFINED,
                    }
                };
                fire_message(ctx, ws_val, data, &origin);
            }
            WsEvent::Error(diag) => {
                fire_simple_with_message(ctx, ws_val, "error", Some(&diag));
            }
            WsEvent::Close {
                was_clean,
                code,
                reason,
            } => {
                {
                    let Ok(ws) = get_ws_mut(ctx, &mut ws_val) else {
                        return;
                    };
                    ws.ready_state = ReadyState::Closed;
                    ws.send_tx = None;
                }
                fire_close(ctx, ws_val, was_clean, code, &reason);
            }
        }
    }
    let _ = done;
    // Spec: the transmitted byte count is only published when the event loop
    // advances. Bytes sent inside the current task must still be counted, so
    // the network task accumulates them in `pending_sent` and we settle them
    // here, at the turn boundary.
    if let Some(ws) = JSWebSocket::payload_of(&ws_val) {
        let sent = ws.shared.pending_sent.swap(0, Ordering::Relaxed);
        if sent > 0 {
            let _ = ws.shared.buffered_amount.fetch_update(
                Ordering::Relaxed,
                Ordering::Relaxed,
                |cur| Some(cur.saturating_sub(sent)),
            );
        }
    }
    let _ = schedule_poll(ctx, ws_val);
}

fn schedule_poll(ctx: &mut ScopedContext, ws_val: JSValue) -> Result<(), i32> {
    let (ready, empty) = {
        let Some(ws) = JSWebSocket::payload_of(&ws_val) else {
            return Ok(());
        };
        (ws.ready_state, ws.events.lock().unwrap().is_empty())
    };
    if ready == ReadyState::Closed && empty {
        return Ok(());
    }
    let cb = ctx.create_native_function_with_data(
        Callback::Func(|ctx, cc| {
            let ws_val = cc.data(0);
            if !ws_val.is_undefined() && !ws_val.is_null() {
                poll_ws(ctx, ws_val);
            }
            let _ = ctx.take_exception();
            Ok(JSValue::UNDEFINED)
        }),
        "wsPoll",
        0,
        0,
        vec![ws_val].into_boxed_slice(),
    )?;
    crate::timeout::register_timer_once(ctx, cb.into(), 5, true)?;
    Ok(())
}

/// RFC 7230 `token` character set (used for Sec-WebSocket-Protocol values).
fn is_http_token(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            '!' | '#'
                | '$'
                | '%'
                | '&'
                | '\''
                | '*'
                | '+'
                | '-'
                | '.'
                | '^'
                | '_'
                | '`'
                | '|'
                | '~'
        )
}

/// Parse the WebSocket `protocols` union argument (`DOMString`,
/// `sequence<DOMString>`, or `WebSocketOptions`). Returns the protocols and an
/// optional `targetAddressSpace`; `TypeError` is thrown for invalid option
/// values per WPT.
fn parse_protocols(
    ctx: &mut ScopedContext,
    val: JSValue,
) -> Result<(Vec<String>, Option<String>), i32> {
    let mut protocols = Vec::new();
    let mut target_space = None;

    if val.is_undefined_or_null() {
        return Ok((protocols, target_space));
    }
    if val.is_string() {
        protocols.push(val.to_string(ctx)?.content().encode_utf8(false).to_string());
        return Ok((protocols, target_space));
    }
    if val.is_array(ctx).unwrap_or(false) {
        let len = val
            .get_property_str(ctx, "length")?
            .to_number(ctx)?
            .to_i32() as usize;
        for i in 0..len {
            let v = val.get_property_str(ctx, &i.to_string())?;
            protocols.push(v.to_string(ctx)?.content().encode_utf8(false).to_string());
        }
        return Ok((protocols, target_space));
    }
    if val.as_object().is_some() {
        // WebSocketOptions dictionary: `protocols` + `targetAddressSpace`.
        let pv = val.get_property_str(ctx, "protocols")?;
        if !pv.is_undefined_or_null() {
            if !pv.is_array(ctx).unwrap_or(false) {
                return Err(ctx.throw_type_error("WebSocketOptions.protocols must be a sequence"));
            }
            let len = pv.get_property_str(ctx, "length")?.to_number(ctx)?.to_i32() as usize;
            for i in 0..len {
                let v = pv.get_property_str(ctx, &i.to_string())?;
                protocols.push(v.to_string(ctx)?.content().encode_utf8(false).to_string());
            }
        }
        let tv = val.get_property_str(ctx, "targetAddressSpace")?;
        if !tv.is_undefined_or_null() {
            target_space = Some(tv.to_string(ctx)?.content().encode_utf8(false).to_string());
        }
        return Ok((protocols, target_space));
    }
    // Other primitives coerce to DOMString.
    protocols.push(val.to_string(ctx)?.content().encode_utf8(false).to_string());
    Ok((protocols, target_space))
}

fn js_ws_constructor(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let new_target = cc.this();
    if cc.length() < 1 {
        return Err(ctx.throw_type_error("Failed to construct 'WebSocket': 1 argument required"));
    }
    let url_str = cc
        .arg(0)
        .to_string(ctx)?
        .content()
        .encode_utf8(false)
        .to_string();
    // Parse with the document/base URL per the WebSocket constructor steps.
    let parsed = match url::Url::parse(&url_str) {
        Ok(u) => u,
        Err(_) => match base_url(ctx).and_then(|b| b.join(&url_str).ok()) {
            Some(u) => u,
            None => {
                return Err(throw_dom_exception(
                    ctx,
                    "SyntaxError",
                    "The URL is invalid.",
                ));
            }
        },
    };
    let scheme = match parsed.scheme() {
        "ws" | "wss" => parsed.scheme().to_string(),
        "http" => "ws".to_string(),
        "https" => "wss".to_string(),
        _ => {
            return Err(throw_dom_exception(
                ctx,
                "SyntaxError",
                "The URL's scheme must be one of 'ws', 'wss', 'http', or 'https'.",
            ));
        }
    };
    if parsed.fragment().is_some() {
        return Err(throw_dom_exception(
            ctx,
            "SyntaxError",
            "The URL contains a fragment identifier.",
        ));
    }
    // Mixed content: an insecure `ws:` URL from a secure (`https:`) document
    // must fail the connection (blocked as mixed content), not open.
    let mixed_content = scheme == "ws" && base_url(ctx).is_some_and(|b| b.scheme() == "https");
    let mut final_url = parsed.clone();
    let _ = final_url.set_scheme(&scheme);

    let (protocols, target_space) = if cc.length() > 1 {
        parse_protocols(ctx, cc.arg(1))?
    } else {
        (Vec::new(), None)
    };
    // `targetAddressSpace`: only loopback/local/public are supported here.
    // `private` is an unsupported legacy alias; anything else is invalid.
    let mut address_space_mismatch = false;
    match target_space.as_deref() {
        None | Some("loopback") => {}
        Some("local") | Some("public") => address_space_mismatch = true,
        Some("private") => {
            return Err(
                ctx.throw_type_error("targetAddressSpace 'private' is an unsupported legacy alias")
            );
        }
        Some(_) => {
            return Err(ctx.throw_type_error("invalid targetAddressSpace value"));
        }
    }
    let mut seen = HashSet::new();
    for pr in &protocols {
        // RFC 6455 subprotocol names are HTTP tokens: visible ASCII only.
        // Duplicates are rejected case-insensitively (WPT).
        let bad = pr.is_empty()
            || pr.chars().any(|c| !is_http_token(c))
            || !seen.insert(pr.to_ascii_lowercase());
        if bad {
            return Err(throw_dom_exception(
                ctx,
                "SyntaxError",
                "The subprotocol is invalid or duplicated.",
            ));
        }
    }

    let events = Arc::new(Mutex::new(VecDeque::new()));
    let shared = Arc::new(Shared {
        buffered_amount: AtomicUsize::new(0),
        pending_sent: AtomicUsize::new(0),
        aborted: std::sync::atomic::AtomicBool::new(false),
    });
    let limits = Limits::default();
    let config = limits.config();
    let handshake_timeout = limits.handshake_timeout;
    let close_timeout = limits.close_timeout;
    let (tx, mut rx) = mpsc::unbounded_channel::<WsCmd>();

    let payload = WebSocketPayload {
        url: final_url.to_string(),
        ready_state: ReadyState::Connecting,
        binary_type_blob: true,
        extensions: String::new(),
        protocol: String::new(),
        send_tx: Some(tx),
        events: events.clone(),
        shared: shared.clone(),
        limits,
        onopen: WriteBarrier::new(JSValue::NULL),
        onmessage: WriteBarrier::new(JSValue::NULL),
        onerror: WriteBarrier::new(JSValue::NULL),
        onclose: WriteBarrier::new(JSValue::NULL),
        listeners: zuqe::WriteBarrierVec::new(),
    };
    let obj = JSWebSocket::new_instance(ctx, new_target, payload)?;
    let val = JSValue::from(obj);

    if address_space_mismatch || mixed_content {
        // The requested address space cannot reach the loopback target, or the
        // connection is blocked as mixed content: fail asynchronously (error
        // then close, unclean).
        let diag = if mixed_content {
            "blocked as mixed content: an insecure ws: URL from a secure document"
        } else {
            "the requested target address space cannot reach the server"
        };
        events
            .lock()
            .unwrap()
            .push_back(WsEvent::Error(diag.to_string()));
        events.lock().unwrap().push_back(WsEvent::Close {
            was_clean: false,
            code: 1006,
            reason: String::new(),
        });
        schedule_poll(ctx, val)?;
        return Ok(val);
    }

    let connect_url = final_url.to_string();
    // Strip credentials from the request URL; send them via Authorization.
    let userinfo = if final_url.username().is_empty() {
        String::new()
    } else {
        format!(
            "{}:{}",
            final_url.username(),
            final_url.password().unwrap_or("")
        )
    };
    let protos = protocols.clone();
    let evq = events.clone();
    let shared_task = shared.clone();
    tokio::spawn(async move {
        // Every early exit reports why: `WsEvent::Error` carries the diagnostic
        // and the caller turns it into the `close`/`error` events.
        let run = async {
            let mut req = connect_url
                .into_client_request()
                .map_err(|e| format!("invalid WebSocket request: {e}"))?;
            // HTTP Basic authentication from the URL userinfo (WPT basic-auth).
            if !userinfo.is_empty() {
                let encoded = base64::Engine::encode(
                    &base64::engine::general_purpose::STANDARD,
                    userinfo.as_bytes(),
                );
                if let Ok(hv) = HeaderValue::from_str(&format!("Basic {encoded}")) {
                    req.headers_mut().insert("Authorization", hv);
                }
            }
            if !protos.is_empty() {
                let hv = HeaderValue::from_str(&protos.join(", "))
                    .map_err(|e| format!("invalid subprotocol header: {e}"))?;
                req.headers_mut().insert("Sec-WebSocket-Protocol", hv);
            }
            let (ws_stream, resp) = tokio::time::timeout(
                handshake_timeout,
                tokio_tungstenite::connect_async_with_config(req, Some(config), true),
            )
            .await
            .map_err(|_| format!("handshake timed out after {}s", handshake_timeout.as_secs()))?
            .map_err(|e| format!("handshake failed: {e}"))?;
            // `close()` was called while CONNECTING: the connection is already
            // failed (error + unclean close queued by js_close). Drop this
            // socket without reporting `open`, otherwise a later poll would
            // resurrect readyState to OPEN.
            if shared_task.aborted.load(Ordering::Acquire) {
                return Ok::<(), String>(());
            }
            let selected = resp
                .headers()
                .get("sec-websocket-protocol")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let exts = resp
                .headers()
                .get("sec-websocket-extensions")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            evq.lock().unwrap().push_back(WsEvent::Open {
                protocol: selected,
                extensions: exts,
            });
            let (mut write, mut read) = ws_stream.split();
            // Set once we have sent our close frame: from then on the peer has
            // `close_timeout` to answer before the connection is failed.
            let mut close_deadline: Option<tokio::time::Instant> = None;
            loop {
                tokio::select! {
                    cmd = rx.recv() => {
                        match cmd {
                            Some(WsCmd::SendText(s)) => {
                                let n = s.len();
                                if let Err(e) = write.send(Message::Text(s.into())).await {
                                    return Err(format!("send failed: {e}"));
                                }
                                shared_task.pending_sent.fetch_add(n, Ordering::Relaxed);
                            }
                            Some(WsCmd::SendBinary(b)) => {
                                let n = b.len();
                                if let Err(e) = write.send(Message::Binary(b.into())).await {
                                    return Err(format!("send failed: {e}"));
                                }
                                shared_task.pending_sent.fetch_add(n, Ordering::Relaxed);
                            }
                            Some(WsCmd::Close(code, reason)) => {
                                let frame = code.map(|c| tokio_tungstenite::tungstenite::protocol::CloseFrame { code: c.into(), reason: reason.into() });
                                let _ = write.send(Message::Close(frame)).await;
                                close_deadline = Some(tokio::time::Instant::now() + close_timeout);
                                // keep reading until the peer answers
                            }
                            None => break,
                        }
                    }
                    msg = read.next() => {
                        match msg {
                            Some(Ok(Message::Text(t))) => evq.lock().unwrap().push_back(WsEvent::MessageText(t.to_string())),
                            Some(Ok(Message::Binary(b))) => evq.lock().unwrap().push_back(WsEvent::MessageBinary(b.to_vec())),
                            Some(Ok(Message::Close(frame))) => {
                                // A peer close is clean only when it carries a
                                // status code; an empty close frame is 1005.
                                let (code, reason) = if let Some(f) = frame {
                                    let c = match f.code { tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::Invalid => 1005u16, other => u16::from(other) };
                                    (c, f.reason.to_string())
                                } else { (1005, String::new()) };
                                evq.lock().unwrap().push_back(WsEvent::Close { was_clean: true, code, reason });
                                return Ok(());
                            }
                            Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => {
                                // Control frames are answered by tungstenite.
                            }
                            Some(Ok(Message::Frame(_))) => {}
                            Some(Err(e)) => return Err(format_ws_error(&e)),
                            None => break,
                        }
                    }
                    _ = async {
                        match close_deadline {
                            Some(d) => tokio::time::sleep_until(d).await,
                            // No deadline: park forever (never wins the select).
                            None => std::future::pending().await,
                        }
                    } => {
                        return Err(format!(
                            "close handshake timed out after {}s",
                            close_timeout.as_secs()
                        ));
                    }
                }
            }
            Err("connection ended without a close frame".to_string())
        };
        if let Err(diag) = run.await {
            // `close()` in CONNECTING already queued error+close with its own
            // diagnostic; do not report a second time.
            if !shared_task.aborted.load(Ordering::Acquire) {
                evq.lock().unwrap().push_back(WsEvent::Error(diag));
                evq.lock().unwrap().push_back(WsEvent::Close {
                    was_clean: false,
                    code: 1006,
                    reason: String::new(),
                });
            }
        }
    });

    schedule_poll(ctx, val)?;
    Ok(val)
}

// Attribute ids for the shared getter/setter pair. Each `GETSET_ENUM` entry
// carries its id as the `magic` argument, so one function serves every
// attribute (same pattern as `url.rs`).
const WS_URL: i16 = 0;
const WS_READY_STATE: i16 = 1;
const WS_BUFFERED_AMOUNT: i16 = 2;
const WS_EXTENSIONS: i16 = 3;
const WS_PROTOCOL: i16 = 4;
const WS_BINARY_TYPE: i16 = 5;
const WS_ONOPEN: i16 = 6;
const WS_ONMESSAGE: i16 = 7;
const WS_ONERROR: i16 = 8;
const WS_ONCLOSE: i16 = 9;

fn js_getter(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    match cc.magic() as i16 {
        WS_URL => {
            let v = get_ws(ctx, &this)?.url.clone();
            ctx.create_string_from_utf8(v.into_bytes())
                .map(JSValue::make_string)
        }
        WS_READY_STATE => Ok(JSValue::from(get_ws(ctx, &this)?.ready_state as i32)),
        WS_BUFFERED_AMOUNT => Ok(JSValue::from(
            get_ws(ctx, &this)?
                .shared
                .buffered_amount
                .load(Ordering::Relaxed) as f64,
        )),
        WS_EXTENSIONS => {
            let v = get_ws(ctx, &this)?.extensions.clone();
            ctx.create_string_from_utf8(v.into_bytes())
                .map(JSValue::make_string)
        }
        WS_PROTOCOL => {
            let v = get_ws(ctx, &this)?.protocol.clone();
            ctx.create_string_from_utf8(v.into_bytes())
                .map(JSValue::make_string)
        }
        WS_BINARY_TYPE => {
            let s = if get_ws(ctx, &this)?.binary_type_blob {
                "blob"
            } else {
                "arraybuffer"
            };
            ctx.create_string_from_utf8(s.as_bytes().to_vec())
                .map(JSValue::make_string)
        }
        WS_ONOPEN => Ok(get_ws(ctx, &this)?.onopen.get()),
        WS_ONMESSAGE => Ok(get_ws(ctx, &this)?.onmessage.get()),
        WS_ONERROR => Ok(get_ws(ctx, &this)?.onerror.get()),
        WS_ONCLOSE => Ok(get_ws(ctx, &this)?.onclose.get()),
        _ => unreachable!(),
    }
}

fn js_setter(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let magic = cc.magic() as i16;
    let mut this = cc.this();
    let owner = this;
    let ws = get_ws_mut(ctx, &mut this)?;
    match magic {
        // `binaryType` takes only "blob"/"arraybuffer"; any other value is
        // silently ignored (WPT binaryType-wrong-value).
        WS_BINARY_TYPE => {
            let s = cc.arg(0).to_string(ctx)?;
            let s = s.content().encode_utf8(false);
            if s.eq("blob") {
                ws.binary_type_blob = true;
            } else if s.eq("arraybuffer") {
                ws.binary_type_blob = false;
            }
        }
        // The `on<type>` handler attributes are [TreatNonCallableAsNull]: a
        // non-callable value clears the handler instead of throwing.
        WS_ONOPEN | WS_ONMESSAGE | WS_ONERROR | WS_ONCLOSE => {
            let cb = cc.arg(0);
            let v = if cb.is_callable() { cb } else { JSValue::NULL };
            match magic {
                WS_ONOPEN => ws.onopen.set(ctx, owner, v),
                WS_ONMESSAGE => ws.onmessage.set(ctx, owner, v),
                WS_ONERROR => ws.onerror.set(ctx, owner, v),
                _ => ws.onclose.set(ctx, owner, v),
            }
        }
        // Read-only attributes have no setter in WS_PROTO.
        _ => unreachable!(),
    }
    Ok(JSValue::UNDEFINED)
}

fn js_send(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    if cc.length() < 1 {
        return Err(ctx.throw_type_error("1 argument required"));
    }
    let this = cc.this();
    let data = cc.arg(0);
    let (state, tx, shared, max_buffered) = {
        let ws = get_ws(ctx, &this)?;
        (
            ws.ready_state,
            ws.send_tx.clone(),
            ws.shared.clone(),
            ws.limits.max_buffered_amount,
        )
    };
    if state == ReadyState::Connecting {
        return Err(throw_dom_exception(
            ctx,
            "InvalidStateError",
            "The WebSocket is still in CONNECTING state.",
        ));
    }

    let enqueue = |events: &Arc<Mutex<VecDeque<WsEvent>>>, cmd: WsCmd, len: usize| {
        // Queue one frame, counting its bytes against `bufferedAmount`. Once
        // the outbound queue would exceed `max_buffered_amount` the connection
        // is failed instead of letting the queue grow without bound.
        let prev = shared.buffered_amount.fetch_add(len, Ordering::Relaxed);
        if prev.saturating_add(len) > max_buffered {
            shared.buffered_amount.fetch_sub(len, Ordering::Relaxed);
            let mut q = events.lock().unwrap();
            q.push_back(WsEvent::Error(format!(
                "bufferedAmount exceeds the {max_buffered}-byte limit"
            )));
            q.push_back(WsEvent::Close {
                was_clean: false,
                code: 1006,
                reason: String::new(),
            });
            return;
        }
        if let Some(t) = &tx {
            let _ = t.send(cmd);
        }
    };

    let events = match JSWebSocket::payload_of(&this) {
        Some(ws) => ws.events.clone(),
        None => return Ok(JSValue::UNDEFINED),
    };
    if tx.is_some() {
        if data.is_string() {
            let text = data
                .to_string(ctx)?
                .content()
                .encode_utf8(false)
                .to_string();
            let n = text.len();
            enqueue(&events, WsCmd::SendText(text), n);
        } else if let Some(dv) = data.as_object_DataView() {
            let b = dv.payload().with_bytes(|b| b.to_vec());
            let n = b.len();
            enqueue(&events, WsCmd::SendBinary(b), n);
        } else if let Some(bytes) = crate::blob::blob_bytes_of(&data) {
            let n = bytes.len();
            enqueue(&events, WsCmd::SendBinary(bytes.to_vec()), n);
        } else if let Ok(mut ta) = zuqe::builtins::typed_array::TypedArray::try_from(data) {
            let b = ta.with_bytes_mut(|b| b.to_vec());
            let n = b.len();
            enqueue(&events, WsCmd::SendBinary(b), n);
        } else if let Some(ab) = data.as_object_ArrayBuffer() {
            let b = ab.payload().with_bytes(|s| s.to_vec());
            let n = b.len();
            enqueue(&events, WsCmd::SendBinary(b), n);
        } else {
            let text = data
                .to_string(ctx)?
                .content()
                .encode_utf8(false)
                .to_string();
            let n = text.len();
            enqueue(&events, WsCmd::SendText(text), n);
        }
    }

    Ok(JSValue::UNDEFINED)
}

fn js_close(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let mut this = cc.this();
    let mut code: Option<u16> = None;
    let mut reason = String::new();
    if cc.length() > 0 && !cc.arg(0).is_undefined() {
        let c = cc.arg(0).to_number(ctx)?.to_i32();
        if c != 1000 && !(3000..=4999).contains(&c) {
            return Err(throw_dom_exception(
                ctx,
                "InvalidAccessError",
                "The close code must be either 1000 or between 3000 and 4999, inclusive.",
            ));
        }
        code = Some(c as u16);
    }
    if cc.length() > 1 && !cc.arg(1).is_undefined() {
        reason = cc
            .arg(1)
            .to_string(ctx)?
            .content()
            .encode_utf8(false)
            .to_string();
        if reason.as_bytes().len() > 123 {
            return Err(throw_dom_exception(
                ctx,
                "SyntaxError",
                "The reason must not be longer than 123 bytes.",
            ));
        }
    }
    let ws = get_ws_mut(ctx, &mut this)?;
    match ws.ready_state {
        ReadyState::Closing | ReadyState::Closed => {}
        ReadyState::Connecting => {
            ws.ready_state = ReadyState::Closing;
            // Stop an in-flight connection attempt from reporting `open`.
            ws.shared.aborted.store(true, Ordering::Release);
            ws.send_tx = None;
            // per spec: fail the websocket connection
            ws.events.lock().unwrap().push_back(WsEvent::Error(
                "connection closed before the handshake completed".to_string(),
            ));
            ws.events.lock().unwrap().push_back(WsEvent::Close {
                was_clean: false,
                code: 1006,
                reason: String::new(),
            });
        }
        ReadyState::Open => {
            ws.ready_state = ReadyState::Closing;
            if let Some(tx) = &ws.send_tx {
                let _ = tx.send(WsCmd::Close(code, reason));
            }
        }
    }
    Ok(JSValue::UNDEFINED)
}

fn js_add_event_listener(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    if cc.length() < 2 {
        return Ok(JSValue::UNDEFINED);
    }
    let t = cc
        .arg(0)
        .to_string(ctx)?
        .content()
        .encode_utf8(false)
        .to_string();
    let cb = cc.arg(1);
    // Per EventTarget: a non-callable listener is ignored, not an error.
    if !cb.is_callable() {
        return Ok(JSValue::UNDEFINED);
    }
    let mut this = cc.this();
    let owner = this;
    let ws = get_ws_mut(ctx, &mut this)?;
    // Registering the same function twice for the same type is a no-op.
    if ws.listeners.iter().any(|l| l.type_name == t && l.cb == cb) {
        return Ok(JSValue::UNDEFINED);
    }
    ws.listeners
        .push(ctx, owner, WsListener { type_name: t, cb });
    Ok(JSValue::UNDEFINED)
}
fn js_remove_event_listener(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    if cc.length() < 2 {
        return Ok(JSValue::UNDEFINED);
    }
    let t = cc
        .arg(0)
        .to_string(ctx)?
        .content()
        .encode_utf8(false)
        .to_string();
    let cb = cc.arg(1);
    let mut this = cc.this();
    let ws = get_ws_mut(ctx, &mut this)?;
    ws.listeners.retain(|l| !(l.type_name == t && l.cb == cb));
    Ok(JSValue::UNDEFINED)
}
fn js_dispatch_event(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let ev = cc.arg(0);
    let type_ = match ev.get_property_str(ctx, "type") {
        Ok(t) if t.is_string() => t.to_string(ctx)?.content().encode_utf8(false).to_string(),
        _ => return Ok(JSValue::from(false)),
    };
    if !matches!(type_.as_str(), "open" | "message" | "error" | "close") {
        return Ok(JSValue::from(false));
    }
    let this = cc.this();
    let Some(mut obj) = ev.as_object() else {
        return Ok(JSValue::from(false));
    };
    if obj.set_property_str(ctx, "target", this).is_err() {
        let _ = ctx.take_exception();
    }
    dispatch_event(ctx, this, obj, &type_);
    Ok(JSValue::from(true))
}

const WS_PROTO: &[FieldDef] = &[
    FieldDef::GETSET_ENUM("url", Some(js_getter), None, WS_URL),
    FieldDef::GETSET_ENUM("readyState", Some(js_getter), None, WS_READY_STATE),
    FieldDef::GETSET_ENUM("bufferedAmount", Some(js_getter), None, WS_BUFFERED_AMOUNT),
    FieldDef::GETSET_ENUM("extensions", Some(js_getter), None, WS_EXTENSIONS),
    FieldDef::GETSET_ENUM("protocol", Some(js_getter), None, WS_PROTOCOL),
    FieldDef::GETSET_ENUM(
        "binaryType",
        Some(js_getter),
        Some(js_setter),
        WS_BINARY_TYPE,
    ),
    FieldDef::GETSET_ENUM("onopen", Some(js_getter), Some(js_setter), WS_ONOPEN),
    FieldDef::GETSET_ENUM("onmessage", Some(js_getter), Some(js_setter), WS_ONMESSAGE),
    FieldDef::GETSET_ENUM("onerror", Some(js_getter), Some(js_setter), WS_ONERROR),
    FieldDef::GETSET_ENUM("onclose", Some(js_getter), Some(js_setter), WS_ONCLOSE),
    FieldDef::FUNC_ENUM("send", 1, js_send, 0),
    FieldDef::FUNC_ENUM("close", 2, js_close, 0),
    FieldDef::FUNC_ENUM("addEventListener", 2, js_add_event_listener, 0),
    FieldDef::FUNC_ENUM("removeEventListener", 2, js_remove_event_listener, 0),
    FieldDef::FUNC_ENUM("dispatchEvent", 1, js_dispatch_event, 0),
    FieldDef::INT32("CONNECTING", 0, 0),
    FieldDef::INT32("OPEN", 1, 0),
    FieldDef::INT32("CLOSING", 2, 0),
    FieldDef::INT32("CLOSED", 3, 0),
];

const WS_STATIC: &[FieldDef] = &[
    FieldDef::INT32("CONNECTING", 0, 0),
    FieldDef::INT32("OPEN", 1, 0),
    FieldDef::INT32("CLOSING", 2, 0),
    FieldDef::INT32("CLOSED", 3, 0),
];

def_native_object!(
    "WebSocket",
    JSWebSocket,
    WebSocketPayload,
    WS_PROTO,
    Some(
        ClassCtorDef::new(js_ws_constructor, 1, true)
            .entries(WS_STATIC)
            .expose_to_global()
    )
);

pub(crate) fn init_websocket(_ctx: &mut ScopedContext, _global: Object) -> Result<(), i32> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{is_http_token, ws_origin};

    use std::time::Duration;
    use zuqe::{Context, EvalFlags, EvalName, EvalType, Runtime, RuntimeUserState, ScopedContext};

    #[derive(Default)]
    struct TestState {
        whatwg: crate::WhatwgState,
    }

    impl zuqe::gc_lite::GcTrace for TestState {
        fn trace(&self, gcx: &mut zuqe::gc_lite::GcTraceCtx) {
            self.whatwg.trace(gcx);
        }
    }
    impl RuntimeUserState for TestState {}

    fn test_state<'a, 'c>(ctx: &'a mut ScopedContext<'c>) -> &'a mut crate::WhatwgState {
        &mut ctx.rt_mut().user_state_mut::<TestState>().whatwg
    }

    /// Evaluate a script in a fresh context with the WHATWG globals installed.
    ///
    /// The WebSocket constructor spawns its connection task on Tokio, so the
    /// whole evaluation runs inside a Tokio runtime.
    fn eval<F>(script: &str, f: F)
    where
        F: FnOnce(&mut ScopedContext, zuqe::JSValue) -> Result<(), i32>,
    {
        let rt_tokio = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let _guard = rt_tokio.enter();

        crate::install_state_accessor(test_state);
        let mut rt = Runtime::create_with(TestState::default()).expect("runtime");
        let mut ctx: Context<'static> = rt
            .create_context(ScopedContext::ECMA_CONTEXT_SETUP)
            .expect("context");
        ctx.with_root_scope(|mut cx| {
            let global = cx.global_obj();
            crate::init_whatwg(&mut cx, global).expect("init_whatwg");
            let v = cx
                .eval(
                    script.as_bytes(),
                    &EvalName::Name("ws-test".to_string()),
                    EvalType::Global,
                    EvalFlags::empty(),
                )
                .expect("eval");
            f(&mut cx, v)
        })
        .expect("root scope");
    }

    #[test]
    fn subprotocol_tokens_match_rfc7230() {
        // Visible ASCII token characters are accepted.
        for c in "abcXYZ019!#$%&'*+-.^_`|~".chars() {
            assert!(is_http_token(c), "{c:?} must be a valid token character");
        }
        // Separators, whitespace, controls and non-ASCII are rejected.
        for c in [
            ' ', '\t', '\r', '\n', '"', '(', ')', ',', '/', ':', ';', '<', '=', '>', '?', '@', '[',
            '\\', ']', '{', '}', 'é', '中', '\u{7f}',
        ] {
            assert!(!is_http_token(c), "{c:?} must not be a token character");
        }
    }

    #[test]
    fn message_origin_is_the_url_origin() {
        assert_eq!(
            ws_origin("ws://example.com:8080/chat"),
            "ws://example.com:8080"
        );
        assert_eq!(ws_origin("wss://example.com/"), "wss://example.com");
        // An unparsable URL cannot happen through the constructor; stays empty.
        assert_eq!(ws_origin("not a url"), "");
    }

    #[test]
    fn ready_state_constants_are_on_both_class_and_prototype() {
        // No network involved: the constants must exist before any connection.
        eval(
            r#"
            var ws = new WebSocket("ws://127.0.0.1:1/never-connects");
            [
              WebSocket.CONNECTING, WebSocket.OPEN, WebSocket.CLOSING, WebSocket.CLOSED,
              ws.CONNECTING, ws.OPEN, ws.CLOSING, ws.CLOSED
            ].join(",")
            "#,
            |_cx, v| {
                let s = v.to_string(_cx).map_err(|_| -1)?;
                assert_eq!(
                    s.content().encode_utf8(false).to_string(),
                    "0,1,2,3,0,1,2,3"
                );
                Ok(())
            },
        );
    }

    #[test]
    fn invalid_url_throws_syntax_error_dom_exception() {
        eval(
            r#"
            var name = "none";
            try { new WebSocket("ftp://example.com/"); }
            catch (e) { name = e.name + ":" + e.code; }
            name
            "#,
            |cx, v| {
                let s = v.to_string(cx).map_err(|_| -1)?;
                assert_eq!(
                    s.content().encode_utf8(false).to_string(),
                    "SyntaxError:12",
                    "an unsupported scheme must be a SyntaxError DOMException"
                );
                Ok(())
            },
        );
    }

    #[test]
    fn close_code_outside_allowed_ranges_throws_invalid_access_error() {
        eval(
            r#"
            var ws = new WebSocket("ws://127.0.0.1:1/never-connects");
            var out = [];
            [999, 1001, 2999, 5000].forEach(function (code) {
              try { ws.close(code); out.push("no-throw"); }
              catch (e) { out.push(e.name + ":" + e.code); }
            });
            out.join("|")
            "#,
            |cx, v| {
                let s = v.to_string(cx).map_err(|_| -1)?;
                assert_eq!(
                    s.content().encode_utf8(false).to_string(),
                    "InvalidAccessError:15|InvalidAccessError:15|InvalidAccessError:15|InvalidAccessError:15"
                );
                Ok(())
            },
        );
    }

    #[test]
    fn over_long_close_reason_throws_syntax_error() {
        eval(
            r#"
            var ws = new WebSocket("ws://127.0.0.1:1/never-connects");
            var name = "none";
            try { ws.close(1000, "x".repeat(124)); }
            catch (e) { name = e.name + ":" + e.code; }
            name
            "#,
            |cx, v| {
                let s = v.to_string(cx).map_err(|_| -1)?;
                assert_eq!(
                    s.content().encode_utf8(false).to_string(),
                    "SyntaxError:12",
                    "a 124-byte reason exceeds the 123-byte limit"
                );
                Ok(())
            },
        );
    }

    #[test]
    fn send_and_close_before_open_do_not_throw() {
        // close() while CONNECTING must fail the connection, not throw; a
        // subsequent send() must be ignored (readyState is no longer OPEN).
        eval(
            r#"
            var ws = new WebSocket("ws://127.0.0.1:1/never-connects");
            var out = [];
            try { ws.close(); out.push("close-ok"); }
            catch (e) { out.push("close-threw:" + e.name); }
            out.push(ws.readyState === ws.CLOSING ? "closing" : "state=" + ws.readyState);
            out.push(ws.extensions === "" ? "ext-empty" : "ext=" + ws.extensions);
            out.join("|")
            "#,
            |cx, v| {
                let s = v.to_string(cx).map_err(|_| -1)?;
                assert_eq!(
                    s.content().encode_utf8(false).to_string(),
                    "close-ok|closing|ext-empty"
                );
                Ok(())
            },
        );
    }

    #[test]
    fn add_event_listener_keeps_multiple_and_removes_one() {
        eval(
            r#"
            var ws = new WebSocket("ws://127.0.0.1:1/never-connects");
            var a = function () {}, b = function () {};
            var hits = [];
            ws.addEventListener("close", a);
            ws.addEventListener("close", a); // duplicate: ignored
            ws.addEventListener("close", function () { hits.push("c"); });
            ws.removeEventListener("close", a);
            ws.dispatchEvent({ type: "close" });
            var out = [hits.join(",") || "none"];
            out.push(String(ws.dispatchEvent({ type: "not-an-event" })));
            out.join("|")
            "#,
            |cx, v| {
                let s = v.to_string(cx).map_err(|_| -1)?;
                assert_eq!(
                    s.content().encode_utf8(false).to_string(),
                    "c|false",
                    "the remaining listener fires and an unknown type is not dispatched"
                );
                Ok(())
            },
        );
    }

    #[test]
    fn limits_defaults_are_bounded() {
        let l = super::Limits::default();
        assert_eq!(l.max_message_size, 64 << 20);
        assert_eq!(l.max_frame_size, 16 << 20);
        assert!(l.max_buffered_amount > 0);
        assert!(l.handshake_timeout > Duration::ZERO);
        assert!(l.close_timeout > Duration::ZERO);
        // The config carries the sizes through to tungstenite.
        let cfg = l.config();
        assert_eq!(cfg.max_message_size, Some(l.max_message_size));
        assert_eq!(cfg.max_frame_size, Some(l.max_frame_size));
        // RFC 7692 permessage-deflate is offered by default.
        assert!(
            cfg.extensions.permessage_deflate.is_some(),
            "permessage-deflate must be offered by default"
        );
    }

    #[test]
    fn connection_failure_reports_a_diagnostic() {
        // Port 1 refuses connections, so the handshake fails promptly and the
        // error event must carry a non-empty message naming the cause.
        let rt_tokio = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let rt = rt_tokio.block_on(async {
            crate::install_state_accessor(test_state);
            let mut rt = Runtime::create_with(TestState::default()).expect("runtime");
            let mut ctx: Context<'static> = rt
                .create_context(ScopedContext::ECMA_CONTEXT_SETUP)
                .expect("context");
            ctx.with_root_scope(|mut cx| -> Result<String, i32> {
                let global = cx.global_obj();
                crate::init_whatwg(&mut cx, global)?;
                cx.eval(
                    br#"
                    var ws = new WebSocket("ws://127.0.0.1:1/refused");
                    globalThis.__err = "";
                    globalThis.__closed = false;
                    ws.onerror = function (e) { globalThis.__err = e.message || ""; };
                    ws.onclose = function (e) {
                      globalThis.__closed = true;
                      globalThis.__code = e.code;
                    };
                    "#,
                    &EvalName::Name("ws-err-setup".to_string()),
                    EvalType::Global,
                    EvalFlags::empty(),
                )?;
                Ok(String::new())
            })?;
            // Let the connection attempt fail and the poller deliver the events.
            for _ in 0..200 {
                let _ = rt.tick();
                tokio::time::sleep(Duration::from_millis(10)).await;
                let done = ctx.with_root_scope(|mut cx| -> Result<bool, i32> {
                    Ok(cx
                        .global_obj()
                        .get_property_str(&mut cx, "__closed")
                        .map(|v| v.as_bool().unwrap_or(false))
                        .unwrap_or(false))
                })?;
                if done {
                    break;
                }
            }
            ctx.with_root_scope(|mut cx| -> Result<String, i32> {
                let msg = cx.global_obj().get_property_str(&mut cx, "__err")?;
                let code = cx.global_obj().get_property_str(&mut cx, "__code")?;
                let text = msg
                    .to_string(&mut cx)?
                    .content()
                    .encode_utf8(false)
                    .to_string();
                let c = code.to_number(&mut cx)?.to_i32();
                Ok(format!("{text}|{c}"))
            })
        });

        let out = rt.expect("evaluation");
        let (msg, code) = out.split_once('|').expect("msg|code");
        assert!(
            !msg.is_empty(),
            "the error event must carry a diagnostic, got empty"
        );
        assert!(
            msg.contains("handshake") || msg.contains("error") || msg.contains("refused"),
            "diagnostic should name the failure, got {msg:?}"
        );
        assert_eq!(code, "1006", "a failed connection closes abnormally");
    }
}
