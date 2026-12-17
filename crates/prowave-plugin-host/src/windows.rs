#![allow(dead_code)]
//! The plug-in's window on Windows (`HWND`), using dynamic `user32.dll` / `gdi32.dll` loading.

use std::ffi::{c_int, c_uint, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

type Hwnd = *mut c_void;
type Hinstance = *mut c_void;
type Hbrush = *mut c_void;
type Hicon = *mut c_void;
type Hcursor = *mut c_void;
type Hmenu = *mut c_void;
type Wparam = usize;
type Lparam = isize;
type Lresult = isize;
type Atom = u16;

const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;
const CW_USEDEFAULT: c_int = 0x8000_0000_u32 as c_int;
const SW_HIDE: c_int = 0;
const SW_SHOW: c_int = 5;
const PM_REMOVE: c_uint = 0x0001;
const WM_CLOSE: c_uint = 0x0010;
const WM_NCCREATE: c_uint = 0x0081;
const GWLP_USERDATA: c_int = -21;
const SWP_NOMOVE: c_uint = 0x0002;
const SWP_NOZORDER: c_uint = 0x0004;
const SWP_NOACTIVATE: c_uint = 0x0010;
const IDC_ARROW: usize = 32512;

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: c_uint,
    w_param: Wparam,
    l_param: Lparam,
    time: u32,
    pt: Point,
}

#[repr(C)]
struct CreateStructW {
    lp_create_params: *mut c_void,
    h_instance: Hinstance,
    h_menu: Hmenu,
    hwnd_parent: Hwnd,
    cy: c_int,
    cx: c_int,
    y: c_int,
    x: c_int,
    style: i32,
    lpsz_name: *const u16,
    lpsz_class: *const u16,
    dw_ex_style: u32,
}

#[repr(C)]
struct WndClassExW {
    cb_size: c_uint,
    style: c_uint,
    lpfn_wnd_proc: unsafe extern "system" fn(Hwnd, c_uint, Wparam, Lparam) -> Lresult,
    cb_cls_extra: c_int,
    cb_wnd_extra: c_int,
    h_instance: Hinstance,
    h_icon: Hicon,
    h_cursor: Hcursor,
    hbr_background: Hbrush,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: Hicon,
}

struct Win32 {
    _user32: libloading::Library,
    _gdi32: libloading::Library,
    register_class_ex_w: unsafe extern "system" fn(*const WndClassExW) -> Atom,
    create_window_ex_w: unsafe extern "system" fn(
        u32,
        *const u16,
        *const u16,
        u32,
        c_int,
        c_int,
        c_int,
        c_int,
        Hwnd,
        Hmenu,
        Hinstance,
        *mut c_void,
    ) -> Hwnd,
    destroy_window: unsafe extern "system" fn(Hwnd) -> c_int,
    show_window: unsafe extern "system" fn(Hwnd, c_int) -> c_int,
    set_window_text_w: unsafe extern "system" fn(Hwnd, *const u16) -> c_int,
    set_window_pos:
        unsafe extern "system" fn(Hwnd, Hwnd, c_int, c_int, c_int, c_int, c_uint) -> c_int,
    adjust_window_rect_ex: unsafe extern "system" fn(*mut Rect, u32, c_int, u32) -> c_int,
    peek_message_w: unsafe extern "system" fn(*mut Msg, Hwnd, c_uint, c_uint, c_uint) -> c_int,
    translate_message: unsafe extern "system" fn(*const Msg) -> c_int,
    dispatch_message_w: unsafe extern "system" fn(*const Msg) -> Lresult,
    def_window_proc_w: unsafe extern "system" fn(Hwnd, c_uint, Wparam, Lparam) -> Lresult,
    get_window_long_ptr_w: unsafe extern "system" fn(Hwnd, c_int) -> isize,
    set_window_long_ptr_w: unsafe extern "system" fn(Hwnd, c_int, isize) -> isize,
    load_cursor_w: unsafe extern "system" fn(Hinstance, *const u16) -> Hcursor,
    create_solid_brush: unsafe extern "system" fn(u32) -> Hbrush,
}

