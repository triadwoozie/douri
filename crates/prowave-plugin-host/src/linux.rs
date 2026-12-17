//! The plug-in's window on Linux, in the plug-in's own process.
//!
//! Uses `libX11.so.6` loaded dynamically via `libloading` so no compile-time linkage
//! or external C headers are required. Works seamlessly under X11 and XWayland.
//!
//! The top-level window owns a content child window; an editor view the plug-in creates
//! inside it is embedded with XEmbed and receives its own events.

use std::ffi::{c_char, c_int, c_long, c_uchar, c_uint, c_ulong, c_void, CString};
use std::mem::MaybeUninit;
use std::ptr;
use std::sync::OnceLock;
use std::time::Duration;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct XEvent {
    pub pad: [c_long; 24],
}

impl XEvent {
    #[inline]
    pub fn event_type(&self) -> c_int {
        self.pad[0] as c_int
    }
}

/// `XClientMessageEvent` from Xlib.h (selected fields, exact C layout on 64-bit Unix).
#[repr(C)]
struct XClientMessageEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut c_void,
    window: c_ulong,
    message_type: c_ulong,
    format: c_int,
    data: [c_long; 5],
}

/// `XCreateWindowEvent` from Xlib.h.
#[repr(C)]
struct XCreateWindowEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut c_void,
    parent: c_ulong,
    window: c_ulong,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    border_width: c_int,
    override_redirect: c_int,
}

/// `XPropertyEvent` from Xlib.h.
#[repr(C)]
struct XPropertyEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut c_void,
    window: c_ulong,
    atom: c_ulong,
    time: c_ulong,
    state: c_int,
}

/// `XConfigureEvent` from Xlib.h.
#[repr(C)]
struct XConfigureEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut c_void,
    event: c_ulong,
    window: c_ulong,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    border_width: c_int,
    above: c_ulong,
    override_redirect: c_int,
}

/// `XWindowAttributes` from Xlib.h (only the fields read here, with the C layout).
#[repr(C)]
struct XWindowAttributes {
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    border_width: c_int,
    depth: c_int,
    visual: *mut c_void,
    root: c_ulong,
    class: c_int,
    bit_gravity: c_int,
    win_gravity: c_int,
    backing_store: c_int,
    backing_planes: c_ulong,
    backing_pixel: c_ulong,
    save_under: c_int,
    colormap: c_ulong,
    map_installed: c_int,
    map_state: c_int,
    all_event_masks: c_long,
    your_event_mask: c_long,
    do_not_propagate_mask: c_long,
    override_redirect: c_int,
    screen: *mut c_void,
}

const CLIENT_MESSAGE: c_int = 33;
const CREATE_NOTIFY: c_int = 16;
const CONFIGURE_NOTIFY: c_int = 22;
const PROPERTY_NOTIFY: c_int = 28;
const STRUCTURE_NOTIFY_MASK: c_long = 1 << 17;
const SUBSTRUCTURE_NOTIFY_MASK: c_long = 1 << 19;
const PROPERTY_CHANGE_MASK: c_long = 1 << 22;
const IS_VIEWABLE: c_int = 2;
const REVERT_TO_PARENT: c_int = 2;
const CURRENT_TIME: c_ulong = 0;
const PROP_MODE_REPLACE: c_int = 0;

/// Xlib's default error handler prints and exits the process. A plug-in process must never
/// die from a host X protocol error (a view focusing a not-yet-mapped window produces a
/// BadMatch, and windows can disappear before a pending request is flushed).
unsafe extern "C" fn ignore_x_error(_display: *mut c_void, _error: *mut c_void) -> c_int {
    0
}

type XErrorHandler = Option<unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int>;

