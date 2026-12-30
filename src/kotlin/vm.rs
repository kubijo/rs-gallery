//! The one JVM of the process:
//! started for the first call that needs it,
//! and every call into it.

use std::{
    ffi::{CStr, c_char, c_void},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use camino::{Utf8Path, Utf8PathBuf};
use eframe::{
    egui_wgpu::wgpu,
    glow::{self, HasContext as _},
};
use jni::{
    Env, InitArgsBuilder, JNIVersion, JavaVM, jni_sig, jni_str, native_method,
    objects::{JByteArray, JClass, JString, JValue},
};

use super::{
    Drawing, Host,
    copies::{Aside, Copies},
    gradle::{self, Built},
    mark::{About, Jvm, Running},
    refused,
    runtimes::find,
    vulkan,
    watchdog::Watchdog,
    wire::{Classes, Failure, Reply, Request},
};
use crate::{
    GlLoader,
    watch::{BuildFailure, HotPhase, HotWatcher, Rebuilds},
};

pub(super) static CATALOG: OnceLock<Catalog> = OnceLock::new();

static REDRAW: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);

/// Draw the window `cc` is for again whenever
/// a stage changes between frames.
///
/// Through winit, as an [`egui::Context`] is
/// not safe to use from another thread here.
///
/// `parking_lot`, which it locks with, keeps waiting
/// threads in a static, and the host and the scenes
/// dylib each have their own: an unlock in one
/// never wakes a thread of the other.
pub(crate) fn redraw(cc: &eframe::CreationContext<'_>) {
    let Some(window) = cc.winit_window().map(Arc::downgrade) else {
        return;
    };
    *locked(&REDRAW) = Some(Arc::new(move || {
        if let Some(window) = window.upgrade() {
            window.request_redraw();
        }
    }));
}

/// The runtimes a catalog's `[kotlin]` names.
pub(super) struct Runtimes {
    jdk: Utf8PathBuf,
    gradle: Utf8PathBuf,
    library: Utf8PathBuf,
}

impl Runtimes {
    /// # Errors
    /// When one is not where it says, naming the setting.
    pub(super) fn of(kotlin: &gallery_build::Kotlin) -> Result<Self, String> {
        let jdk = find(&kotlin.jdk, "[kotlin] jdk")?;
        let gradle = find(&kotlin.gradle, "[kotlin] gradle")?;
        let library = jdk.join(LIBJVM);
        if !library.is_file() {
            return Err(format!(
                "[kotlin] jdk is `{jdk}`, which has no `{LIBJVM}`; it takes a JDK's home"
            ));
        }
        Ok(Self {
            jdk,
            gradle,
            library,
        })
    }
}

/// Take up a catalog's `[kotlin]`, to build
/// into `dir` and start when it is first needed.
///
/// # Errors
/// As [`Runtimes::of`].
pub(super) fn open(
    kotlin: gallery_build::Kotlin,
    dir: Utf8PathBuf,
) -> Result<&'static Catalog, String> {
    let runtimes = Runtimes::of(&kotlin)?;
    Ok(CATALOG.get_or_init(|| Catalog::new(kotlin, runtimes, dir)))
}

const LIBJVM: &str = if cfg!(target_vendor = "apple") {
    "lib/server/libjvm.dylib"
} else {
    "lib/server/libjvm.so"
};

pub(crate) struct Catalog {
    kotlin: gallery_build::Kotlin,
    jdk: Utf8PathBuf,
    gradle: Utf8PathBuf,
    library: Utf8PathBuf,
    dir: Utf8PathBuf,
    /// Where the [`Copies`] are, under `--hot`.
    live: OnceLock<Utf8PathBuf>,
    /// The first build, which the JVM starts on.
    built: OnceLock<Result<Built, String>>,
    rebuilt: Mutex<Rebuilt>,
    /// Set from when `vm` is on its way.
    starting: AtomicBool,
    vm: OnceLock<Result<JavaVM, String>>,
    /// Empty when `[kotlin] hang` is 0.
    watchdog: OnceLock<Arc<Watchdog>>,
    /// Compose is not concurrent, but called from several threads:
    /// the window's and the one Kotlin starts on, or each test's.
    turn: Mutex<()>,
    /// What Skia was lent to draw with, each by its place here,
    /// with its device or the reason for one it could not take.
    lent: Mutex<Vec<(Lent, Result<Device, String>)>>,
    /// Set once a window's scenes have stages.
    pub(super) in_window: OnceLock<()>,
    /// Why wgpu had to be opened in a way
    /// that Skia can't share, if it had to.
    pub(super) unshared: OnceLock<String>,
    /// Set once a stage was drawn on the CPU.
    on_cpu: OnceLock<()>,
    opened: AtomicU32,
}

/// The builds since the first.
#[derive(Default)]
struct Rebuilt {
    /// What is drawn; `None` while it is the first.
    drawn: Option<Built>,
    /// What is to be drawn from the next frame on,
    /// and when it came out.
    next: Option<(Aside, SystemTime)>,
}

/// What draws for the driver that Skia shares.
#[derive(Clone)]
struct Device {
    name: String,
    /// It is the CPU, as with Mesa's llvmpipe.
    software: bool,
}

impl Device {
    fn of(drawing: Drawing<'_>) -> Self {
        match drawing {
            Drawing::Gl(loader) => Self::of_gl(renderer(loader)),
            Drawing::Wgpu(state) => {
                let about = state.adapter.get_info();
                Self {
                    name: about.name,
                    software: about.device_type == wgpu::DeviceType::Cpu,
                }
            }
        }
    }

