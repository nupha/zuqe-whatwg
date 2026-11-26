// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: Copyright (c) 2026 John Ray <996351336@qq.com>

//! WHATWG Timers Standard: setTimeout, setInterval, clearTimeout, clearInterval.
//!
//! Timer state is **per-runtime**, stored on `WhatwgState`: each runtime's
//! pending timers live in its own list and are driven by a polling job queued in
//! that runtime's own context, so a child runtime's timer callbacks are always
//! invoked with the child's context. The list is kept sorted by `deadline`
//! ascending, so `entries[0]` is the nearest deadline; one self-requeuing JS
//! job per runtime fires due timers in that order.
//!
//! # ref / unref
//!
//! Each timer is either **ref'd** (the default: its deadline counts as pending
//! work, so the event loop parks until it fires — a `setTimeout` alone keeps a
//! process alive) or **unref'd** (a passive deadline: it still fires on time
//! while the loop is running for any other reason, but it must NOT keep the
//! process alive on its own). `AbortSignal.timeout()` registers unref'd, which
//! is what Node and Deno do: a pending timeout signal is a promise to *abort
//! later*, never a reason to stay running.

use std::time::{Duration, Instant};

use zuqe::{
    CallContext, Callback, EvalFlags, EvalName, EvalType, Exception, JS_PROP_C_W_E, JSResult,
    JSValue, JobState, Object, ScopedContext, gc_lite::GcTrace,
};

use crate::state::WhatwgState;

// ---------------------------------------------------------------------------
// Per-runtime timer entries
// ---------------------------------------------------------------------------

#[derive(GcTrace)]
#[gc(crate_path = zuqe::gc_lite)]
struct TimerEntry {
    /// Stable id returned to JS and used by clearTimeout/clearInterval. Never
    /// reused, so a stale clear can't hit a later timer that recycled the id.
    id: u32,
    /// JS function callback — must be GC-traced. `None` when the timer was
    /// registered with a code string (WebIDL `TimerHandler` union).
    callback: Option<Object>,
    /// Code-string handler to evaluate when the timer fires.
    code: Option<String>,
    /// None for setTimeout; Some(ms) for setInterval
    interval_ms: Option<u64>,
    /// Absolute deadline captured at registration (and on every re-arm for
    /// intervals). The `entries` vec is kept sorted by this, so firing order is
    /// deterministic and `entries[0]` is always the nearest deadline.
    #[gc(skip)]
    deadline: Instant,
    /// Whether this timer's deadline keeps the event loop alive. See the module
    /// docs: an unref'd timer still fires on time, but it never parks the loop
    /// on its own.
    #[gc(skip)]
    is_ref: bool,
}

/// Per-runtime timer queue, stored on `WhatwgState`.
#[derive(Default, GcTrace)]
#[gc(crate_path = zuqe::gc_lite)]
pub(crate) struct TimerState {
    /// Pending timers, sorted by `deadline` ascending.
    entries: Vec<TimerEntry>,
    /// Whether a polling job is currently queued for this runtime.
    job_active: bool,
}

impl TimerState {
    /// Drop all pending timers and allow a fresh polling job to start. Used by
    /// hosts that share one runtime across independent test contexts.
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.job_active = false;
    }
}

/// Report how the loop should treat a round whose earliest queued deadline is
/// `next` (`None` = queue now empty).
///
/// The poll hint says *when* to wake; the returned `JobState` says *whether the
/// queue still holds work the process must stay alive for*.
///  - Any ref'd timer queued → `Block`: park until the deadline. This must be
///    "any", not "the nearest": an unref'd deadline may well be the next one to
///    fire while a ref'd timer sits behind it, and reporting `Continue` then
///    would let the host exit with that ref'd timer — and whatever awaits it —
///    still pending.
///  - Only unref'd timers → `Continue`: queued and re-polled, so it fires on
///    time whenever the loop runs, but not parked, so the host may exit.
///
/// Note the hint is set even for unref'd deadlines: `set_poll_hint` is consumed
/// before this job runs, so it can never revive a loop that already decided to
/// be idle — it only makes the wake-up precise while other work is pending.
fn settle(cx: &mut ScopedContext, next: Option<Instant>) -> JobState {
    let refs_loop = {
        let s = &mut WhatwgState::of(cx).timers;
        match next {
            None => {
                s.job_active = false;
                return JobState::Done;
            }
            Some(_) => s.entries.iter().any(|e| e.is_ref),
        }
    };
    if let Some(d) = next {
        cx.set_poll_hint(d);
    }
    if refs_loop {
        JobState::Block
    } else {
        // `Continue` re-queues this job, so `job_active` stays true — a second
        // poller must not be started alongside it. The job just isn't *parked*.
        JobState::Continue
    }
}

fn next_timer_id(ctx: &mut ScopedContext) -> u32 {
    let n = &mut WhatwgState::of(ctx).timer_serial;
    let id = *n;
    *n = id + 1;
    id
}

