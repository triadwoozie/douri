//! An LV2 editor (X11 or GtkUI), created only in the plug-in's process.

use super::{feature, Lv2Backend, Ptr};
use crate::controls::Parameters;
use crate::lv2_abi::{ConstPtr, World};
use libloading::Library;
use lv2_sys::{LV2UI_Descriptor, LV2UI_Idle_Interface, LV2UI_Resize, LV2_Feature};
use prowave_ladspa::ControlInfo;
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, c_ulong, c_void, CStr, CString};
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Once;

/// Which kind of UI a plug-in ships: an X11 window it draws in the host's parent window, or
/// a GTK widget it expects in a GtkWindow of the host's making (Calf and its kin).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    X11,
    Gtk,
}

pub(super) struct Metadata {
    pub(super) kind: Kind,
    uri: CString,
    binary: PathBuf,
    bundle: CString,
}

impl Metadata {
    pub(super) fn is_gtk(&self) -> bool {
        self.kind == Kind::Gtk
    }
}

/// `plugin` must belong to `world`.
pub(super) unsafe fn metadata(world: &World, plugin: ConstPtr) -> Option<Metadata> {
    let api = world.api;
    let x11 = world.uri(c"http://lv2plug.in/ns/extensions/ui#X11UI").ok();
    let gtk = world.uri(c"http://lv2plug.in/ns/extensions/ui#GtkUI").ok();
    // SAFETY: the caller provides a valid plugin and this code frees only the owned UI list.
    unsafe {
        let list = NonNull::new((api.plugin_get_uis)(plugin))?;
        let list = list.as_ptr();
        let mut it = (api.uis_begin)(list);
        let mut x11_found = None;
        let mut gtk_found = None;
        while !(api.uis_is_end)(list, it) {
            let ui = (api.uis_get)(list, it);
            it = (api.uis_next)(list, it);
            let capture = || {
                let uri = CString::new(api.text((api.ui_get_uri)(ui))?).ok()?;
                let binary = api.file_uri((api.ui_get_binary_uri)(ui))?.into();
                let mut bundle = api.file_uri((api.ui_get_bundle_uri)(ui))?.into_vec();
                if !bundle.ends_with(b"/") {
                    bundle.push(b'/');
                }
                Some(Metadata {
                    kind: Kind::X11,
                    uri,
                    binary,
                    bundle: CString::new(bundle).ok()?,
                })
            };
            if x11_found.is_none() {
                if let Some(x11) = &x11 {
                    if (api.ui_is_a)(ui, x11.ptr()) {
                        if let Some(metadata) = capture() {
                            x11_found = Some(metadata);
                        }
                    }
                }
            }
            if gtk_found.is_none() {
                if let Some(gtk) = &gtk {
                    if (api.ui_is_a)(ui, gtk.ptr()) {
                        if let Some(mut metadata) = capture() {
                            metadata.kind = Kind::Gtk;
                            gtk_found = Some(metadata);
                        }
                    }
                }
            }
        }
        (api.uis_free)(list);
        // Prefer an X11 UI (it draws in the host's window); a GtkUI is the alternative.
        x11_found.or(gtk_found)
    }
}

/// The GTK functions a GtkUI window needs, resolved from the system GTK libraries at open
/// time (GTK 2 first — Calf's UI links it — then GTK 3). Resolved by hand so this crate
/// needs no link-time GTK dependency; the libraries outlive the window they made.
struct GtkApi {
    _gtk: Library,
    _gobject: Option<Library>,
    window_new: unsafe extern "C" fn(c_int) -> Ptr,
    window_set_title: unsafe extern "C" fn(Ptr, *const c_char),
    window_resize: Option<unsafe extern "C" fn(Ptr, c_int, c_int)>,
    container_add: unsafe extern "C" fn(Ptr, Ptr),
    widget_show_all: unsafe extern "C" fn(Ptr),
    widget_get_mapped: Option<unsafe extern "C" fn(Ptr) -> c_int>,
    widget_destroy: unsafe extern "C" fn(Ptr),
    main_iteration_do: unsafe extern "C" fn(c_int) -> c_int,
    size_request: Option<unsafe extern "C" fn(Ptr, *mut GtkRequisition)>,
    get_preferred_size: Option<unsafe extern "C" fn(Ptr, *mut GtkRequisition, *mut GtkRequisition)>,
    /// `g_signal_connect_data` (the exported form of the `g_signal_connect` macro).
    signal_connect:
        Option<unsafe extern "C" fn(Ptr, *const c_char, Ptr, Ptr, Ptr, c_int) -> c_ulong>,
}