    /// GL has only the renderer's name to go by.
    fn of_gl(name: String) -> Self {
        let lower = name.to_lowercase();
        let software = ["llvmpipe", "softpipe", "swiftshader", "software"]
            .iter()
            .any(|known| lower.contains(known));
        Self { name, software }
    }

    /// What the Kotlin mark says that Compose draws on.
    fn shown(&self) -> String {
        if self.software {
            format!("the CPU, through {}", self.name)
        } else {
            self.name.clone()
        }
    }

    /// What a run says of it.
    /// Tests and headless runs often mean to draw on the CPU,
    /// so only a window is told why it might.
    fn told(&self, compose: &str, in_window: bool) -> String {
        let on = if self.software {
            self.shown()
        } else {
            format!("the GPU: {}", self.name)
        };
        let why = if self.software && in_window {
            "; is there a graphics driver that it can find?"
        } else {
            ""
        };
        format!("gallery: Compose {compose} draws on {on}{why}")
    }
}

/// What gallery was [`Drawing`] with, lent to Skia for good:
/// wgpu would close a device that nobody keeps, under Skia.
///
/// It is known by its address, which no other gets while it is kept here.
/// wgpu's own `==` goes by a number that starts over in each instance.
enum Lent {
    Gl(GlLoader),
    Wgpu(wgpu::Device),
}

impl Lent {
    fn is(&self, drawing: Drawing<'_>) -> bool {
        match (self, drawing) {
            (Self::Gl(lent), Drawing::Gl(loader)) => Arc::ptr_eq(lent, loader),
            // Any two that aren't Vulkan's are alike: Skia takes neither.
            (Self::Wgpu(lent), Drawing::Wgpu(state)) => {
                vulkan::device(lent) == vulkan::device(&state.device)
            }
            _ => false,
        }
    }
}

impl From<Drawing<'_>> for Lent {
    fn from(drawing: Drawing<'_>) -> Self {
        match drawing {
            Drawing::Gl(loader) => Self::Gl(loader.clone()),
            Drawing::Wgpu(state) => Self::Wgpu(state.device.clone()),
        }
    }
}

