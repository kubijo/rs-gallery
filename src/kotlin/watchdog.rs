//! The end of a composable that doesn't return.
//!
//! It is drawn on the window's own thread, which until then
//! draws nothing else, so no button could stop it.

use std::{
    ffi::c_void,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

use jni::{
    Env, JavaVM, errors, jni_sig, jni_str,
    objects::{JByteArray, JObject, JThrowable, JValue},
    refs::Global,
};

use super::{
    vm::locked,
    wire::{Failure, Reply},
};

/// How often to stop one that catches what it is stopped with.
const TRIES: u32 = 10;

/// What each try has to take effect in.
const TRY: Duration = Duration::from_millis(200);

pub(super) struct Watchdog {
    hang: Duration,
    call: Mutex<Option<Call>>,
    changed: Condvar,
}

/// A call into Kotlin that is under way.
struct Call {
    thread: Global<JObject<'static>>,
    until: Instant,
    /// How often it was told to stop.
    told: u32,
    /// Where it was stuck.
    failure: Option<Failure>,
}

impl Watchdog {
    /// One for every call into `vm`, each of which has `hang` to return in.
    pub(super) fn over(vm: &JavaVM, hang: Duration) -> Arc<Self> {
        let watchdog = Arc::new(Self {
            hang,
            call: Mutex::default(),
            changed: Condvar::new(),
        });
        let (watching, vm) = (watchdog.clone(), vm.clone());
        std::thread::spawn(move || watching.keep(&vm));
        watchdog
    }

    /// Make `call`, and fail it if it had to be stopped,
    /// even when it caught that and has an answer.
    ///
    /// One call at a time, which the caller sees to.
    pub(super) fn watching(
        &self,
        vm: &JavaVM,
        call: impl FnOnce() -> Result<Reply, Failure>,
    ) -> Result<Reply, Failure> {
        let thread = vm.attach_current_thread(|env| {
            let class = env.find_class(jni_str!("java/lang/Thread"))?;
            let current = jni_sig!("()Ljava/lang/Thread;");
            let thread = env.call_static_method(class, jni_str!("currentThread"), current, &[])?;
            env.new_global_ref(thread.l()?)
        });
        let Ok(thread) = thread else {
            return call();
        };
        *locked(&self.call) = Some(Call {
            thread,
            until: Instant::now() + self.hang,
            told: 0,
            failure: None,
        });
        self.changed.notify_one();
        let reply = call();
        let watched = locked(&self.call).take();
        let Some(failure) = watched.and_then(|watched| watched.failure) else {
            return reply;
        };
        settle(vm);
        Err(failure)
    }

    fn keep(&self, vm: &JavaVM) {
        let stopper = vm.attach_current_thread(|_| Ok::<_, errors::Error>(Stopper::of(vm)));
        let stopper = stopper.ok().flatten();
        let mut held = locked(&self.call);
        loop {
            let Some(call) = held.as_mut() else {
                held = self.changed.wait(held).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            let left = call.until.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                let waited = self.changed.wait_timeout(held, left);
                held = waited.unwrap_or_else(|e| e.into_inner()).0;
                continue;
            }
            // With the lock held, so that the call doesn't end meanwhile,
            // and leave what it is stopped with to the next one.
            let stopped = call.told < TRIES
                && stopper
                    .as_ref()
                    .is_some_and(|stopper| self.stop(vm, stopper, call));
            if !stopped {
                self.give_up(vm, call);
            }
            call.told += 1;
            call.until = Instant::now() + TRY;
        }
    }

    /// Whether it could be told to stop, not whether it did.
    fn stop(&self, vm: &JavaVM, stopper: &Stopper, call: &mut Call) -> bool {
        let told = vm.attach_current_thread(|env| {
            let stuck = self.stuck(env, call, "and was stopped")?;
            if call.failure.is_none() {
                call.failure = Some(told(env, &stuck)?);
            }
            Ok::<_, errors::Error>(stopper.stop(&call.thread, &stuck))
        });
        told.unwrap_or(false)
    }

    /// `gallery.host.Stuck`, with the stack the call has now.
    fn stuck<'local>(
        &self,
        env: &mut Env<'local>,
        call: &Call,
        and: &str,
    ) -> errors::Result<JThrowable<'local>> {
        let seconds = self.hang.as_secs();
        let message = env.new_string(format!("it didn't return within {seconds} s, {and}"))?;
        let class = env.find_class(jni_str!("gallery/host/Stuck"))?;
        let stuck = env.new_object(
            class,
            jni_sig!("(Ljava/lang/String;Ljava/lang/Thread;)V"),
            &[JValue::Object(&message), JValue::Object(&call.thread)],
        )?;
        env.cast_local::<JThrowable>(stuck)
    }

    /// End the process, which can't draw any more.
    fn give_up(&self, vm: &JavaVM, call: &Call) -> ! {
        let failure = vm.attach_current_thread(|env| {
            let stuck = self.stuck(env, call, "and couldn't be stopped")?;
            told(env, &stuck)
        });
        let failure =
            failure.unwrap_or_else(|e| super::refused(format!("a composable hangs: {e}")));
        let mut why = failure.message;
        if let (Some(file), Some(line)) = (failure.file, failure.line) {
            why = format!("{why} (at {file}:{line})");
        }
        let stack = failure.stack.unwrap_or_default();
        anstream::eprintln!("gallery: a composable is stuck: {why}\n{stack}");
        crate::crash::say(why, Some(stack));
        super::end(crate::crash::STUCK)
    }
}

