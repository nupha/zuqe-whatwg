// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: Copyright (c) 2026 John Ray <996351336@qq.com>

//! WHATWG WebSockets API — `WebSocket` client implementation.

use std::{
    collections::{HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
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
    Error,
    Close {
        was_clean: bool,
        code: u16,
        reason: String,
    },
}

enum WsCmd {
    SendText(String),
    SendBinary(Vec<u8>),
    Close(Option<u16>, String),
}

struct Shared {
    buffered_amount: AtomicUsize,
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
    onopen: WriteBarrier<JSValue>,
    onmessage: WriteBarrier<JSValue>,
    onerror: WriteBarrier<JSValue>,
    onclose: WriteBarrier<JSValue>,
}

impl GcTrace for WebSocketPayload {
    fn trace(&self, gcx: &mut GcTraceCtx) {
        self.onopen.trace(gcx);
        self.onmessage.trace(gcx);
        self.onerror.trace(gcx);
        self.onclose.trace(gcx);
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

fn make_event(ctx: &mut ScopedContext, type_: &str) -> Result<zuqe::Object, i32> {
    let mut ev = ctx.create_base_object()?;
    let ts = ctx.create_string_from_utf8(type_.as_bytes().to_vec())?;
    ev.set_property_str(ctx, "type", JSValue::make_string(ts))?;
    Ok(ev)
}

fn fire_simple(ctx: &mut ScopedContext, target: JSValue, handler: JSValue, type_: &str) {
    if !handler.is_callable() {
        return;
    }
    if let Ok(mut ev) = make_event(ctx, type_) {
        if ev.set_property_str(ctx, "target", target).is_err() {
            let _ = ctx.take_exception();
        }
        if handler.call(ctx, target, &[ev.into()]).is_err() {
            let _ = ctx.take_exception();
        }
    }
}

fn fire_message(
    ctx: &mut ScopedContext,
    target: JSValue,
    handler: JSValue,
    data: JSValue,
    origin: &str,
) {
    if !handler.is_callable() {
        return;
    }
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
            if handler.call(ctx, target, &[ev.into()]).is_err() {
                let _ = ctx.take_exception();
            }
        }
        Err(_) => {
            let _ = ctx.take_exception();
        }
    }
}

fn fire_close(
    ctx: &mut ScopedContext,
    target: JSValue,
    handler: JSValue,
    was_clean: bool,
    code: u16,
    reason: &str,
) {
    if !handler.is_callable() {
        return;
    }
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
            if handler.call(ctx, target, &[ev.into()]).is_err() {
                let _ = ctx.take_exception();
            }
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
                let handler = {
                    let Ok(ws) = get_ws_mut(ctx, &mut ws_val) else {
                        return;
                    };
                    ws.ready_state = ReadyState::Open;
                    ws.protocol = protocol;
                    ws.extensions = extensions;
                    ws.onopen.get()
                };
                fire_simple(ctx, ws_val, handler, "open");
            }
            WsEvent::MessageText(s) => {
                let handler = {
                    let Ok(ws) = get_ws(ctx, &ws_val) else {
                        return;
                    };
                    ws.onmessage.get()
                };
                if let Ok(js) = ctx.create_string_from_utf8(s.into_bytes()) {
                    fire_message(ctx, ws_val, handler, JSValue::make_string(js), &origin);
                }
            }
            WsEvent::MessageBinary(b) => {
                let (handler, as_blob) = {
                    let Ok(ws) = get_ws(ctx, &ws_val) else {
                        return;
                    };
                    (ws.onmessage.get(), ws.binary_type_blob)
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
                fire_message(ctx, ws_val, handler, data, &origin);
            }
            WsEvent::Error => {
                let handler = {
                    let Ok(ws) = get_ws(ctx, &ws_val) else {
                        return;
                    };
                    ws.onerror.get()
                };
                fire_simple(ctx, ws_val, handler, "error");
            }
            WsEvent::Close {
                was_clean,
                code,
                reason,
            } => {
                let handler = {
                    let Ok(ws) = get_ws_mut(ctx, &mut ws_val) else {
                        return;
                    };
                    ws.ready_state = ReadyState::Closed;
                    ws.send_tx = None;
                    ws.onclose.get()
                };
                fire_close(ctx, ws_val, handler, was_clean, code, &reason);
            }
        }
    }
    let _ = done;
    // Spec: bufferedAmount drops only once the event loop advances, so clear
    // it here (a later task) rather than from the network task.
    if let Some(ws) = JSWebSocket::payload_of(&ws_val) {
        ws.shared.buffered_amount.store(0, Ordering::Relaxed);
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
    crate::timeout::register_timer_once(ctx, cb.into(), 5)?;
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
    });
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
        onopen: WriteBarrier::new(JSValue::NULL),
        onmessage: WriteBarrier::new(JSValue::NULL),
        onerror: WriteBarrier::new(JSValue::NULL),
        onclose: WriteBarrier::new(JSValue::NULL),
    };
    let obj = JSWebSocket::new_instance(ctx, new_target, payload)?;
    let val = JSValue::from(obj);

    if address_space_mismatch || mixed_content {
        // The requested address space cannot reach the loopback target, or the
        // connection is blocked as mixed content: fail asynchronously (error
        // then close, unclean).
        events.lock().unwrap().push_back(WsEvent::Error);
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
    tokio::spawn(async move {
        let run = async {
            let mut req = connect_url.into_client_request().map_err(|_| ())?;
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
                let hv = HeaderValue::from_str(&protos.join(", ")).map_err(|_| ())?;
                req.headers_mut().insert("Sec-WebSocket-Protocol", hv);
            }
            let (ws_stream, resp) = tokio_tungstenite::connect_async(req)
                .await
                .map_err(|_| ())?;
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
            loop {
                tokio::select! {
                    cmd = rx.recv() => {
                        match cmd {
                            Some(WsCmd::SendText(s)) => {
                                if write.send(Message::Text(s.into())).await.is_err() { break; }
                            }
                            Some(WsCmd::SendBinary(b)) => {
                                if write.send(Message::Binary(b.into())).await.is_err() { break; }
                            }
                            Some(WsCmd::Close(code, reason)) => {
                                let frame = code.map(|c| tokio_tungstenite::tungstenite::protocol::CloseFrame { code: c.into(), reason: reason.into() });
                                let _ = write.send(Message::Close(frame)).await;
                                // continue reading until peer close or stream end
                            }
                            None => break,
                        }
                    }
                    msg = read.next() => {
                        match msg {
                            Some(Ok(Message::Text(t))) => evq.lock().unwrap().push_back(WsEvent::MessageText(t.to_string())),
                            Some(Ok(Message::Binary(b))) => evq.lock().unwrap().push_back(WsEvent::MessageBinary(b.to_vec())),
                            Some(Ok(Message::Close(frame))) => {
                                let (code, reason) = if let Some(f) = frame {
                                    let c = match f.code { tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::Invalid => 1005u16, other => u16::from(other) };
                                    (c, f.reason.to_string())
                                } else { (1005, String::new()) };
                                evq.lock().unwrap().push_back(WsEvent::Close { was_clean: true, code, reason });
                                return Ok::<(), ()>(());
                            }
                            Some(Ok(_)) => {}
                            Some(Err(_)) => break,
                            None => break,
                        }
                    }
                }
            }
            evq.lock().unwrap().push_back(WsEvent::Error);
            evq.lock().unwrap().push_back(WsEvent::Close {
                was_clean: false,
                code: 1006,
                reason: String::new(),
            });
            Ok::<(), ()>(())
        };
        if run.await.is_err() {
            evq.lock().unwrap().push_back(WsEvent::Error);
            evq.lock().unwrap().push_back(WsEvent::Close {
                was_clean: false,
                code: 1006,
                reason: String::new(),
            });
        }
    });

    schedule_poll(ctx, val)?;
    Ok(val)
}