/// GTK's size answer (two ints; the layout is the same in GTK 2 and 3).
#[repr(C)]
#[derive(Default)]
struct GtkRequisition {
    width: c_int,
    height: c_int,
}

/// Whether GTK was initialised in this process, and whether that worked.
static GTK_INIT: Once = Once::new();
static GTK_OK: AtomicBool = AtomicBool::new(false);

impl GtkApi {
    /// Loads GTK and, once per process, initialises it on this (the main) thread.
    fn load() -> Option<GtkApi> {
        // SAFETY: these are standard system library paths; libloading validates the loads.
        let gtk = unsafe { Library::new("libgtk-x11-2.0.so.0") }
            .or_else(|_| unsafe { Library::new("libgtk-3.so.0") })
            .ok()?;
        macro_rules! sym {
            ($name:literal, $ty:ty) => {
                unsafe { gtk.get::<$ty>($name) }.ok().map(|s| *s)
            };
        }
        let init_check = sym!(
            b"gtk_init_check\0",
            unsafe extern "C" fn(*mut c_int, *mut *mut c_char) -> c_int
        )?;
        GTK_INIT.call_once(|| {
            let mut argc: c_int = 0;
            // SAFETY: GTK accepts a null argv when argc is 0; this runs once, on the main thread.
            let ok = unsafe { init_check(&mut argc, ptr::null_mut()) };
            GTK_OK.store(ok != 0, Ordering::Release);
        });
        if !GTK_OK.load(Ordering::Acquire) {
            return None;
        }
        // g_signal_connect_data lives in GObject, which GTK has certainly loaded by now;
        // opening it by name just gets a handle for dlsym. (`g_signal_connect` itself is a
        // macro over this function and is not exported.)
        let gobject = unsafe { Library::new("libgobject-2.0.so.0") }.ok();
        let signal_connect = gobject.as_ref().and_then(|g| {
            // SAFETY: the path is a system library and the symbol type is the C function's.
            unsafe {
                g.get::<unsafe extern "C" fn(Ptr, *const c_char, Ptr, Ptr, Ptr, c_int) -> c_ulong>(
                    b"g_signal_connect_data\0",
                )
                .ok()
                .map(|s| *s)
            }
        });
        // The library handles go last: the other fields resolve symbols through `gtk`.
        Some(GtkApi {
            window_new: sym!(b"gtk_window_new\0", unsafe extern "C" fn(c_int) -> Ptr)?,
            window_set_title: sym!(
                b"gtk_window_set_title\0",
                unsafe extern "C" fn(Ptr, *const c_char)
            )?,
            window_resize: sym!(
                b"gtk_window_resize\0",
                unsafe extern "C" fn(Ptr, c_int, c_int)
            ),
            container_add: sym!(b"gtk_container_add\0", unsafe extern "C" fn(Ptr, Ptr))?,
            widget_show_all: sym!(b"gtk_widget_show_all\0", unsafe extern "C" fn(Ptr))?,
            widget_destroy: sym!(b"gtk_widget_destroy\0", unsafe extern "C" fn(Ptr))?,
            widget_get_mapped: sym!(
                b"gtk_widget_get_mapped\0",
                unsafe extern "C" fn(Ptr) -> c_int
            ),
            main_iteration_do: sym!(
                b"gtk_main_iteration_do\0",
                unsafe extern "C" fn(c_int) -> c_int
            )?,
            size_request: sym!(
                b"gtk_widget_size_request\0",
                unsafe extern "C" fn(Ptr, *mut GtkRequisition)
            ),
            get_preferred_size: sym!(
                b"gtk_widget_get_preferred_size\0",
                unsafe extern "C" fn(Ptr, *mut GtkRequisition, *mut GtkRequisition)
            ),
            signal_connect,
            _gtk: gtk,
            _gobject: gobject,
        })
    }

    /// The size a widget wants: its natural preferred size, else its size request.
    fn wanted_size(&self, widget: Ptr) -> (u32, u32) {
        let size = || {
            if let Some(get) = self.get_preferred_size {
                let (mut min, mut nat) = (GtkRequisition::default(), GtkRequisition::default());
                // SAFETY: `widget` is a live GTK widget and both out parameters are ours.
                unsafe { get(widget, &mut min, &mut nat) };
                let pick = if nat.width > 0 && nat.height > 0 {
                    nat
                } else {
                    min
                };
                return (pick.width, pick.height);
            }
            if let Some(get) = self.size_request {
                let mut req = GtkRequisition::default();
                // SAFETY: as above.
                unsafe { get(widget, &mut req) };
                return (req.width, req.height);
            }
            (0, 0)
        };
        let (w, h) = size();
        (
            if w > 0 { w as u32 } else { 480 },
            if h > 0 { h as u32 } else { 320 },
        )
    }
}