#[allow(dead_code)]
struct X11Lib {
    _lib: libloading::Library,
    init_threads: Option<unsafe extern "C" fn() -> c_int>,
    set_error_handler: unsafe extern "C" fn(XErrorHandler) -> *mut c_void,
    open_display: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    close_display: unsafe extern "C" fn(*mut c_void) -> c_int,
    default_root_window: unsafe extern "C" fn(*mut c_void) -> c_ulong,
    create_simple_window: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        c_int,
        c_int,
        c_uint,
        c_uint,
        c_uint,
        c_ulong,
        c_ulong,
    ) -> c_ulong,
    destroy_window: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    map_window: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    map_raised: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    unmap_window: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    resize_window: unsafe extern "C" fn(*mut c_void, c_ulong, c_uint, c_uint) -> c_int,
    store_name: unsafe extern "C" fn(*mut c_void, c_ulong, *const c_char) -> c_int,
    intern_atom: unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_ulong,
    set_wm_protocols: unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_ulong, c_int) -> c_int,
    select_input: unsafe extern "C" fn(*mut c_void, c_ulong, c_long) -> c_int,
    change_property: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        c_ulong,
        c_ulong,
        c_int,
        c_int,
        *const c_uchar,
        c_int,
    ) -> c_int,
    get_window_attributes:
        unsafe extern "C" fn(*mut c_void, c_ulong, *mut XWindowAttributes) -> c_int,
    get_window_property: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        c_ulong,
        c_long,
        c_long,
        c_int,
        c_ulong,
        *mut c_ulong,
        *mut c_int,
        *mut c_ulong,
        *mut c_ulong,
        *mut *mut c_uchar,
    ) -> c_int,
    free: unsafe extern "C" fn(*mut c_void) -> c_int,
    send_event: unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_long, *mut XEvent) -> c_int,
    set_input_focus: unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_ulong) -> c_int,
    flush: unsafe extern "C" fn(*mut c_void) -> c_int,
    pending: unsafe extern "C" fn(*mut c_void) -> c_int,
    next_event: unsafe extern "C" fn(*mut c_void, *mut XEvent) -> c_int,
}

static X11: OnceLock<Option<X11Lib>> = OnceLock::new();

fn get_x11() -> Option<&'static X11Lib> {
    X11.get_or_init(|| {
        let lib = unsafe {
            libloading::Library::new("libX11.so.6")
                .or_else(|_| libloading::Library::new("libX11.so"))
        }
        .ok()?;
        unsafe {
            let init_threads: Option<unsafe extern "C" fn() -> c_int> = lib
                .get::<unsafe extern "C" fn() -> c_int>(b"XInitThreads\0")
                .ok()
                .map(|s| *s);
            let set_error_handler = *lib
                .get::<unsafe extern "C" fn(XErrorHandler) -> *mut c_void>(b"XSetErrorHandler\0")
                .ok()?;
            let open_display = *lib.get(b"XOpenDisplay\0").ok()?;
            let close_display = *lib.get(b"XCloseDisplay\0").ok()?;
            let default_root_window = *lib.get(b"XDefaultRootWindow\0").ok()?;
            let create_simple_window = *lib.get(b"XCreateSimpleWindow\0").ok()?;
            let destroy_window = *lib.get(b"XDestroyWindow\0").ok()?;
            let map_window = *lib.get(b"XMapWindow\0").ok()?;
            let map_raised = *lib.get(b"XMapRaised\0").ok()?;
            let unmap_window = *lib.get(b"XUnmapWindow\0").ok()?;
            let resize_window = *lib.get(b"XResizeWindow\0").ok()?;
            let store_name = *lib.get(b"XStoreName\0").ok()?;
            let intern_atom = *lib.get(b"XInternAtom\0").ok()?;
            let set_wm_protocols = *lib.get(b"XSetWMProtocols\0").ok()?;
            let select_input = *lib.get(b"XSelectInput\0").ok()?;
            let change_property = *lib.get(b"XChangeProperty\0").ok()?;
            let get_window_attributes = *lib.get(b"XGetWindowAttributes\0").ok()?;
            let get_window_property = *lib.get(b"XGetWindowProperty\0").ok()?;
            let free = *lib.get(b"XFree\0").ok()?;
            let send_event = *lib.get(b"XSendEvent\0").ok()?;
            let set_input_focus = *lib.get(b"XSetInputFocus\0").ok()?;
            let flush = *lib.get(b"XFlush\0").ok()?;
            let pending = *lib.get(b"XPending\0").ok()?;
            let next_event = *lib.get(b"XNextEvent\0").ok()?;

            if let Some(init) = init_threads {
                init();
            }

            Some(X11Lib {
                _lib: lib,
                init_threads,
                set_error_handler,
                open_display,
                close_display,
                default_root_window,
                create_simple_window,
                destroy_window,
                map_window,
                map_raised,
                unmap_window,
                resize_window,
                store_name,
                intern_atom,
                set_wm_protocols,
                select_input,
                change_property,
                get_window_attributes,
                get_window_property,
                free,
                send_event,
                set_input_focus,
                flush,
                pending,
                next_event,
            })
        }
    })
    .as_ref()
}

