//! An LV2 X11 editor, created only in the plug-in's process.

use super::{feature, Lv2Backend, Ptr};
use crate::controls::Parameters;
use crate::lv2_abi::{ConstPtr, World};
use libloading::Library;
use lv2_sys::{LV2UI_Descriptor, LV2UI_Idle_Interface, LV2UI_Resize, LV2_Feature};
use prowave_ladspa::ControlInfo;
use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) struct Metadata {
    uri: CString,
    binary: PathBuf,
    bundle: CString,
}

/// `plugin` must belong to `world`.
pub(super) unsafe fn metadata(world: &World, plugin: ConstPtr) -> Option<Metadata> {
    let x11 = world
        .uri(c"http://lv2plug.in/ns/extensions/ui#X11UI")
        .ok()?;
    let api = world.api;
    // SAFETY: the caller provides a valid plugin and this code frees only the owned UI list.
    unsafe {
        let list = NonNull::new((api.plugin_get_uis)(plugin))?;
        let list = list.as_ptr();
        let mut it = (api.uis_begin)(list);
        let mut found = None;
        while !(api.uis_is_end)(list, it) {
            let ui = (api.uis_get)(list, it);
            it = (api.uis_next)(list, it);
            if !(api.ui_is_a)(ui, x11.ptr()) {
                continue;
            }
            let metadata = || {
                let uri = CString::new(api.text((api.ui_get_uri)(ui))?).ok()?;
                let binary = api.file_uri((api.ui_get_binary_uri)(ui))?.into();
                let mut bundle = api.file_uri((api.ui_get_bundle_uri)(ui))?.into_vec();
                if !bundle.ends_with(b"/") {
                    bundle.push(b'/');
                }
                Some(Metadata {
                    uri,
                    binary,
                    bundle: CString::new(bundle).ok()?,
                })
            };
            if let Some(metadata) = metadata() {
                found = Some(metadata);
                break;
            }
        }
        (api.uis_free)(list);
        found
    }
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

pub(super) struct LiveUi {
    _library: Library,
    descriptor: NonNull<LV2UI_Descriptor>,
    handle: Ptr,
    _resize: Box<LV2UI_Resize>,
    idle: Option<unsafe extern "C" fn(Ptr) -> i32>,
    last: RefCell<Vec<u32>>,
}

impl LiveUi {
    pub(super) fn open(backend: &Lv2Backend, metadata: &Metadata, parent: Ptr) -> Option<Self> {
        // SAFETY: this runs in the plug-in process; the X11 UI library stays loaded with the UI.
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
        // SAFETY: the descriptor belongs to the loaded library.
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
        Some(Self {
            _library: library,
            descriptor,
            handle,
            _resize: host_resize,
            idle,
            last: RefCell::new(vec![f32::NAN.to_bits(); backend.controls.len()]),
        })
    }

    pub(super) fn idle(&self, controls: &[ControlInfo], params: &Parameters) {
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
}

impl Drop for LiveUi {
    fn drop(&mut self) {
        // SAFETY: `open` returned this UI handle; the library and resize data are still live.
        unsafe {
            if let Some(cleanup) = self.descriptor.as_ref().cleanup {
                cleanup(self.handle);
            }
        }
    }
}