/// The GtkWindow's delete-event: latch the close and answer TRUE so GTK does not destroy the
/// window itself; cleanup destroys it in order (UI cleanup first).
/// # Safety
/// Called by GTK with the window; `data` is the `AtomicBool` owned by the live `GtkLive`.
unsafe extern "C" fn gtk_delete_event(_window: Ptr, _event: Ptr, data: Ptr) -> c_int {
    if !data.is_null() {
        // SAFETY: `data` points at the Box<AtomicBool> stored by the live `LiveUi`.
        unsafe { (*data.cast::<AtomicBool>()).store(true, Ordering::Release) };
    }
    1
}

#[derive(Default)]
pub(super) struct Feedback(AtomicU64);

impl Feedback {
    pub(super) fn take(&self) -> Option<(u32, u32)> {
        let packed = self.0.swap(0, Ordering::Relaxed);
        (packed != 0).then_some(((packed >> 32) as u32, packed as u32))
    }
}

unsafe extern "C" fn resize(controller: Ptr, width: i32, height: i32) -> i32 {
    if controller.is_null() || width <= 0 || height <= 0 {
        return 1;
    }
    // SAFETY: this is the context pointer supplied by `open`, live until UI cleanup.
    let backend = unsafe { &*controller.cast::<Lv2Backend>() };
    backend
        .ui_feedback
        .0
        .store((width as u64) << 32 | height as u64, Ordering::Relaxed);
    0
}

unsafe extern "C" fn write(controller: Ptr, port: u32, size: u32, format: u32, buffer: ConstPtr) {
    if controller.is_null() || buffer.is_null() || format != 0 || size != 4 {
        return;
    }
    // SAFETY: the controller is live until cleanup; protocol 0 uses a single float.
    let (backend, value) = unsafe {
        (
            &*controller.cast::<Lv2Backend>(),
            buffer.cast::<f32>().read_unaligned(),
        )
    };
    if let Some(index) = backend
        .controls
        .iter()
        .position(|c| c.port == port as usize)
    {
        let control = &backend.controls[index];
        backend.params.set(index, control.to_norm(value));
    }
}

struct OpenedUi {
    library: Library,
    descriptor: NonNull<LV2UI_Descriptor>,
    handle: Ptr,
    widget: Ptr,
    resize: Box<LV2UI_Resize>,
    idle: Option<unsafe extern "C" fn(Ptr) -> i32>,
}

fn load_descriptor(metadata: &Metadata) -> Option<(Library, NonNull<LV2UI_Descriptor>)> {
    // SAFETY: this runs in the plug-in process; the UI library stays loaded with the UI.
    let library = unsafe { Library::new(&metadata.binary) }.ok()?;
    type Entry = unsafe extern "C" fn(u32) -> *const LV2UI_Descriptor;
    // SAFETY: the symbol is the LV2 UI ABI's documented entry point.
    let entry = unsafe { library.get::<Entry>(b"lv2ui_descriptor\0") }.ok()?;
    // SAFETY: this entry point yields a live descriptor, or null after the last one.
    let descriptor = (0..1024)
        .map_while(|i| NonNull::new(unsafe { entry(i) }.cast_mut()))
        .find(|raw| {
            // SAFETY: a live UI descriptor provides a nul-terminated URI.
            let uri = unsafe { raw.as_ref().URI };
            !uri.is_null() && unsafe { CStr::from_ptr(uri) } == metadata.uri.as_c_str()
        })?;
    Some((library, descriptor))
}