pub struct Window {
    display: *mut c_void,
    /// The top-level window the window manager decorates.
    window: c_ulong,
    /// The content child the plug-in's view is given as its parent.
    content: c_ulong,
    wm_delete: c_ulong,
    wm_protocols: c_ulong,
    net_wm_protocols: c_ulong,
    xembed: c_ulong,
    xembed_info: c_ulong,
    embedded: Option<c_ulong>,
    pub width: u32,
    pub height: u32,
    pub open: bool,
}

impl Window {
    pub fn new(title: &str) -> Option<Self> {
        let x = get_x11()?;
        let display = unsafe { (x.open_display)(std::ptr::null()) };
        if display.is_null() {
            return None;
        }
        // Errors on this connection must not kill the plug-in process.
        unsafe {
            (x.set_error_handler)(Some(ignore_x_error));
        }
        let root = unsafe { (x.default_root_window)(display) };
        let width = 640u32;
        let height = 480u32;
        // Background color: dark graphite (0x1c1c1e) matching Dōri dark theme
        let bg = 0x1c1c1eu64;
        let window = unsafe {
            (x.create_simple_window)(
                display,
                root,
                100,
                100,
                width as c_uint,
                height as c_uint,
                0,
                0,
                bg as c_ulong,
            )
        };
        if window == 0 {
            unsafe { (x.close_display)(display) };
            return None;
        }
        let content = unsafe {
            (x.create_simple_window)(
                display,
                window,
                0,
                0,
                width as c_uint,
                height as c_uint,
                0,
                0,
                bg as c_ulong,
            )
        };
        if content == 0 {
            unsafe {
                (x.destroy_window)(display, window);
                (x.close_display)(display);
            }
            return None;
        }
        let title_c = CString::new(title).unwrap_or_default();
        let wm_delete = unsafe { (x.intern_atom)(display, c"WM_DELETE_WINDOW".as_ptr(), 0) };
        let wm_protocols = unsafe { (x.intern_atom)(display, c"WM_PROTOCOLS".as_ptr(), 0) };
        // XWayland's close message names this atom, not WM_PROTOCOLS.
        let net_wm_protocols =
            unsafe { (x.intern_atom)(display, c"_NET_WM_PROTOCOLS".as_ptr(), 0) };
        let xembed = unsafe { (x.intern_atom)(display, c"_XEMBED".as_ptr(), 0) };
        let xembed_info = unsafe { (x.intern_atom)(display, c"_XEMBED_INFO".as_ptr(), 0) };
        unsafe {
            (x.store_name)(display, window, title_c.as_ptr());
            let mut wm_delete_a = wm_delete;
            (x.set_wm_protocols)(display, window, &mut wm_delete_a, 1);
            (x.select_input)(
                display,
                window,
                STRUCTURE_NOTIFY_MASK | SUBSTRUCTURE_NOTIFY_MASK,
            );
            (x.select_input)(
                display,
                content,
                STRUCTURE_NOTIFY_MASK | SUBSTRUCTURE_NOTIFY_MASK,
            );
            let info: [c_long; 2] = [0, 1];
            (x.change_property)(
                display,
                content,
                xembed_info,
                xembed_info,
                32,
                PROP_MODE_REPLACE,
                info.as_ptr().cast::<c_uchar>(),
                info.len() as c_int,
            );
            (x.flush)(display);
        }

        Some(Window {
            display,
            window,
            content,
            wm_delete,
            wm_protocols,
            net_wm_protocols,
            xembed,
            xembed_info,
            embedded: None,
            width,
            height,
            open: false,
        })
    }

    #[inline]
    pub fn parent(&self) -> *mut c_void {
        self.content as *mut c_void
    }

    pub fn set_plugin_size(&mut self, width: u32, height: u32) {
        self.width = width.clamp(100, 8192);
        self.height = height.clamp(100, 8192);
        if let Some(x) = get_x11() {
            unsafe {
                (x.resize_window)(
                    self.display,
                    self.window,
                    self.width as c_uint,
                    self.height as c_uint,
                );
                (x.resize_window)(
                    self.display,
                    self.content,
                    self.width as c_uint,
                    self.height as c_uint,
                );
                (x.flush)(self.display);
            }
        }
    }