/// A poisoned lock here is another stage's panic,
/// which left nothing half done.
pub(super) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// As [`locked`]; `None` where that would wait.
fn unless_held<T>(mutex: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

impl Catalog {
    fn new(kotlin: gallery_build::Kotlin, runtimes: Runtimes, dir: Utf8PathBuf) -> Self {
        Self {
            kotlin,
            jdk: runtimes.jdk,
            gradle: runtimes.gradle,
            library: runtimes.library,
            dir,
            live: OnceLock::new(),
            built: OnceLock::new(),
            rebuilt: Mutex::default(),
            starting: AtomicBool::new(false),
            vm: OnceLock::new(),
            watchdog: OnceLock::new(),
            turn: Mutex::new(()),
            lent: Mutex::new(Vec::new()),
            in_window: OnceLock::new(),
            unshared: OnceLock::new(),
            on_cpu: OnceLock::new(),
            opened: AtomicU32::new(0),
        }
    }

    /// Build it, with a copy to be `kept`
    /// for [`build_again`](Self::build_again).
    ///
    /// # Errors
    /// As [`gradle::build`].
    pub(crate) fn build(&self, kept: Option<&Utf8Path>) -> Result<(), String> {
        self.first_build(kept).map(drop)
    }

    /// As [`build`](Self::build), going on with the build
    /// `kept` before when there is no new one.
    ///
    /// # Errors
    /// As [`gradle::build`], with all Gradle said.
    pub(crate) fn build_again(&self, kept: &Utf8Path) -> Result<(), String> {
        let built = self.run_gradle(None, |built| self.first(built, Some(kept)));
        let (built, failure) = match built {
            Ok(built) => (built.clone(), built.err()),
            Err(failed) => {
                anstream::eprintln!("gallery: {}", failed.why);
                let failure = failed.told();
                let last = gradle::last_built(kept).map_err(|_| failure.clone());
                (last.and_then(|last| self.first(last, None)), Some(failure))
            }
        };
        _ = self.built.set(built);
        failure.map_or(Ok(()), Err)
    }

    fn run_gradle<T>(
        &self,
        watcher: Option<&HotWatcher>,
        take: impl FnOnce(Built) -> T,
    ) -> Result<T, gradle::Failed> {
        let Self {
            kotlin,
            jdk,
            gradle,
            dir,
            ..
        } = self;
        let hot = self.live.get().is_some();
        gradle::build(kotlin, jdk, gradle, dir, hot, watcher, take)
    }

    fn built(&self) -> Result<&Built, String> {
        self.first_build(None)
    }

    fn first_build(&self, kept: Option<&Utf8Path>) -> Result<&Built, String> {
        let built = self.built.get_or_init(|| {
            let built = self.run_gradle(None, |built| self.first(built, kept));
            built.unwrap_or_else(|failed| Err(failed.why))
        });
        built.as_ref().map_err(Clone::clone)
    }

    /// The first build, as the JVM is to load it,
    /// with another copy to be `kept`.
    fn first(&self, built: Built, kept: Option<&Utf8Path>) -> Result<Built, String> {
        if let Some(kept) = kept {
            gradle::keep(&built, kept);
        }
        let Some(live) = self.live.get() else {
            return Ok(built);
        };
        let first = gradle::copied(&built, &live.join("first"));
        first.map_err(|e| format!("could not copy the Kotlin build: {e}"))
    }

    /// Go by copies of its builds, for [`rebuild`](Self::rebuild)
    /// to replace: they last as long as what this returns.
    ///
    /// # Errors
    /// When there is nowhere to put them.
    pub(crate) fn go_live(&self) -> Result<Copies, String> {
        let dir = self.dir.join("copies");
        let copies = Copies::within(&dir).map_err(|e| format!("copy builds to `{dir}`: {e}"))?;
        let live = copies.path().to_owned();
        self.live.set(live).expect("before the first build");
        Ok(copies)
    }

    /// The Gradle build's directory.
    pub(crate) fn project(&self) -> &Utf8Path {
        &self.kotlin.project
    }

    /// Build it again for the `watcher`, for [`swap`](Self::swap)
    /// to draw if anything changed or it is `by_hand`,
    /// with a copy to be `kept` as by [`build`](Self::build).
    pub(crate) fn rebuild(
        &self,
        kept: Option<&Utf8Path>,
        hot: &Rebuilds,
        watcher: &HotWatcher,
        by_hand: bool,
    ) {
        hot.set(HotPhase::Building {
            since: Instant::now(),
        });
        let live = self.live.get().expect("only a live one is built again");
        let built = self.run_gradle(Some(watcher), |built| Aside::of(&built, live));
        // Stopped with the window, which is no failure to tell.
        if !watcher.going() {
            return;
        }
        let failed = |failure| hot.set(HotPhase::Failed(Arc::new(failure)));
        let taken = match built {
            Ok(aside) => aside.and_then(|aside| {
                if let Some(kept) = kept {
                    gradle::keep(&aside.built, kept);
                }
                self.take_up(aside, hot, by_hand)
            }),
            Err(why) => {
                anstream::eprintln!("gallery: {}", why.why);
                return failed(BuildFailure::told(why.told()));
            }
        };
        if let Err(e) = taken {
            // `cargo clean` takes gallery's executable too,
            // and a restart opens the window with that.
            let why = if live.is_dir() {
                format!("could not copy or compare the Kotlin build: {e}")
            } else {
                format!(
                    "`{live}` was deleted, as by `cargo clean`: close gallery and start it again"
                )
            };
            anstream::eprintln!("gallery: {why}");
            failed(BuildFailure::not_loaded(why));
        }
    }

    fn take_up(&self, aside: Aside, hot: &Rebuilds, by_hand: bool) -> std::io::Result<()> {
        let built = &aside.built;
        // Held to the end, so that no swap of an earlier
        // build is told of after what this one came to.
        let mut rebuilt = locked(&self.rebuilt);
        rebuilt.next = None;
        let restart = |why: &str| {
            hot.needs_restart(why);
            Ok(())
        };
        let Ok(first) = self.built() else {
            return restart("Gallery started without a build of the module");
        };
        if let Some(why) = built.needs_restart(first)? {
            return restart(&why);
        }
        let drawn = rebuilt.drawn.as_ref().unwrap_or(first);
        if !by_hand && built.is_same(drawn)? {
            hot.unchanged();
            return Ok(());
        }
        rebuilt.next = Some((aside, SystemTime::now()));
        hot.swapping();
        Ok(())
    }

    /// Have Kotlin draw the last build from now on;
    /// whether it is a new one, for which every stage
    /// of the one before is to be dropped.
    pub(crate) fn swap(&self, hot: &Rebuilds) -> bool {
        // It always starts on the first build.
        let vm = match self.vm.get() {
            Some(Ok(vm)) => vm,
            None if self.starting.load(Ordering::Relaxed) => return false,
            // Nothing of the module is on screen,
            // and may not be for as long as the window is open.
            _ => {
                hot.give_up(Duration::ZERO);
                return false;
            }
        };
        // While a build is taken up or Kotlin warms up,
        // a later frame will do.
        let (Some(mut rebuilt), Some(turn)) = (unless_held(&self.rebuilt), unless_held(&self.turn))
        else {
            return false;
        };
        let Some((next, at)) = rebuilt.next.take() else {
            return false;
        };
        let reload = Request::Reload(next.built.classes());
        let reloaded = self.handle(vm, &reload, None, &turn);
        drop(turn);
        if let Err(failure) = reloaded {
            let why = failure.stack.unwrap_or(failure.message);
            let why = format!("The rebuilt composables can't be loaded: {why}");
            anstream::eprintln!("gallery: {why}");
            hot.not_loaded(why);
            return false;
        }
        // What a stage left running may still load a class of it.
        rebuilt.drawn = Some(next.stay());
        hot.swapped(at);
        true
    }

    /// Have Kotlin answer `request`, as [`ask`](Host::ask) does,
    /// in the caller's `_turn`.
    fn handle(
        &self,
        vm: &JavaVM,
        request: &Request,
        memory: Option<&mut [u8]>,
        _turn: &MutexGuard<'_, ()>,
    ) -> Result<Reply, Failure> {
        // These run none of the catalog's code, and a class
        // that is loading as it is stopped would stay broken.
        let watched = !matches!(request, Request::WarmUp | Request::Reload(_));
        let request = serde_json::to_vec(request).expect("a message is always JSON");
        let memory = memory.map_or(0, |memory| memory.as_mut_ptr() as i64);
        let handle = || {
            call(vm, |env, host| {
                let request = env.byte_array_from_slice(&request)?;
                env.call_static_method(
                    host,
                    jni_str!("handle"),
                    jni_sig!("([BJ)[B"),
                    &[JValue::Object(&request), JValue::Long(memory)],
                )?
                .l()
            })
        };
        match self.watchdog.get().filter(|_| watched) {
            Some(watchdog) => watchdog.watching(vm, handle),
            None => handle(),
        }
    }

    fn vm(&self) -> Result<&JavaVM, String> {
        let vm = self.vm.get_or_init(|| self.start());
        vm.as_ref().map_err(Clone::clone)
    }

    fn start(&self) -> Result<JavaVM, String> {
        self.starting.store(true, Ordering::Relaxed);
        let built = self.built()?;
        let refused = |e: std::env::JoinPathsError| format!("Kotlin's classpath: {e}");
        let classpath = std::env::join_paths(&built.classpath).map_err(refused)?;
        let Classes { own, facades } = built.classes();
        let own = std::env::join_paths(own).map_err(refused)?;
        let report = crate::crash::jvm_report();
        // The JVM puts its process's id for `%p`.
        let report = report.unwrap_or_else(|| self.dir.join("crash-%p.log").into());
        let mut options = InitArgsBuilder::new().version(JNIVersion::V1_8);
        for option in &self.kotlin.jvm_args {
            options = options.option(option);
        }
        // After the catalog's, since the JVM keeps
        // the last of two that disagree.
        for option in [
            // Without it a Ctrl-C ends the process
            // inside the JVM, ahead of gallery's own handler.
            "-Xrs".to_owned(),
            "-Djava.awt.headless=true".to_owned(),
            // Skiko loads a native library,
            // which Java 24 and later otherwise warn of.
            "--enable-native-access=ALL-UNNAMED".to_owned(),
            format!("-Dskiko.data.path={}", self.dir.join("skiko")),
            format!("-Dgallery.own={}", own.to_string_lossy()),
            format!("-Dgallery.facades={}", facades.join(",")),
            format!("-Djava.class.path={}", classpath.to_string_lossy()),
            format!("-XX:ErrorFile={}", report.display()),
        ] {
            options = options.option(option);
        }
        let options = options
            .build()
            .map_err(|e| format!("[kotlin] jvm_args: {e}"))?;
        let _starting = crate::crash::Starting::tell();
        // Rust's own handler, there to tell a stack overflow.
        // The JVM hands it a crash before writing its report,
        // and the process then ends there.
        for signal in [libc::SIGSEGV, libc::SIGBUS] {
            // SAFETY: the default takes no function of ours.
            unsafe { libc::signal(signal, libc::SIG_DFL) };
        }
        let vm = JavaVM::with_libjvm(options, || Ok(self.library.as_str()))
            .map_err(|e| format!("start the JVM of `{}`: {e}", self.jdk))?;
        crate::crash::jvm_runs();

        let fonts = egui::FontDefinitions::default();
        let mono = &fonts.font_data["Hack"].font;
        call(&vm, |env, host| {
            let wake = const {
                native_method! {
                    static fn wake(),
                }
            };
            // SAFETY: `wake` is a static method of the class,
            // and the macro matched the function to it.
            unsafe { env.register_native_methods(host, &[wake]) }?;
            let sans = env.byte_array_from_slice(crate::fonts::NOTO_SANS)?;
            let mono = env.byte_array_from_slice((**mono).as_ref())?;
            env.call_static_method(
                host,
                jni_str!("start"),
                jni_sig!("([B[B)[B"),
                &[JValue::Object(&sans), JValue::Object(&mono)],
            )?
            .l()
        })
        .map_err(|failure| failure.message)?;
        if self.kotlin.hang > 0 {
            let hang = Duration::from_secs(self.kotlin.hang.into());
            _ = self.watchdog.set(Watchdog::over(&vm, hang));
        }
        Ok(vm)
    }

    pub(super) fn about(&self) -> About {
        let jvm = match self.vm.get() {
            None => Jvm::NotYet,
            Some(Err(_)) => Jvm::Failed,
            Some(Ok(vm)) => Jvm::Running(vm.attach_current_thread(running).ok()),
        };
        let lent = locked(&self.lent);
        About {
            jdk: self.jdk.clone(),
            compose: self.built().map(|built| built.compose.clone()).ok(),
            draws_on: match lent.first() {
                Some((_, Ok(device))) => Some(device.shown()),
                _ => self.on_cpu.get().map(|()| "the CPU".to_owned()),
            },
            jvm,
        }
    }

    /// Have Skia take up what gallery is `drawing` with;
    /// the device that is on.
    fn lend(&self, context: u32, drawing: Drawing<'_>) -> Result<Device, String> {
        let vm = self.vm()?;
        let mut given = vec![JValue::Int(context.cast_signed())];
        let (method, signature) = match drawing {
            Drawing::Gl(loader) => {
                // Skia calls it for as long as the context
                // lasts, which is as long as the process.
                let lent: *mut GlLoader = Box::into_raw(Box::new(loader.clone()));
                given.extend([
                    JValue::Long(lent as i64),
                    JValue::Long(resolve as *const () as i64),
                ]);
                (jni_str!("lendGl"), jni_sig!("(IJJ)[B"))
            }
            Drawing::Wgpu(state) => {
                let unshared = |why| self.unshared.get().cloned().unwrap_or(why);
                given.extend(vulkan::handles(state).map_err(unshared)?);
                (jni_str!("lendVulkan"), jni_sig!("(IJJJJIJJ)[B"))
            }
        };
        let device = Device::of(drawing);
        let _turn = locked(&self.turn);
        call(vm, |env, host| {
            env.call_static_method(host, method, signature, &given)?.l()
        })
        .map_err(|failure| format!("Skia can't draw on {}: {}", device.name, failure.message))
        .map(|_| device)
    }
}

impl Host for Catalog {
    fn ask(&self, request: &Request, memory: Option<&mut [u8]>) -> Result<Reply, Failure> {
        // A stage that was never composed has nothing
        // to forget, and no JVM to start for it.
        if matches!(request, Request::Forget(_)) && !matches!(self.vm.get(), Some(Ok(_))) {
            return Ok(Reply::Done);
        }
        let vm = self.vm().map_err(refused)?;
        self.handle(vm, request, memory, &locked(&self.turn))
    }

    fn open(&self) -> u32 {
        self.opened.fetch_add(1, Ordering::Relaxed)
    }

    fn skia(&self, drawing: Option<Drawing<'_>>) -> Option<u32> {
        let on_cpu = |why: &str| {
            let say = || anstream::eprintln!("gallery: Compose draws on the CPU: {why}");
            self.on_cpu.get_or_init(say);
            None
        };
        let Some(drawing) = drawing else {
            return on_cpu("gallery has no GPU to lend it");
        };
        let mut lent = locked(&self.lent);
        let known = lent.iter().position(|(lent, _)| lent.is(drawing));
        let at = known.unwrap_or(lent.len());
        let context = u32::try_from(at).ok()?;
        if known.is_none() {
            let taken = self.lend(context, drawing).inspect(|device| {
                if at == 0
                    && let Ok(built) = self.built()
                {
                    let in_window = self.in_window.get().is_some();
                    anstream::eprintln!("{}", device.told(&built.compose, in_window));
                }
            });
            lent.push((drawing.into(), taken));
        }
        match &lent[at].1 {
            Ok(_) => Some(context),
            Err(why) => on_cpu(why),
        }
    }
}

fn renderer(loader: &GlLoader) -> String {
    // SAFETY: the context the loader is of is current, being drawn with.
    unsafe {
        let gl = glow::Context::from_loader_function_cstr(|symbol| loader(symbol));
        gl.get_parameter_string(glow::RENDERER)
    }
}

/// Skia's `GrGLGetProc`, over a loader lent with [`Catalog::lend`].
extern "C" fn resolve(loader: *mut c_void, symbol: *const c_char) -> *const c_void {
    // SAFETY: `loader` is the box `lend` leaked,
    // and Skia names a symbol with a C string.
    let (loader, symbol) = unsafe { (&*loader.cast::<GlLoader>(), CStr::from_ptr(symbol)) };
    loader(symbol)
}

/// The version of the JVM and its heap, in use and at most.
fn running(env: &mut Env<'_>) -> jni::errors::Result<Running> {
    let runtime = env.find_class(jni_str!("java/lang/Runtime"))?;
    let version = jni_sig!("()Ljava/lang/Runtime$Version;");
    let version = env.call_static_method(&runtime, jni_str!("version"), version, &[])?;
    let text = jni_sig!("()Ljava/lang/String;");
    let version = env.call_method(version.l()?, jni_str!("toString"), text, &[])?;
    let version = env.cast_local::<JString>(version.l()?)?.to_string();
    let current = jni_sig!("()Ljava/lang/Runtime;");
    let current = env.call_static_method(&runtime, jni_str!("getRuntime"), current, &[])?;
    let current = current.l()?;
    let mut bytes = |of| env.call_method(&current, of, jni_sig!("()J"), &[])?.j();
    let (total, free) = (
        bytes(jni_str!("totalMemory"))?,
        bytes(jni_str!("freeMemory"))?,
    );
    Ok(Running {
        version,
        used: total - free,
        most: bytes(jni_str!("maxMemory"))?,
    })
}

/// `gallery.host.Host.wake`: a stage has changed since it was drawn.
fn wake<'local>(_env: &mut Env<'local>, _host: JClass<'local>) -> jni::errors::Result<()> {
    let redraw = locked(&REDRAW).clone();
    if let Some(redraw) = redraw {
        redraw();
    }
    Ok(())
}