unsafe impl Send for Win32 {}
unsafe impl Sync for Win32 {}

fn get_win32() -> Option<&'static Win32> {
    static WIN32: OnceLock<Option<Win32>> = OnceLock::new();
    WIN32
        .get_or_init(|| unsafe {
            let user32 = libloading::Library::new("user32.dll").ok()?;
            let gdi32 = libloading::Library::new("gdi32.dll").ok()?;
            let register_class_ex_w = *user32.get(b"RegisterClassExW\0").ok()?;
            let create_window_ex_w = *user32.get(b"CreateWindowExW\0").ok()?;
            let destroy_window = *user32.get(b"DestroyWindow\0").ok()?;
            let show_window = *user32.get(b"ShowWindow\0").ok()?;
            let set_window_text_w = *user32.get(b"SetWindowTextW\0").ok()?;
            let set_window_pos = *user32.get(b"SetWindowPos\0").ok()?;
            let adjust_window_rect_ex = *user32.get(b"AdjustWindowRectEx\0").ok()?;
            let peek_message_w = *user32.get(b"PeekMessageW\0").ok()?;
            let translate_message = *user32.get(b"TranslateMessage\0").ok()?;
            let dispatch_message_w = *user32.get(b"DispatchMessageW\0").ok()?;
            let def_window_proc_w = *user32.get(b"DefWindowProcW\0").ok()?;
            let get_window_long_ptr_w = *user32.get(b"GetWindowLongPtrW\0").ok()?;
            let set_window_long_ptr_w = *user32.get(b"SetWindowLongPtrW\0").ok()?;
            let load_cursor_w = *user32.get(b"LoadCursorW\0").ok()?;
            let create_solid_brush = *gdi32.get(b"CreateSolidBrush\0").ok()?;

            let api = Win32 {
                _user32: user32,
                _gdi32: gdi32,
                register_class_ex_w,
                create_window_ex_w,
                destroy_window,
                show_window,
                set_window_text_w,
                set_window_pos,
                adjust_window_rect_ex,
                peek_message_w,
                translate_message,
                dispatch_message_w,
                def_window_proc_w,
                get_window_long_ptr_w,
                set_window_long_ptr_w,
                load_cursor_w,
                create_solid_brush,
            };

            let class_name = to_wide("DouriPluginHostWindow");
            // Obsidian dark background (#1C1C1E -> BGR 0x001E1C1C)
            let brush = (api.create_solid_brush)(0x001E_1C1C);
            let cursor = (api.load_cursor_w)(std::ptr::null_mut(), IDC_ARROW as *const u16);
            let wc = WndClassExW {
                cb_size: std::mem::size_of::<WndClassExW>() as c_uint,
                style: 0,
                lpfn_wnd_proc: wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: std::ptr::null_mut(),
                h_icon: std::ptr::null_mut(),
                h_cursor: cursor,
                hbr_background: brush,
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
                h_icon_sm: std::ptr::null_mut(),
            };
            (api.register_class_ex_w)(&wc);
            Some(api)
        })
        .as_ref()
}