    pub fn set_title(&mut self, title: &str) {
        if let Some(x) = get_x11() {
            let title_c = CString::new(title).unwrap_or_default();
            unsafe {
                (x.store_name)(self.display, self.window, title_c.as_ptr());
                (x.flush)(self.display);
            }
        }
    }

    pub fn set_power(&mut self, _power: bool) {}

    pub fn show(&mut self) {
        if let Some(x) = get_x11() {
            unsafe {
                (x.map_raised)(self.display, self.window);
                (x.map_window)(self.display, self.content);
                (x.flush)(self.display);
            }
            self.open = true;
        }
    }

    pub fn hide(&mut self) {
        if let Some(x) = get_x11() {
            unsafe {
                (x.unmap_window)(self.display, self.window);
                (x.flush)(self.display);
            }
            self.open = false;
        }
    }

    /// Starts XEmbed for a view the plug-in created inside the content window.
    fn embed(&mut self, child: c_ulong) {
        let Some(x) = get_x11() else {
            return;
        };
        // Add our two masks to whatever the plug-in selected for itself. `XSelectInput`
        // REPLACES the mask: installing ours bare would take away the plug-in's button,
        // motion and exposure events — its knobs would draw but never respond (seen with
        // JUCE-based VST3 views, which select their masks as they create the window).
        // SAFETY: `child` was just created by the plug-in under our content window and is
        // alive for these calls; the attributes are written by Xlib and read right away.
        unsafe {
            let mut attrs = MaybeUninit::<XWindowAttributes>::zeroed();
            let ours = if (x.get_window_attributes)(self.display, child, attrs.as_mut_ptr()) != 0 {
                attrs.assume_init_ref().your_event_mask
                    | PROPERTY_CHANGE_MASK
                    | STRUCTURE_NOTIFY_MASK
            } else {
                PROPERTY_CHANGE_MASK | STRUCTURE_NOTIFY_MASK
            };
            (x.select_input)(self.display, child, ours);
        }
        self.embedded = Some(child);
        // The embedder owns _XEMBED_INFO on the embedded window: version 0, mapped. It goes
        // on before EMBEDDED_NOTIFY, or views that check it (JUCE's X11 peer among them)
        // treat their window as unmapped and swallow pointer input.
        // SAFETY: `child` is alive; the property data is two longs on the stack for the call.
        unsafe {
            let info: [c_long; 2] = [0, 1];
            (x.change_property)(
                self.display,
                child,
                self.xembed_info,
                self.xembed_info,
                32,
                PROP_MODE_REPLACE,
                info.as_ptr().cast::<c_uchar>(),
                info.len() as c_int,
            );
        }
        self.send_xembed(child, 0, 0, self.content as c_long, 0);
        self.sync_embedded_map(child);
        // Focus the view for keyboard input, but only once it is viewable: XSetInputFocus
        // on a window that is not yet mapped raises BadMatch, and views are embedded here
        // straight from CreateNotify, before the plug-in maps them.
        // SAFETY: `child` was just created under our content window and is alive for this
        // call; the attributes are written by Xlib and read immediately after.
        unsafe {
            let mut attrs = MaybeUninit::<XWindowAttributes>::zeroed();
            if (x.get_window_attributes)(self.display, child, attrs.as_mut_ptr()) != 0 {
                let attrs = attrs.assume_init_ref();
                if attrs.map_state == IS_VIEWABLE {
                    (x.set_input_focus)(self.display, child, REVERT_TO_PARENT, CURRENT_TIME);
                }
            }
        }
    }

    /// Sends one XEmbed client message, as the freedesktop XEmbed protocol specifies.
    fn send_xembed(
        &self,
        child: c_ulong,
        opcode: c_long,
        detail: c_long,
        data1: c_long,
        data2: c_long,
    ) {
        let Some(x) = get_x11() else {
            return;
        };
        let message = XClientMessageEvent {
            type_: CLIENT_MESSAGE,
            serial: 0,
            send_event: 0,
            display: self.display,
            window: child,
            message_type: self.xembed,
            format: 32,
            data: [CURRENT_TIME as c_long, opcode, detail, data1, data2],
        };
        // SAFETY: XEvent is large enough for every Xlib event structure and the copy stays
        // inside its padding; the message is fully initialized.
        let mut event: XEvent = unsafe { std::mem::zeroed() };
        unsafe {
            ptr::copy_nonoverlapping(
                ptr::from_ref(&message).cast::<u8>(),
                ptr::from_mut(&mut event).cast::<u8>(),
                std::mem::size_of::<XClientMessageEvent>(),
            );
            (x.send_event)(self.display, child, 0, 0, &mut event);
            (x.flush)(self.display);
        }
    }