/// Call a function of `Host.kt`,
/// all of which answer with a [`Reply`].
fn call(
    vm: &JavaVM,
    function: impl for<'local> FnOnce(
        &mut Env<'local>,
        &JClass<'local>,
    ) -> jni::errors::Result<jni::objects::JObject<'local>>,
) -> Result<Reply, Failure> {
    let reply = vm
        .attach_current_thread(|env| -> jni::errors::Result<Vec<u8>> {
            let host = env.find_class(jni_str!("gallery/host/Host"))?;
            let reply = function(env, &host)?;
            let reply = env.cast_local::<JByteArray>(reply)?;
            env.convert_byte_array(&reply)
        })
        .map_err(|e| refused(format!("call Kotlin: {e}")))?;
    match serde_json::from_slice(&reply) {
        Ok(Reply::Failed(failure)) => Err(failure),
        Ok(reply) => Ok(reply),
        Err(e) => Err(refused(format!("Kotlin's answer: {e}"))),
    }
}

#[cfg(all(test, not(target_vendor = "apple")))]
mod tests {
    use std::{
        fs::{self, File, Permissions},
        os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
        process::Command,
    };

    use eframe::egui_wgpu::RendererOptions;
    use egui_kittest::wgpu::{create_render_state, default_wgpu_setup};