unsafe extern "system" fn wnd_proc(
    hwnd: Hwnd,
    msg: c_uint,
    w_param: Wparam,
    l_param: Lparam,
) -> Lresult {
    let Some(w) = get_win32() else {
        return 0;
    };
    if msg == WM_NCCREATE {
        // SAFETY: `l_param` is `*const CreateStructW` on `WM_NCCREATE`.
        let cs = &*(l_param as *const CreateStructW);
        (w.set_window_long_ptr_w)(hwnd, GWLP_USERDATA, cs.lp_create_params as isize);
    } else if msg == WM_CLOSE {
        let ptr = (w.get_window_long_ptr_w)(hwnd, GWLP_USERDATA) as *const AtomicBool;
        if !ptr.is_null() {
            // SAFETY: `ptr` points to `Window::close_requested` which outlives `hwnd` via `Drop`.
            (*ptr).store(true, Ordering::Release);
        }
        return 0;
    }
    (w.def_window_proc_w)(hwnd, msg, w_param, l_param)
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct Window {
    hwnd: Hwnd,
    close_requested: Box<AtomicBool>,
    pub width: u32,
    pub height: u32,
    pub open: bool,
}

// SAFETY: `hwnd` is only accessed on the main UI thread where `Window` lives.
unsafe impl Send for Window {}

impl Window {
    pub fn new(title: &str) -> Option<Self> {
        let w = get_win32()?;
        let class_name = to_wide("DouriPluginHostWindow");
        let title_w = to_wide(title);
        let close_requested = Box::new(AtomicBool::new(false));
        let user_ptr = std::ptr::from_ref::<AtomicBool>(&*close_requested)
            .cast_mut()
            .cast();
        let width = 640u32;
        let height = 480u32;
        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        };
        // SAFETY: Win32 calls with valid class/title UTF-16 pointers and valid rect pointer.
        let hwnd = unsafe {
            (w.adjust_window_rect_ex)(&mut rect, style, 0, 0);
            (w.create_window_ex_w)(
                0,
                class_name.as_ptr(),
                title_w.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rect.right - rect.left,
                rect.bottom - rect.top,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                user_ptr,
            )
        };
        if hwnd.is_null() {
            return None;
        }
        Some(Self {
            hwnd,
            close_requested,
            width,
            height,
            open: false,
        })
    }

    #[inline]
    pub fn parent(&self) -> *mut c_void {
        self.hwnd
    }

    pub fn set_plugin_size(&mut self, width: u32, height: u32) {
        self.width = width.max(100);
        self.height = height.max(100);
        if let Some(w) = get_win32() {
            let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
            let mut rect = Rect {
                left: 0,
                top: 0,
                right: self.width as i32,
                bottom: self.height as i32,
            };
            // SAFETY: `self.hwnd` is a live window owned by `self`.
            unsafe {
                (w.adjust_window_rect_ex)(&mut rect, style, 0, 0);
                (w.set_window_pos)(
                    self.hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn set_title(&mut self, title: &str) {
        if let Some(w) = get_win32() {
            let title_w = to_wide(title);
            // SAFETY: `self.hwnd` is a live window and `title_w` is nul-terminated UTF-16.
            unsafe {
                (w.set_window_text_w)(self.hwnd, title_w.as_ptr());
            }
        }
    }

    pub fn set_power(&mut self, _power: bool) {}

    pub fn show(&mut self) {
        if let Some(w) = get_win32() {
            self.close_requested.store(false, Ordering::Release);
            // SAFETY: `self.hwnd` is a live window owned by `self`.
            unsafe {
                (w.show_window)(self.hwnd, SW_SHOW);
            }
            self.open = true;
        }
    }

    pub fn hide(&mut self) {
        if let Some(w) = get_win32() {
            // SAFETY: `self.hwnd` is a live window owned by `self`.
            unsafe {
                (w.show_window)(self.hwnd, SW_HIDE);
            }
            self.open = false;
        }
    }

    pub fn tick(&mut self, mut on_close: impl FnMut()) {
        let Some(w) = get_win32() else {
            return;
        };
        let mut msg = std::mem::MaybeUninit::<Msg>::uninit();
        // SAFETY: Pumps pending messages for `self.hwnd` on the thread that created it.
        unsafe {
            while (w.peek_message_w)(msg.as_mut_ptr(), self.hwnd, 0, 0, PM_REMOVE) != 0 {
                let m = msg.assume_init_ref();
                (w.translate_message)(m);
                (w.dispatch_message_w)(m);
            }
        }
        if self.close_requested.swap(false, Ordering::AcqRel) {
            on_close();
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Some(w) = get_win32() {
            // SAFETY: Clear user pointer before destroying `self.hwnd` so `close_requested` is
            // never dereferenced after `Drop`.
            unsafe {
                (w.set_window_long_ptr_w)(self.hwnd, GWLP_USERDATA, 0);
                (w.destroy_window)(self.hwnd);
            }
        }
    }
}