    /// Maps or unmaps the embedded view to match its `_XEMBED_INFO` mapped flag.
    fn sync_embedded_map(&self, child: c_ulong) {
        let Some(x) = get_x11() else {
            return;
        };
        let (mut actual_type, mut actual_format) = (0, 0);
        let (mut items, mut remaining) = (0, 0);
        let mut data: *mut c_uchar = ptr::null_mut();
        // SAFETY: `display` and `child` are alive; the out parameters are valid for the
        // call and Xlib allocates `data`, freed with XFree below.
        let result = unsafe {
            (x.get_window_property)(
                self.display,
                child,
                self.xembed_info,
                0,
                2,
                0,
                self.xembed_info,
                &mut actual_type,
                &mut actual_format,
                &mut items,
                &mut remaining,
                &mut data,
            )
        };
        if result != 0 || data.is_null() {
            return;
        }
        // SAFETY: on success Xlib allocated `items` 32-bit values stored as longs at `data`;
        // the slice is read before XFree releases that allocation.
        let mapped = unsafe {
            let values = std::slice::from_raw_parts(data.cast::<c_long>(), items as usize);
            let mapped = values.get(1).is_some_and(|flag| *flag != 0);
            (x.free)(data.cast());
            mapped
        };
        // SAFETY: `child` is alive and belongs to this display.
        unsafe {
            if mapped {
                (x.map_window)(self.display, child);
            } else {
                (x.unmap_window)(self.display, child);
            }
            (x.flush)(self.display);
        }
    }

    pub fn tick(&mut self, mut on_close: impl FnMut()) {
        let Some(x) = get_x11() else {
            return;
        };
        unsafe {
            while (x.pending)(self.display) > 0 {
                let mut ev = std::mem::zeroed::<XEvent>();
                (x.next_event)(self.display, &mut ev);
                match ev.event_type() {
                    CLIENT_MESSAGE => {
                        // ICCCM: a WM_DELETE_WINDOW close arrives as a protocols client
                        // message with WM_DELETE_WINDOW in data[0]. The message type is
                        // WM_PROTOCOLS from a classic WM, _NET_WM_PROTOCOLS from XWayland,
                        // or WM_DELETE_WINDOW itself from simple senders; accept all three,
                        // or real close buttons land nowhere.
                        let message = &*ptr::from_ref(&ev).cast::<XClientMessageEvent>();
                        if message.window == self.window
                            && message.data[0] as c_ulong == self.wm_delete
                            && (message.message_type == self.wm_delete
                                || message.message_type == self.wm_protocols
                                || message.message_type == self.net_wm_protocols)
                        {
                            on_close();
                        }
                    }
                    CREATE_NOTIFY => {
                        let create = &*ptr::from_ref(&ev).cast::<XCreateWindowEvent>();
                        if create.parent == self.content {
                            self.embed(create.window);
                        }
                    }
                    PROPERTY_NOTIFY => {
                        let property = &*ptr::from_ref(&ev).cast::<XPropertyEvent>();
                        if property.atom == self.xembed_info
                            && self.embedded == Some(property.window)
                        {
                            self.sync_embedded_map(property.window);
                        }
                    }
                    CONFIGURE_NOTIFY => {
                        let configure = &*ptr::from_ref(&ev).cast::<XConfigureEvent>();
                        if configure.window == self.window {
                            let width = configure.width.max(0) as u32;
                            let height = configure.height.max(0) as u32;
                            if width > 0
                                && height > 0
                                && (width != self.width || height != self.height)
                            {
                                self.width = width;
                                self.height = height;
                                (x.resize_window)(
                                    self.display,
                                    self.content,
                                    width as c_uint,
                                    height as c_uint,
                                );
                                (x.flush)(self.display);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Some(x) = get_x11() {
            unsafe {
                (x.destroy_window)(self.display, self.window);
                (x.close_display)(self.display);
            }
        }
    }
}

pub fn run(mut tick: Box<dyn FnMut()>) {
    loop {
        tick();
        std::thread::sleep(Duration::from_millis(4));
    }
}