fn instantiate_ui(backend: &Lv2Backend, metadata: &Metadata, parent: Ptr) -> Option<OpenedUi> {
    let (library, descriptor) = load_descriptor(metadata)?;
    // SAFETY: the descriptor belongs to the loaded library, which stays alive in OpenedUi.
    let desc = unsafe { descriptor.as_ref() };
    let instantiate = desc.instantiate?;
    desc.cleanup?;
    let controller = ptr::from_ref(backend).cast_mut().cast();
    let mut host_resize = Box::new(LV2UI_Resize {
        handle: controller,
        ui_resize: Some(resize),
    });
    let resize_ptr = ptr::from_mut(host_resize.as_mut()).cast();
    let features = [
        feature(
            super::MAP,
            ptr::from_ref(&backend.features.map).cast_mut().cast(),
        ),
        feature(
            super::UNMAP,
            ptr::from_ref(&backend.features.unmap).cast_mut().cast(),
        ),
        feature(
            super::OPTIONS,
            backend.features.options.as_ptr().cast_mut().cast(),
        ),
        feature(c"http://lv2plug.in/ns/extensions/ui#parent", parent),
        feature(c"http://lv2plug.in/ns/extensions/ui#resize", resize_ptr),
        feature(c"http://lv2plug.in/ns/ext/instance-access", backend.handle),
        feature(
            c"http://lv2plug.in/ns/extensions/ui#idleInterface",
            ptr::null_mut(),
        ),
    ];
    let mut pointers = [ptr::null::<LV2_Feature>(); 8];
    for (slot, feature) in pointers.iter_mut().zip(&features) {
        *slot = ptr::from_ref(feature);
    }
    let mut widget = ptr::null_mut();
    // SAFETY: every input follows the LV2 UI ABI; feature data remains valid until cleanup.
    let handle = unsafe {
        instantiate(
            descriptor.as_ptr(),
            backend.uri.as_ptr(),
            metadata.bundle.as_ptr(),
            Some(write),
            controller,
            &mut widget,
            pointers.as_ptr(),
        )
    };
    if handle.is_null() {
        return None;
    }
    // SAFETY: this is the optional extension for the live descriptor.
    let idle = desc.extension_data.and_then(|get| unsafe {
        get(c"http://lv2plug.in/ns/extensions/ui#idleInterface".as_ptr())
            .cast::<LV2UI_Idle_Interface>()
            .as_ref()
            .and_then(|x| x.idle)
    });
    Some(OpenedUi {
        library,
        descriptor,
        handle,
        widget,
        resize: host_resize,
        idle,
    })
}

struct GtkLive {
    api: GtkApi,
    window: Ptr,
    /// Latched when the user closes the GtkWindow (its delete-event answers TRUE, so the
    /// window is still alive for cleanup to destroy in order).
    closed: Box<AtomicBool>,
    /// Whether the delete-event handler was connected (only then may the mapped state be
    /// polled: an unguarded window that GTK destroyed itself must not be touched again).
    guarded: bool,
    /// Whether the window was seen mapped, so an unmap means the user closed it.
    seen_mapped: Cell<bool>,
}

pub(super) struct LiveUi {
    _library: Library,
    descriptor: NonNull<LV2UI_Descriptor>,
    handle: Ptr,
    _resize: Box<LV2UI_Resize>,
    idle: Option<unsafe extern "C" fn(Ptr) -> i32>,
    last: RefCell<Vec<u32>>,
    gtk: Option<GtkLive>,
}

impl LiveUi {
    pub(super) fn open(backend: &Lv2Backend, metadata: &Metadata, parent: Ptr) -> Option<Self> {
        if metadata.kind != Kind::X11 {
            return None;
        }
        let opened = instantiate_ui(backend, metadata, parent)?;
        Some(Self {
            _library: opened.library,
            descriptor: opened.descriptor,
            handle: opened.handle,
            _resize: opened.resize,
            idle: opened.idle,
            last: RefCell::new(vec![f32::NAN.to_bits(); backend.controls.len()]),
            gtk: None,
        })
    }

    pub(super) fn open_gtk(
        backend: &Lv2Backend,
        metadata: &Metadata,
        title: &str,
    ) -> Option<(Self, (u32, u32))> {
        if metadata.kind != Kind::Gtk {
            return None;
        }
        let api = GtkApi::load()?;
        // SAFETY: GTK is initialised and this runs on the plug-in process's main thread;
        // GTK_WINDOW_TOPLEVEL is 0.
        let window = unsafe { (api.window_new)(0) };
        if window.is_null() {
            return None;
        }
        if let Ok(title) = CString::new(title) {
            // SAFETY: `window` is live and the title is NUL-terminated for the call.
            unsafe { (api.window_set_title)(window, title.as_ptr()) };
        }
        let destroy_window = |api: &GtkApi, window: Ptr| {
            // SAFETY: `window` is the live window made above.
            unsafe { (api.widget_destroy)(window) };
        };
        let Some(opened) = instantiate_ui(backend, metadata, window) else {
            destroy_window(&api, window);
            return None;
        };
        if opened.widget.is_null() {
            // SAFETY: the UI was instantiated successfully just above; clean it up before
            // destroying the window we made for it.
            unsafe {
                if let Some(cleanup) = opened.descriptor.as_ref().cleanup {
                    cleanup(opened.handle);
                }
            }
            destroy_window(&api, window);
            return None;
        }
        // SAFETY: `window` is a GtkContainer and `widget` the live widget the UI returned.
        unsafe {
            (api.container_add)(window, opened.widget);
            (api.widget_show_all)(window);
        }
        let size = api.wanted_size(opened.widget);
        // One iteration so the window has a real allocation before it is shown to the user.
        // SAFETY: GTK runs on this thread; a non-blocking iteration only works queued events.
        unsafe {
            (api.main_iteration_do)(0);
        }
        let closed = Box::new(AtomicBool::new(false));
        let closed_ptr = ptr::from_ref(&*closed).cast_mut().cast::<c_void>();
        let guarded = api.signal_connect.is_some();
        if let Some(connect) = api.signal_connect {
            // SAFETY: `window` is live, the signal name is a static C string, the handler is
            // `gtk_delete_event`, and its data is the `AtomicBool` owned by `GtkLive` below.
            unsafe {
                connect(
                    window,
                    c"delete-event".as_ptr(),
                    gtk_delete_event as Ptr,
                    closed_ptr,
                    ptr::null_mut(),
                    0,
                );
            }
        }
        Some((
            Self {
                _library: opened.library,
                descriptor: opened.descriptor,
                handle: opened.handle,
                _resize: opened.resize,
                idle: opened.idle,
                last: RefCell::new(vec![f32::NAN.to_bits(); backend.controls.len()]),
                gtk: Some(GtkLive {
                    api,
                    window,
                    closed,
                    guarded,
                    seen_mapped: Cell::new(false),
                }),
            },
            size,
        ))
    }