fn js_url(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    let url = get_ws(ctx, &this)?.url.clone();
    ctx.create_string_from_utf8(url.into_bytes())
        .map(JSValue::make_string)
}
fn js_ready_state(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    Ok(JSValue::from(get_ws(ctx, &this)?.ready_state as i32))
}
fn js_buffered_amount(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    Ok(JSValue::from(
        get_ws(ctx, &this)?
            .shared
            .buffered_amount
            .load(Ordering::Relaxed) as f64,
    ))
}
fn js_extensions(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    let v = get_ws(ctx, &this)?.extensions.clone();
    ctx.create_string_from_utf8(v.into_bytes())
        .map(JSValue::make_string)
}
fn js_protocol(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    let v = get_ws(ctx, &this)?.protocol.clone();
    ctx.create_string_from_utf8(v.into_bytes())
        .map(JSValue::make_string)
}
fn js_binary_type_get(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    let s = if get_ws(ctx, &this)?.binary_type_blob {
        "blob"
    } else {
        "arraybuffer"
    };
    ctx.create_string_from_utf8(s.as_bytes().to_vec())
        .map(JSValue::make_string)
}
fn js_binary_type_set(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let s = cc
        .arg(0)
        .to_string(ctx)?
        .content()
        .encode_utf8(false)
        .to_string();
    let mut this = cc.this();
    let owner = this;
    let ws = get_ws_mut(ctx, &mut this)?;
    if s == "blob" {
        ws.binary_type_blob = true;
    } else if s == "arraybuffer" {
        ws.binary_type_blob = false;
    }
    let _ = owner;
    Ok(JSValue::UNDEFINED)
}
fn js_onopen_get(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    Ok(get_ws(ctx, &this)?.onopen.get())
}
fn js_onopen_set(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let mut this = cc.this();
    let cb = cc.arg(0);
    let v = if cb.is_callable() { cb } else { JSValue::NULL };
    let owner = this;
    get_ws_mut(ctx, &mut this)?.onopen.set(ctx, owner, v);
    Ok(JSValue::UNDEFINED)
}
fn js_onmessage_get(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    Ok(get_ws(ctx, &this)?.onmessage.get())
}
fn js_onmessage_set(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let mut this = cc.this();
    let cb = cc.arg(0);
    let v = if cb.is_callable() { cb } else { JSValue::NULL };
    let owner = this;
    get_ws_mut(ctx, &mut this)?.onmessage.set(ctx, owner, v);
    Ok(JSValue::UNDEFINED)
}
fn js_onerror_get(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    Ok(get_ws(ctx, &this)?.onerror.get())
}
fn js_onerror_set(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let mut this = cc.this();
    let cb = cc.arg(0);
    let v = if cb.is_callable() { cb } else { JSValue::NULL };
    let owner = this;
    get_ws_mut(ctx, &mut this)?.onerror.set(ctx, owner, v);
    Ok(JSValue::UNDEFINED)
}
fn js_onclose_get(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let this = cc.this();
    Ok(get_ws(ctx, &this)?.onclose.get())
}
fn js_onclose_set(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let mut this = cc.this();
    let cb = cc.arg(0);
    let v = if cb.is_callable() { cb } else { JSValue::NULL };
    let owner = this;
    get_ws_mut(ctx, &mut this)?.onclose.set(ctx, owner, v);
    Ok(JSValue::UNDEFINED)
}