    use super::*;
    use crate::{crash, watch::HotStatus};

    #[test]
    fn two_devices_are_lent_apart() {
        let open = || {
            let setup = vulkan::open_locked(&default_wgpu_setup()).unwrap();
            create_render_state(setup.into(), RendererOptions::PREDICTABLE)
        };
        let (one, other) = (open(), open());
        assert_eq!(one.device, other.device, "wgpu tells them apart by now");
        let lent = Lent::from(Drawing::Wgpu(&one));
        assert!(lent.is(Drawing::Wgpu(&one)));
        assert!(!lent.is(Drawing::Wgpu(&other)));
    }

    /// A catalog of a module in `dir`,
    /// with `gradle` standing in for Gradle.
    fn catalog(dir: &Utf8Path, library: Utf8PathBuf, gradle: Utf8PathBuf) -> Catalog {
        let kotlin = toml::toml! {
            project = "ui"
            module = ":catalog"
            jdk.path = "jdk"
            gradle.path = "gradle"
        };
        let runtimes = Runtimes {
            jdk: dir.to_owned(),
            gradle,
            library,
        };
        Catalog::new(kotlin.try_into().unwrap(), runtimes, dir.to_owned())
    }

    /// A build of nothing.
    const EMPTY: &str =
        r#"{"classpath": [], "own": [], "facades": [], "compose": "1.13.0", "resources": {}}"#;

