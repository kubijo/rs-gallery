//! The one JVM of the process:
//! started for the first call that needs it,
//! and every call into it.

use std::{
    ffi::{CStr, c_char, c_void},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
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
    gradle::{self, Built},
    mark::{About, Jvm, Running},
    refused,
    runtimes::find,
    vulkan,
    watchdog::Watchdog,
    wire::{Failure, Reply, Request},
};
use crate::GlLoader;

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
    built: OnceLock<Result<Built, String>>,
    vm: OnceLock<Result<JavaVM, String>>,
    /// Empty when `[kotlin] hang` is 0.
    watchdog: OnceLock<Arc<Watchdog>>,
    /// Compose is not concurrent, but called from several threads:
    /// the window's and the one Kotlin starts on, or each test's.
    turn: Mutex<()>,
    /// What Skia was lent to draw with, each by its place here,
    /// with its GPU or the reason for one it could not take.
    lent: Mutex<Vec<(Lent, Result<String, String>)>>,
    /// Why wgpu had to be opened in a way
    /// that Skia can't share, if it had to.
    pub(super) unshared: OnceLock<String>,
    /// Set once a stage was drawn on the CPU.
    on_cpu: OnceLock<()>,
    opened: AtomicU32,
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

impl Catalog {
    fn new(kotlin: gallery_build::Kotlin, runtimes: Runtimes, dir: Utf8PathBuf) -> Self {
        Self {
            kotlin,
            jdk: runtimes.jdk,
            gradle: runtimes.gradle,
            library: runtimes.library,
            dir,
            built: OnceLock::new(),
            vm: OnceLock::new(),
            watchdog: OnceLock::new(),
            turn: Mutex::new(()),
            lent: Mutex::new(Vec::new()),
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
        let built = self.built()?;
        if let Some(kept) = kept {
            gradle::keep(built, kept);
        }
        Ok(())
    }

    /// As [`build`](Self::build), going on with the build
    /// `kept` before when there is no new one.
    ///
    /// # Errors
    /// As [`gradle::build`], with all Gradle said.
    pub(crate) fn build_again(&self, kept: &Utf8Path) -> Result<(), String> {
        let (built, failure) = gradle::or_kept(self.run_gradle(), kept);
        _ = self.built.set(built);
        failure.map_or(Ok(()), Err)
    }

    fn run_gradle(&self) -> Result<Built, gradle::Failed> {
        gradle::build(&self.kotlin, &self.jdk, &self.gradle, &self.dir)
    }

    fn built(&self) -> Result<&Built, String> {
        let built = self
            .built
            .get_or_init(|| self.run_gradle().map_err(|failed| failed.why));
        built.as_ref().map_err(Clone::clone)
    }

    fn vm(&self) -> Result<&JavaVM, String> {
        let vm = self.vm.get_or_init(|| self.start());
        vm.as_ref().map_err(Clone::clone)
    }

    fn start(&self) -> Result<JavaVM, String> {
        let built = self.built()?;
        let classpath = std::env::join_paths(&built.classpath)
            .map_err(|e| format!("Kotlin's classpath: {e}"))?;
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
            format!("-Dgallery.facades={}", built.facades.join(",")),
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
                Some((_, Ok(gpu))) => Some(gpu.clone()),
                _ => self.on_cpu.get().map(|()| "the CPU".to_owned()),
            },
            jvm,
        }
    }

    /// Have Skia take up what gallery is `drawing` with;
    /// the GPU that is on.
    fn lend(&self, context: u32, drawing: Drawing<'_>) -> Result<String, String> {
        let vm = self.vm()?;
        let mut given = vec![JValue::Int(context.cast_signed())];
        let (method, signature, gpu) = match drawing {
            Drawing::Gl(loader) => {
                // Skia calls it for as long as the context
                // lasts, which is as long as the process.
                let lent: *mut GlLoader = Box::into_raw(Box::new(loader.clone()));
                given.extend([
                    JValue::Long(lent as i64),
                    JValue::Long(resolve as *const () as i64),
                ]);
                (jni_str!("lendGl"), jni_sig!("(IJJ)[B"), renderer(loader))
            }
            Drawing::Wgpu(state) => {
                let unshared = |why| self.unshared.get().cloned().unwrap_or(why);
                given.extend(vulkan::handles(state).map_err(unshared)?);
                let gpu = state.adapter.get_info().name;
                (jni_str!("lendVulkan"), jni_sig!("(IJJJJIJJ)[B"), gpu)
            }
        };
        let _turn = locked(&self.turn);
        call(vm, |env, host| {
            env.call_static_method(host, method, signature, &given)?.l()
        })
        .map_err(|failure| format!("Skia can't draw on {gpu}: {}", failure.message))
        .map(|_| gpu)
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
        // A warm-up runs none of the catalog's code, and a class
        // that is loading as it is stopped would stay broken.
        let watched = !matches!(request, Request::WarmUp);
        let request = serde_json::to_vec(request).expect("a message is always JSON");
        let memory = memory.map_or(0, |memory| memory.as_mut_ptr() as i64);
        let _turn = locked(&self.turn);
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
            let taken = self.lend(context, drawing).inspect(|gpu| {
                if at == 0
                    && let Ok(built) = self.built()
                {
                    let compose = &built.compose;
                    anstream::eprintln!("gallery: Compose {compose} draws on the GPU: {gpu}");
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
    use std::{fs::File, os::unix::fs::OpenOptionsExt as _, process::Command};

    use eframe::egui_wgpu::RendererOptions;
    use egui_kittest::wgpu::{create_render_state, default_wgpu_setup};

    use super::*;
    use crate::crash;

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

    #[test]
    fn a_start_leaves_word_and_the_popup_says_that_it_failed() {
        let dir = tempfile::tempdir().unwrap();
        crash::share(dir.path());
        let dir = Utf8PathBuf::from_path_buf(dir.path().to_owned()).unwrap();
        // Opening a pipe takes until someone writes to it.
        let library = dir.join("libjvm.so");
        let made = Command::new("mkfifo").arg(&library).status();
        assert!(made.unwrap().success());
        let kotlin = toml::toml! {
            project = "ui"
            module = ":catalog"
            jdk.path = "jdk"
            gradle.path = "gradle"
        };
        let runtimes = Runtimes {
            jdk: dir.clone(),
            gradle: dir.clone(),
            library: library.clone(),
        };
        let catalog = Catalog::new(kotlin.try_into().unwrap(), runtimes, dir);
        let built = r#"{"classpath": [], "own": [], "facades": [], "compose": "1.13.0"}"#;
        let built = serde_json::from_str(built).unwrap();
        assert!(catalog.built.set(Ok(built)).is_ok());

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
            drop(library);
            assert!(!start.join().unwrap(), "an empty library");
        });
        assert!(crash::Starting::tell().is_some(), "it is taken back");
        assert!(matches!(catalog.about().jvm, Jvm::Failed));
    }
}