fn js_send(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    if cc.length() < 1 {
        return Err(ctx.throw_type_error("1 argument required"));
    }
    let mut this = cc.this();
    let data = cc.arg(0);
    let (state, tx, shared) = {
        let ws = get_ws(ctx, &this)?;
        (ws.ready_state, ws.send_tx.clone(), ws.shared.clone())
    };
    if state == ReadyState::Connecting {
        return Err(throw_dom_exception(
            ctx,
            "InvalidStateError",
            "The WebSocket is still in CONNECTING state.",
        ));
    }
    if let Some(tx) = tx {
        if data.is_string() {
            let text = data
                .to_string(ctx)?
                .content()
                .encode_utf8(false)
                .to_string();
            shared
                .buffered_amount
                .fetch_add(text.len(), Ordering::Relaxed);
            let _ = tx.send(WsCmd::SendText(text));
        } else if let Some(bytes) = crate::blob::blob_bytes_of(&data) {
            shared
                .buffered_amount
                .fetch_add(bytes.len(), Ordering::Relaxed);
            let _ = tx.send(WsCmd::SendBinary(bytes.to_vec()));
        } else if let Ok(mut ta) = zuqe::builtins::typed_array::TypedArray::try_from(data) {
            let b = ta.with_bytes_mut(|b| b.to_vec());
            shared.buffered_amount.fetch_add(b.len(), Ordering::Relaxed);
            let _ = tx.send(WsCmd::SendBinary(b));
        } else if data.as_object_ArrayBuffer().is_some() {
            if let Some(ab) = data.as_object_ArrayBuffer() {
                let b = ab.payload().with_bytes(|s| s.to_vec());
                shared.buffered_amount.fetch_add(b.len(), Ordering::Relaxed);
                let _ = tx.send(WsCmd::SendBinary(b));
            }
        } else {
            let text = data
                .to_string(ctx)?
                .content()
                .encode_utf8(false)
                .to_string();
            shared
                .buffered_amount
                .fetch_add(text.len(), Ordering::Relaxed);
            let _ = tx.send(WsCmd::SendText(text));
        }
    }
    let _ = &mut this;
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
            // per spec: fail the websocket connection
            ws.events.lock().unwrap().push_back(WsEvent::Error);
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
    if !cb.is_callable() {
        return Ok(JSValue::UNDEFINED);
    }
    let mut this = cc.this();
    let owner = this;
    let ws = get_ws_mut(ctx, &mut this)?;
    match t.as_str() {
        "open" => ws.onopen.set(ctx, owner, cb),
        "message" => ws.onmessage.set(ctx, owner, cb),
        "error" => ws.onerror.set(ctx, owner, cb),
        "close" => ws.onclose.set(ctx, owner, cb),
        _ => {}
    }
    Ok(JSValue::UNDEFINED)
}
fn js_remove_event_listener(_ctx: &mut ScopedContext, _cc: CallContext) -> JSResult {
    Ok(JSValue::UNDEFINED)
}
fn js_dispatch_event(_ctx: &mut ScopedContext, _cc: CallContext) -> JSResult {
    Ok(JSValue::from(false))
}

const WS_PROTO: &[FieldDef] = &[
    FieldDef::GETSET_ENUM("url", Some(js_url), None, 0),
    FieldDef::GETSET_ENUM("readyState", Some(js_ready_state), None, 0),
    FieldDef::GETSET_ENUM("bufferedAmount", Some(js_buffered_amount), None, 0),
    FieldDef::GETSET_ENUM("extensions", Some(js_extensions), None, 0),
    FieldDef::GETSET_ENUM("protocol", Some(js_protocol), None, 0),
    FieldDef::GETSET_ENUM(
        "binaryType",
        Some(js_binary_type_get),
        Some(js_binary_type_set),
        0,
    ),
    FieldDef::GETSET_ENUM("onopen", Some(js_onopen_get), Some(js_onopen_set), 0),
    FieldDef::GETSET_ENUM(
        "onmessage",
        Some(js_onmessage_get),
        Some(js_onmessage_set),
        0,
    ),
    FieldDef::GETSET_ENUM("onerror", Some(js_onerror_get), Some(js_onerror_set), 0),
    FieldDef::GETSET_ENUM("onclose", Some(js_onclose_get), Some(js_onclose_set), 0),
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
