//! Schedules a one-shot callback on the macOS main `CFRunLoop` right before AppKit's display
//! cycle and CoreAnimation's implicit transaction commit (`kCFRunLoopBeforeWaiting`, order `-1`).
//!
//! Rune's macOS tray re-applies `NSStatusBarButton::highlight(true)` via `dispatch_async` on the
//! main queue, which runs *after* `kCFRunLoopBeforeWaiting` — allowing one unhighlighted frame
//! to commit right when `NSButtonCell` ends click tracking on mouse-up. Re-applying at negative
//! `BeforeWaiting` order keeps the menu bar button highlighted seamlessly across mouse-up.

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod imp {
    use std::ffi::c_void;
    use std::ptr;

    type CFIndex = isize;
    type CFOptionFlags = usize;
    type CFRunLoopRef = *mut c_void;
    type CFRunLoopObserverRef = *mut c_void;
    type CFRunLoopMode = *const c_void;

    const K_CF_RUN_LOOP_BEFORE_WAITING: CFOptionFlags = 1 << 5;
    /// Runs before order-0 observers, AppKit display flush, and CoreAnimation commit (`2_000_000`).
    const BEFORE_COMMIT_ORDER: CFIndex = -1;

    #[repr(C)]
    struct CFRunLoopObserverContext {
        version: CFIndex,
        info: *mut c_void,
        retain: Option<unsafe extern "C" fn(*const c_void) -> *const c_void>,
        release: Option<unsafe extern "C" fn(*const c_void)>,
        copy_description: Option<unsafe extern "C" fn(*const c_void) -> *const c_void>,
    }

    type CFRunLoopObserverCallBack =
        unsafe extern "C" fn(CFRunLoopObserverRef, CFOptionFlags, *mut c_void);

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopCommonModes: CFRunLoopMode;
        fn CFRunLoopGetMain() -> CFRunLoopRef;
        fn CFRunLoopObserverCreate(
            allocator: *const c_void,
            activities: CFOptionFlags,
            repeats: u8,
            order: CFIndex,
            callout: CFRunLoopObserverCallBack,
            context: *mut CFRunLoopObserverContext,
        ) -> CFRunLoopObserverRef;
        fn CFRunLoopAddObserver(
            rl: CFRunLoopRef,
            observer: CFRunLoopObserverRef,
            mode: CFRunLoopMode,
        );
        fn CFRunLoopRemoveObserver(
            rl: CFRunLoopRef,
            observer: CFRunLoopObserverRef,
            mode: CFRunLoopMode,
        );
        fn CFRunLoopObserverInvalidate(observer: CFRunLoopObserverRef);
        fn CFRelease(cf: *const c_void);
    }

    type Slot = Option<Box<dyn FnOnce()>>;

    unsafe extern "C" fn release_slot(info: *const c_void) {
        if !info.is_null() {
            // SAFETY: `info` was created via `Box::into_raw(Box::new(Some(work)))` and
            // CoreFoundation invokes `release` exactly once when the observer is deallocated.
            unsafe {
                drop(Box::from_raw(info as *mut Slot));
            }
        }
    }

    unsafe extern "C" fn before_waiting_cb(
        observer: CFRunLoopObserverRef,
        _activity: CFOptionFlags,
        info: *mut c_void,
    ) {
        // SAFETY: `info` stays valid until `CFRunLoopObserverInvalidate` releases the last
        // reference; take ownership out of the slot before invalidating the observer.
        let work = if info.is_null() {
            None
        } else {
            unsafe { (*(info as *mut Slot)).take() }
        };

        // SAFETY: main-thread RunLoop observer tearing itself down after one shot.
        unsafe {
            CFRunLoopRemoveObserver(CFRunLoopGetMain(), observer, kCFRunLoopCommonModes);
            CFRunLoopObserverInvalidate(observer);
        }

        if let Some(f) = work {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        }
    }

    /// Disable Rune's speculative background `CGMainDisplayID()` launch thread on macOS.
    ///
    /// On macOS 15, spawning a background thread that opens a SkyLight/WindowServer connection
    /// concurrently with `NSApplication` startup can let the background thread claim the `main`
    /// connection while the main thread gets a `secondary` connection, causing
    /// `_RegisterApplication() err=-50` and WindowServer to drop all mouse clicks on the
    /// `NSStatusItem` (`_compareTimesAndApps: error getting owner of window`).
    ///
    /// Must be called once at process startup before spawning any worker threads.
    pub fn ensure_plain_macos_launch() {
        if std::env::var_os("RUNE_LAUNCH_PLAIN").is_none() {
            // SAFETY: invoked at the very beginning of `main()` while the process is still
            // single-threaded, before any worker threads or Rune/AppKit startup run.
            unsafe {
                std::env::set_var("RUNE_LAUNCH_PLAIN", "1");
            }
        }
    }

    pub fn run_before_next_commit(work: impl FnOnce() + 'static) {
        let slot: Box<Slot> = Box::new(Some(Box::new(work)));
        let info = Box::into_raw(slot) as *mut c_void;
        let mut ctx = CFRunLoopObserverContext {
            version: 0,
            info,
            retain: None,
            release: Some(release_slot),
            copy_description: None,
        };

        // SAFETY: valid C context and callback registered on the main RunLoop; ownership of
        // `observer` is transferred to the RunLoop via `CFRunLoopAddObserver` + `CFRelease`.
        unsafe {
            let observer = CFRunLoopObserverCreate(
                ptr::null(),
                K_CF_RUN_LOOP_BEFORE_WAITING,
                0,
                BEFORE_COMMIT_ORDER,
                before_waiting_cb,
                &mut ctx,
            );
            if observer.is_null() {
                drop(Box::from_raw(info as *mut Slot));
                return;
            }
            CFRunLoopAddObserver(CFRunLoopGetMain(), observer, kCFRunLoopCommonModes);
            CFRelease(observer);
        }
    }
}

#[cfg(target_os = "macos")]
pub use imp::{ensure_plain_macos_launch, run_before_next_commit};

#[cfg(not(target_os = "macos"))]
pub fn ensure_plain_macos_launch() {}

#[cfg(not(target_os = "macos"))]
pub fn run_before_next_commit(_work: impl FnOnce() + 'static) {}