    /// Stands in for Gradle: reports what is in the
    /// file `next` of `root`, or fails if there is none.
    fn reporting(root: &Utf8Path) -> Utf8PathBuf {
        let gradle = root.join("gradle");
        let script = indoc::formatdoc! {r#"
            #!/bin/sh
            for arg; do case "$arg" in -Pgallery.report=*) report="${{arg#*=}}"; esac; done
            [ -f {root}/next ] || {{ echo 'e: Dial.kt:3:5'; exit 1; }}
            cp {root}/next "$report"
        "#};
        fs::write(&gradle, script).unwrap();
        fs::set_permissions(&gradle, Permissions::from_mode(0o755)).unwrap();
        gradle
    }

    #[test]
    fn gradles_daemon_soon_stops_unless_the_run_is_hot_or_a_project_says_when() {
        let asks = |hot: bool, properties: &str| {
            let scratch = tempfile::tempdir().unwrap();
            let root = Utf8PathBuf::from_path_buf(scratch.path().to_owned()).unwrap();
            let gradle = reporting(&root);
            let script = fs::read_to_string(&gradle).unwrap();
            let kept = format!("#!/bin/sh\necho \"$@\" >{root}/asked");
            fs::write(&gradle, script.replacen("#!/bin/sh", &kept, 1)).unwrap();
            fs::write(root.join("next"), EMPTY).unwrap();
            fs::write(root.join("gradle.properties"), properties).unwrap();
            let mut catalog = catalog(&root.join("built"), root.join("no-jvm"), gradle);
            catalog.kotlin.project.clone_from(&root);
            let _copies = hot.then(|| catalog.go_live().unwrap());
            catalog.build(None).unwrap();
            let asked = fs::read_to_string(root.join("asked")).unwrap();
            asked.contains("-Dorg.gradle.daemon.idletimeout=600000")
        };
        let nowhere = Utf8Path::new("/nonexistent");
        let own = gradle::sets_idle_time(nowhere, |name| std::env::var(name).ok());
        assert_eq!(
            asks(false, ""),
            !own,
            "unless this machine's Gradle has one"
        );
        assert!(!asks(true, ""), "the next save may be an hour away");
        assert!(!asks(false, "org.gradle.daemon.idletimeout=5000"));
    }

    #[test]
    fn the_cpu_is_not_told_as_a_gpu() {
        let told = |name: &str, in_window| Device::of_gl(name.to_owned()).told("1.13.0", in_window);
        let nvidia = "gallery: Compose 1.13.0 draws on the GPU: NVIDIA GeForce RTX 4090/PCIe/SSE2";
        for in_window in [true, false] {
            assert_eq!(told("NVIDIA GeForce RTX 4090/PCIe/SSE2", in_window), nvidia);
        }
        let mesa = "gallery: Compose 1.13.0 draws on the CPU, through llvmpipe (LLVM 23.1.7)";
        assert_eq!(told("llvmpipe (LLVM 23.1.7)", false), mesa);
        let asks = format!("{mesa}; is there a graphics driver that it can find?");
        assert_eq!(told("llvmpipe (LLVM 23.1.7)", true), asks);
    }