/// Insert an entry keeping the runtime's `entries` sorted by deadline.
fn insert_sorted(entries: &mut Vec<TimerEntry>, entry: TimerEntry) {
    let pos = entries.partition_point(|e| e.deadline <= entry.deadline);
    entries.insert(pos, entry);
}

// ---------------------------------------------------------------------------
// The self-requeuing polling job (one per active runtime)
// ---------------------------------------------------------------------------

/// Enqueue the polling job for `runtime_id` (caller has set `job_active`).
fn start_timer_task(ctx: &mut ScopedContext) {
    ctx.queue_job(
        move |cx| {
            let now = Instant::now();

            // Fast path: nearest deadline not due yet (or no timers) → bail.
            let nearest = WhatwgState::of(cx)
                .timers
                .entries
                .first()
                .map(|e| e.deadline);
            match nearest {
                None => return Ok(settle(cx, None)),
                Some(t) if now < t => return Ok(settle(cx, Some(t))),
                Some(_) => {}
            }

            // At least one timer is due: fire every elapsed timer in order.
            loop {
                let step: Option<(Option<Object>, Option<String>, Option<u64>, u32)> = {
                    let s = &mut WhatwgState::of(cx).timers;
                    let Some(e) = s.entries.first_mut() else {
                        break;
                    };
                    if e.deadline > now {
                        break;
                    }
                    let cb = e.callback;
                    let code = e.code.clone();
                    let id = e.id;
                    match e.interval_ms {
                        // One-shot: drop it before invoking (a clearTimeout
                        // inside the callback is then a no-op).
                        None => {
                            s.entries.remove(0);
                            Some((cb, code, None, id))
                        }
                        // Interval: keep the entry; re-arm after the callback.
                        Some(ms) => Some((cb, code, Some(ms), id)),
                    }
                };

                let (cb, code, interval_ms, id) = match step {
                    Some(x) => x,
                    None => break,
                };

                let result = match (cb, code) {
                    (_, Some(code)) => cx
                        .eval(
                            code.as_bytes(),
                            &EvalName::Name("<timer>".to_string()),
                            EvalType::Global,
                            EvalFlags::empty(),
                        )
                        .map(|_| ()),
                    (Some(cb), None) => cb.call(cx, JSValue::UNDEFINED, &[]).map(|_| ()),
                    (None, None) => Ok(()),
                };
                if result.is_err() {
                    let exc = cx.take_exception();
                    crate::helpers::report_exception(cx, exc);
                }

                if let Some(ms) = interval_ms {
                    let new_deadline = Instant::now() + Duration::from_millis(ms);
                    let s = &mut WhatwgState::of(cx).timers;
                    if let Some(pos) = s.entries.iter().position(|e| e.id == id) {
                        let mut e = s.entries.remove(pos);
                        e.deadline = new_deadline;
                        insert_sorted(&mut s.entries, e);
                    }
                }
            }

            // ES §9.5: a handler must not leave a pending exception behind.
            if let Exception::Error(_) = cx.take_exception() {
                // already reported above; just discard.
            }

            let next = WhatwgState::of(cx)
                .timers
                .entries
                .first()
                .map(|e| e.deadline);
            // The firing loop above drained every due timer, so `next` is either
            // a future deadline or the queue is empty — the same two shapes the
            // fast path handles, through the same ref/unref rule.
            Ok(settle(cx, next))
        },
        (),
    );
}

// ---------------------------------------------------------------------------
// Register / clear
// ---------------------------------------------------------------------------

fn register_timer(ctx: &mut ScopedContext, cc: CallContext, is_interval: bool) -> JSResult {
    // WebIDL `TimerHandler` is `(Function or DOMString)`: callable values are
    // called, everything else is stringified and evaluated when it fires.
    let arg = cc.arg(0);
    let (callback, code) = if arg.is_callable() {
        (Some(arg.ensure_callable(ctx)?), None)
    } else {
        let s = arg.to_string(ctx)?.content().encode_utf8(false).to_string();
        (None, Some(s))
    };
    let delay_ms = if cc.length() >= 2 {
        cc.arg(1).to_number(ctx)?.to_i32().max(0) as u64
    } else {
        0
    };

    let deadline = Instant::now() + Duration::from_millis(delay_ms);
    let id = next_timer_id(ctx);
    let need_start = {
        let s = &mut WhatwgState::of(ctx).timers;
        insert_sorted(
            &mut s.entries,
            TimerEntry {
                id,
                callback,
                code,
                interval_ms: if is_interval { Some(delay_ms) } else { None },
                deadline,
                is_ref: true,
            },
        );
        let need = !s.job_active;
        s.job_active = true;
        need
    };

    if need_start {
        start_timer_task(ctx);
    }

    Ok(JSValue::from(id as i32))
}