/// `stuck` as a stage is told of any other failure.
fn told(env: &mut Env<'_>, stuck: &JThrowable<'_>) -> errors::Result<Failure> {
    let host = env.find_class(jni_str!("gallery/host/Host"))?;
    let told = env.call_static_method(
        host,
        jni_str!("told"),
        jni_sig!("(Ljava/lang/Throwable;)[B"),
        &[JValue::Object(stuck)],
    )?;
    let told = env.cast_local::<JByteArray>(told.l()?)?;
    Ok(
        match serde_json::from_slice(&env.convert_byte_array(&told)?) {
            Ok(Reply::Failed(failure)) => failure,
            other => super::refused(format!("a composable hangs, and Kotlin says {other:?}")),
        },
    )
}

/// Take what the call was stopped with if it was returning already:
/// it is thrown in whatever Kotlin runs next.
fn settle(vm: &JavaVM) {
    let mut tries = 0..=TRIES;
    let _ = vm.attach_current_thread(|env| {
        env.exception_clear();
        while tries.next().is_some() {
            let host = env.find_class(jni_str!("gallery/host/Host"));
            let settled = host.and_then(|host| {
                env.call_static_method(host, jni_str!("settle"), jni_sig!("()Z"), &[])
            });
            if settled.is_ok() {
                break;
            }
            env.exception_clear();
        }
        Ok::<_, errors::Error>(())
    });
}

/// The JVM's tool interface, which alone
/// can throw into another thread since JDK 20.
struct Stopper(*mut *const Functions);

/// Its functions by their numbers in `jvmti.h`, which count from 1.
type Functions = [*const c_void; 142];
const STOP_THREAD: usize = 7;
const ADD_CAPABILITIES: usize = 142;

/// `jvmtiCapabilities`: a bit for each.
type Capabilities = [u8; 16];
const CAN_SIGNAL_THREAD: usize = 10;

const JVMTI_VERSION_11: i32 = 0x300B_0000;

impl Stopper {
    /// From a thread attached to `vm`; `None` if that has no such interface.
    fn of(vm: &JavaVM) -> Option<Self> {
        let mut interface: *mut c_void = std::ptr::null_mut();
        let vm = vm.get_raw();
        // SAFETY: `vm` is a JVM's, which writes the interface if it answers 0.
        let got = unsafe { ((**vm).v1_2.GetEnv)(vm, &raw mut interface, JVMTI_VERSION_11) };
        if got != 0 {
            return None;
        }
        let stopper = Self(interface.cast());
        let mut capabilities: Capabilities = Default::default();
        capabilities[CAN_SIGNAL_THREAD / 8] |= 1 << (CAN_SIGNAL_THREAD % 8);
        // SAFETY: the number is that of a function of this type.
        let added = unsafe {
            let add: extern "system" fn(*mut c_void, *const Capabilities) -> i32 =
                std::mem::transmute(stopper.function(ADD_CAPABILITIES));
            add(stopper.0.cast(), &raw const capabilities)
        };
        (added == 0).then_some(stopper)
    }

    fn function(&self, number: usize) -> *const c_void {
        // SAFETY: the interface points at the table, for as long as the JVM runs.
        unsafe { (**self.0)[number - 1] }
    }

    /// Throw `stuck` in `thread`, and say whether that has one to throw it in.
    fn stop(&self, thread: &JObject<'_>, stuck: &JThrowable<'_>) -> bool {
        // SAFETY: the number is that of a function of this type,
        // and both references last for the call.
        let stopped = unsafe {
            let stop: extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32 =
                std::mem::transmute(self.function(STOP_THREAD));
            stop(self.0.cast(), thread.as_raw().cast(), stuck.as_raw().cast())
        };
        stopped == 0
    }
}