    pub(super) fn idle(&self, controls: &[ControlInfo], params: &Parameters) {
        // A GtkUI window lives off GTK's own event loop: work what is queued (drawing,
        // buttons) before the UI's idle callback updates its meters. Bounded, so a busy
        // window cannot starve the plug-in's pipe work.
        if let Some(gtk) = &self.gtk {
            for _ in 0..8 {
                // SAFETY: GTK is running on this thread; a non-blocking iteration works one
                // queued event and reports whether more are waiting.
                if unsafe { (gtk.api.main_iteration_do)(0) } == 0 {
                    break;
                }
            }
        }
        // SAFETY: the UI handle and descriptor remain live, and this is its UI thread.
        unsafe {
            if let Some(event) = self.descriptor.as_ref().port_event {
                for (index, (control, last)) in controls
                    .iter()
                    .zip(self.last.borrow_mut().iter_mut())
                    .enumerate()
                {
                    let value = control.at_norm(params.get(index));
                    if *last != value.to_bits() {
                        *last = value.to_bits();
                        event(
                            self.handle,
                            control.port as u32,
                            4,
                            0,
                            ptr::from_ref(&value).cast(),
                        );
                    }
                }
            }
            if let Some(idle) = self.idle {
                let _ = idle(self.handle);
            }
        }
    }

    pub(super) fn gtk_resize(&self, size: (u32, u32)) {
        let Some(gtk) = &self.gtk else {
            return;
        };
        if let Some(resize) = gtk.api.window_resize {
            // SAFETY: `window` is the live GtkWindow made in `open_gtk`.
            unsafe { resize(gtk.window, size.0 as c_int, size.1 as c_int) };
        }
    }

    pub(super) fn gtk_closed(&self) -> bool {
        let Some(gtk) = &self.gtk else {
            return false;
        };
        if gtk.closed.swap(false, Ordering::AcqRel) {
            return true;
        }
        // Belt and braces for close forms GTK does not translate into delete-event (some
        // compositors send them in a shape GDK ignores): a guarded window the user closed
        // is unmapped by the window manager while GTK still holds it alive.
        if !gtk.guarded {
            return false;
        }
        let Some(mapped) = gtk.api.widget_get_mapped else {
            return false;
        };
        // SAFETY: `window` is the live GtkWindow guarded above (its delete-event answers
        // TRUE, so GTK itself never destroys it while it is ours).
        let is_mapped = unsafe { mapped(gtk.window) } != 0;
        if is_mapped {
            gtk.seen_mapped.set(true);
            false
        } else {
            gtk.seen_mapped.replace(false)
        }
    }
}

impl Drop for LiveUi {
    fn drop(&mut self) {
        // SAFETY: `open` returned this UI handle; the library and resize data are still live.
        unsafe {
            if let Some(cleanup) = self.descriptor.as_ref().cleanup {
                cleanup(self.handle);
            }
            // The UI's widget was cleaned up above; the window is still ours to destroy
            // (its delete-event answers TRUE, so GTK kept it alive).
            if let Some(gtk) = &self.gtk {
                (gtk.api.widget_destroy)(gtk.window);
            }
        }
    }
}