    #[test]
    fn a_rebuild_comes_to_a_swap_only_where_one_shows_what_changed() {
        let scratch = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(scratch.path().to_owned()).unwrap();
        let classes = root.join("classes");
        fs::create_dir_all(classes.join("gallery/host")).unwrap();
        let gradle = reporting(&root);
        let comes_to = |compose: &str, library: &str, icon: &str| {
            let built = serde_json::json!({
                "classpath": [classes, library],
                "own": [classes],
                "facades": ["demo.DialKt"],
                "compose": compose,
                "resources": { "composeResources/icon.svg": icon },
            });
            fs::write(root.join("next"), built.to_string()).unwrap();
        };
        let dial = |code: &str| fs::write(classes.join("Dial.class"), code).unwrap();
        let host = classes.join("gallery/host/Host.class");

        let dir = root.join("built");
        let catalog = catalog(&dir, root.join("no-jvm"), gradle);
        let copies = catalog.go_live().unwrap();
        let live = || {
            let dirs = copies.path().read_dir_utf8().unwrap().flatten();
            dirs.filter(|entry| entry.path().is_dir()).count()
        };
        let hot = HotStatus::new();
        let (kotlin, watcher) = (&hot.kotlin, HotWatcher::default());
        let rebuild = |by_hand| {
            catalog.rebuild(None, kotlin, &watcher, by_hand);
            let next = locked(&catalog.rebuilt);
            let next = next.next.as_ref();
            let built = next.map(|(aside, _)| aside.built.classpath[0].join("Dial.class"));
            built.map(|dial| fs::read_to_string(dial).unwrap())
        };
        let told = || {
            let failures = hot.failures();
            let failure = failures.first().map(|failure| &failure.messages[0].text);
            failure.cloned().unwrap_or_default()
        };
        let swaps = |code: &str| {
            assert_eq!(rebuild(false).as_deref(), Some(code));
            assert!(matches!(kotlin.phase(), HotPhase::Swapping { .. }));
            assert_eq!(told(), "");
        };

        let compose = root.join("compose.jar");
        fs::write(&compose, "a library").unwrap();
        let as_it_was = || comes_to("1.13.0", compose.as_str(), "round");
        as_it_was();
        dial("one");
        fs::write(&host, "gallery's").unwrap();
        catalog.build(None).unwrap();
        dial("two");
        let first = &catalog.built().unwrap().classpath[0];
        assert!(
            first.starts_with(copies.path()),
            "the JVM reads from `{first}`"
        );
        let first = fs::read_to_string(first.join("Dial.class")).unwrap();
        assert_eq!(first, "one", "which no later build writes over");

        swaps("two");
        assert_eq!(live(), 2);
        dial("three");
        swaps("three");
        assert_eq!(live(), 2, "`two` is deleted");

        dial("one");
        assert_eq!(rebuild(false), None, "it is what is drawn");
        assert_eq!(kotlin.phase(), HotPhase::Watching);
        assert_eq!(rebuild(true).as_deref(), Some("one"), "asked for by hand");

        let restarts = |why: &str| {
            assert_eq!(rebuild(false), None);
            assert!(hot.failures()[0].needs_restart());
            assert!(told().contains(why), "{}", told());
        };
        comes_to("1.14.0", compose.as_str(), "round");
        restarts("Compose is now 1.14.0");
        comes_to("1.13.0", "/other.jar", "round");
        restarts("libraries changed");
        comes_to("1.13.0", compose.as_str(), "square");
        restarts("resources changed");
        as_it_was();
        fs::write(&host, "another gallery's").unwrap();
        restarts("Gallery's own");
        fs::write(&host, "gallery's").unwrap();
        assert_eq!(rebuild(false), None);
        assert_eq!(told(), "", "it is as it was");

        fs::remove_file(&host).unwrap();
        restarts("Gallery's own");
        fs::write(&host, "gallery's").unwrap();
        dial("four");
        swaps("four");
        assert_eq!(live(), 2, "no copy is left of what wasn't drawn");
        fs::remove_file(root.join("next")).unwrap();
        assert_eq!(rebuild(false).as_deref(), Some("four"), "still to be drawn");
        assert!(matches!(kotlin.phase(), HotPhase::Failed(_)));
        assert!(told().starts_with("e: Dial.kt:3:5"), "{}", told());
        assert!(!catalog.swap(kotlin), "no JVM runs to draw it");

        as_it_was();
        fs::write(&compose, "another by the same name").unwrap();
        restarts("libraries changed");

        fs::remove_dir_all(copies.path()).unwrap();
        assert_eq!(rebuild(false), None);
        assert!(told().contains("start it again"), "{}", told());
    }