fn clear_timer(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    let id = cc.arg(0).to_number(ctx)?.to_i32();
    if id <= 0 {
        return Ok(JSValue::UNDEFINED);
    }
    let id = id as u32;

    let s = &mut WhatwgState::of(ctx).timers;
    if let Some(pos) = s.entries.iter().position(|e| e.id == id) {
        s.entries.remove(pos);
    }

    Ok(JSValue::UNDEFINED)
}

/// Register a one-shot timer that invokes the JS callable `callback` after
/// `ms` milliseconds, reusing the runtime timer queue. Used by
/// `AbortSignal.timeout()` and host helpers such as `Aike.sleep`.
///
/// Returns the timer id, which can be passed to [`cancel_timer`] or
/// [`unref_timer`].
///
/// `is_ref` decides whether the deadline keeps the event loop alive; pass
/// `false` for work that must fire on time but must never by itself prevent the
/// process from exiting (see the module docs). `setTimeout` and
/// `setInterval` always register ref'd, as in Node and Deno.
pub fn register_timer_once(
    ctx: &mut ScopedContext,
    callback: JSValue,
    ms: u64,
    is_ref: bool,
) -> Result<u32, i32> {
    let callback = callback.ensure_callable(ctx)?;
    let deadline = Instant::now() + Duration::from_millis(ms);
    let id = next_timer_id(ctx);
    let need_start = {
        let s = &mut WhatwgState::of(ctx).timers;
        insert_sorted(
            &mut s.entries,
            TimerEntry {
                id,
                callback: Some(callback),
                code: None,
                interval_ms: None,
                deadline,
                is_ref,
            },
        );
        let need = !s.job_active;
        s.job_active = true;
        need
    };

    if need_start {
        start_timer_task(ctx);
    }

    Ok(id)
}

/// Cancel a timer previously registered with [`register_timer_once`] or by
/// `setTimeout`/`setInterval`. A no-op if the timer already fired or was
/// cleared.
pub fn cancel_timer(ctx: &mut ScopedContext, id: u32) {
    let s = &mut WhatwgState::of(ctx).timers;
    if let Some(pos) = s.entries.iter().position(|e| e.id == id) {
        s.entries.remove(pos);
    }
}

/// Stop a queued timer from keeping the event loop (and the process) alive,
/// without cancelling it: it still fires on time whenever the loop is running
/// for another reason. Counterpart of Node's `Timeout.unref()` / Deno's
/// `Deno.unrefTimer`, exposed by the host because `setTimeout` returns a bare
/// id rather than an object with methods.
///
/// Purely a write to the entry: the polling job re-reads `is_ref` on its next
/// round, so an already-parked loop is unblocked by the usual wake-up path (any
/// pending job's timer is already ≤ this deadline, hence no extra hint is
/// needed to guarantee it wakes).
pub fn unref_timer(ctx: &mut ScopedContext, id: u32) {
    let s = &mut WhatwgState::of(ctx).timers;
    if let Some(e) = s.entries.iter_mut().find(|e| e.id == id) {
        e.is_ref = false;
    }
}

const MAGIC_SET_TIMEOUT: i16 = 0;
const MAGIC_SET_INTERVAL: i16 = 1;
const MAGIC_CLEAR: i16 = 2; // clearTimeout and clearInterval share the same impl

fn js_timeout(ctx: &mut ScopedContext, cc: CallContext) -> JSResult {
    match cc.magic() {
        m if m == MAGIC_SET_TIMEOUT as i32 => register_timer(ctx, cc, false),
        m if m == MAGIC_SET_INTERVAL as i32 => register_timer(ctx, cc, true),
        _ => clear_timer(ctx, cc), // MAGIC_CLEAR
    }
}

pub fn init_timeout(ctx: &mut ScopedContext, mut global: Object) -> Result<(), i32> {
    let f = ctx.create_native_function(
        Callback::Func(js_timeout),
        "setTimeout",
        2,
        MAGIC_SET_TIMEOUT,
    )?;
    global.define_property_value_str(ctx, "setTimeout", f.into(), JS_PROP_C_W_E)?;

    let f = ctx.create_native_function(
        Callback::Func(js_timeout),
        "setInterval",
        2,
        MAGIC_SET_INTERVAL,
    )?;
    global.define_property_value_str(ctx, "setInterval", f.into(), JS_PROP_C_W_E)?;

    let f =
        ctx.create_native_function(Callback::Func(js_timeout), "clearTimeout", 1, MAGIC_CLEAR)?;
    global.define_property_value_str(ctx, "clearTimeout", f.into(), JS_PROP_C_W_E)?;

    let f =
        ctx.create_native_function(Callback::Func(js_timeout), "clearInterval", 1, MAGIC_CLEAR)?;
    global.define_property_value_str(ctx, "clearInterval", f.into(), JS_PROP_C_W_E)?;

    Ok(())
}