    /// Standing in for Gradle is a script that compiles
    /// a library and then either the module or an error.
    #[test]
    fn a_build_that_fails_half_way_leaves_the_one_kept_before_it() {
        let scratch = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(scratch.path().to_owned()).unwrap();
        let script = root.join("gradle");
        let build = |name: &str, compiles: &str| {
            let text = indoc::formatdoc! {r#"
                #!/bin/sh
                for arg; do case "$arg" in -Pgallery.report=*) report="${{arg#*=}}"; esac; done
                mkdir -p {root}/classes/main/demo
                echo {name} > {root}/lib.jar
                {compiles}
                echo {name} > {root}/classes/main/demo/DialKt.class
                echo '{{"classpath":["{root}/classes/main","{root}/lib.jar","/compose.jar"],
                    "own":["{root}/lib.jar","{root}/classes/main"],
                    "facades":["{name}"],"compose":"1.13.0","resources":{{}}}}' > "$report"
            "#};
            fs::write(&script, text).unwrap();
            fs::set_permissions(&script, Permissions::from_mode(0o755)).unwrap();
            // A directory for each, as one test run otherwise builds once.
            let catalog = catalog(&root.join(name), root.join("no-jvm"), script.clone());
            let failure = catalog.build_again(&root.join("kept")).err();
            (catalog.built().cloned(), failure)
        };

        let (none, failure) = build("never", "exit 1");
        let why = none.expect_err("nothing was kept yet");
        assert!(why.starts_with("Gradle failed to build"), "{why}");
        assert_eq!(failure, Some(why), "a stage says what the window does");
        let (first, failure) = build("first", "");
        assert_eq!(failure, None);
        assert_eq!(first.unwrap().facades, ["first"]);

        let error = "echo 'e: Dial.kt:3:5'; echo 'FAILURE' >&2; exit 1";
        let (last, failure) = build("second", error);
        let said = "e: Dial.kt:3:5\nFAILURE\n\nGradle failed to build `:catalog` of `ui`; \
                    what it said is above";
        assert_eq!(failure.as_deref(), Some(said));
        let last = last.expect("the build before it");
        assert_eq!(last.facades, ["first"]);
        let [classes, library, compose] = last.classpath.as_slice() else {
            panic!("as long as it was: {:?}", last.classpath);
        };
        let read = |path| fs::read_to_string(path).unwrap();
        assert_eq!(read(classes.join("demo/DialKt.class")), "first\n");
        assert_eq!(read(library.clone()), "first\n", "though it was built anew");
        assert_eq!(compose, "/compose.jar", "a download stays where it is");
    }

    #[test]
    fn a_build_is_copied_before_another_gallery_can_build_over_it() {
        let scratch = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(scratch.path().to_owned()).unwrap();
        fs::write(root.join("next"), EMPTY).unwrap();
        let catalog = catalog(&root, root.join("no-jvm"), reporting(&root));
        let lock = File::create(root.join("lock")).unwrap();
        let held = catalog.run_gradle(None, |_| lock.try_lock().is_err());
        assert!(held.unwrap());
        assert!(lock.try_lock().is_ok(), "and no longer");
    }

    #[test]
    fn a_module_there_was_no_build_of_at_first_is_drawn_after_a_restart() {
        // `first` is a file where the copy would go.
        for (next, first, why) in [
            (false, false, "Gradle failed"),
            (true, true, "could not copy"),
        ] {
            let scratch = tempfile::tempdir().unwrap();
            let root = Utf8PathBuf::from_path_buf(scratch.path().to_owned()).unwrap();
            let catalog = catalog(&root, root.join("no-jvm"), reporting(&root));
            let copies = catalog.go_live().unwrap();
            if next {
                fs::write(root.join("next"), EMPTY).unwrap();
            }
            if first {
                fs::write(copies.path().join("first"), "").unwrap();
            }
            let failure = catalog.build_again(&root.join("kept")).unwrap_err();
            assert!(failure.contains(why), "{failure}");

            fs::write(root.join("next"), EMPTY).unwrap();
            let hot = HotStatus::new();
            catalog.rebuild(None, &hot.kotlin, &HotWatcher::default(), false);
            let failures = hot.failures();
            assert!(failures[0].needs_restart());
            let told = &failures[0].messages[0].text;
            assert!(told.starts_with("Gallery started without"), "{told}");
        }
    }

    #[test]
    fn closing_the_window_ends_its_build_or_its_wait_for_anothers() {
        let scratch = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(scratch.path().to_owned()).unwrap();
        let gradle = root.join("gradle");
        fs::write(&gradle, "#!/bin/sh\ntouch \"$0.runs\"; sleep 60").unwrap();
        fs::set_permissions(&gradle, Permissions::from_mode(0o755)).unwrap();
        let catalog = catalog(&root, root.join("no-jvm"), gradle);
        let _copies = catalog.go_live().unwrap();
        let stopped_once = |ready: &dyn Fn(Instant) -> bool| {
            let (hot, watcher) = (HotStatus::new(), HotWatcher::default());
            let began = Instant::now();
            std::thread::scope(|scope| {
                let build = scope.spawn(|| catalog.rebuild(None, &hot.kotlin, &watcher, false));
                while !ready(began) {
                    assert!(began.elapsed() < Duration::from_secs(30), "it never began");
                    std::thread::sleep(Duration::from_millis(5));
                }
                watcher.stop();
                build.join().unwrap();
            });
            assert!(began.elapsed() < Duration::from_secs(30), "waited out");
            assert!(hot.failures().is_empty(), "it is no failure");
        };
        let runs = root.join("gradle.runs");
        stopped_once(&|_| runs.is_file());

        fs::remove_file(&runs).unwrap();
        let anothers = File::create(root.join("lock")).unwrap();
        anothers.lock().unwrap();
        // Let go in the end, for one that waits it out to fail.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(40));
            drop(anothers);
        });
        // Long after it first asked for the lock.
        stopped_once(&|began| began.elapsed() > Duration::from_millis(300));
        assert!(!runs.exists(), "it wasn't its turn");
    }

    #[test]
    fn a_start_leaves_word_and_the_popup_says_that_it_failed() {
        let dir = tempfile::tempdir().unwrap();
        crash::share(dir.path());
        let dir = Utf8PathBuf::from_path_buf(dir.path().to_owned()).unwrap();
        // Opening a pipe takes until someone writes to it.
        let library = dir.join("libjvm.so");
        let made = Command::new("mkfifo").arg(&library).status();
        assert!(made.unwrap().success());
        let catalog = catalog(&dir, library.clone(), dir.clone());
        let built = serde_json::from_str(EMPTY).unwrap();
        assert!(catalog.built.set(Ok(built)).is_ok());
        let hot = HotStatus::new();
        let still_waits = || {
            hot.kotlin.swapping();
            assert!(!catalog.swap(&hot.kotlin));
            hot.settle();
            matches!(hot.kotlin.phase(), HotPhase::Swapping { .. })
        };
        assert!(!still_waits(), "for what may never start");

        std::thread::scope(|scope| {
            let start = scope.spawn(|| catalog.vm().is_ok());
            let library = loop {
                let mut pipe = File::options();
                pipe.write(true).custom_flags(libc::O_NONBLOCK);
                match pipe.open(&library) {
                    Ok(pipe) => break pipe,
                    Err(_) => assert!(!start.is_finished(), "it never opened the library"),
                }
            };
            assert!(crash::Starting::tell().is_none(), "word is left");
            assert!(matches!(catalog.about().jvm, Jvm::NotYet));
            assert!(still_waits(), "for the JVM that starts");
            drop(library);
            assert!(!start.join().unwrap(), "an empty library");
        });
        assert!(!still_waits(), "for a JVM that didn't start");
        assert!(crash::Starting::tell().is_some(), "it is taken back");
        assert!(matches!(catalog.about().jvm, Jvm::Failed));
    }
}
