// SPDX-License-Identifier: GPL-3.0-only
//! Runtime Lilv loader adapted from Echoes Pro Studio, Bramble Office, rev 55d5f86d
//! (`crates/lg-host/src/lv2.rs`, GPL-3.0-only).

use crate::Error;
use libloading::Library;
use lv2_sys::{LV2_Descriptor, LV2_Feature, LV2_Handle};
use std::collections::HashSet;
use std::ffi::{c_char, c_void, CStr, CString};
use std::os::unix::ffi::OsStringExt;
use std::path::Path;
use std::ptr::{self, NonNull};
use std::sync::{Mutex, OnceLock};

pub(super) type Ptr = *mut c_void;
pub(super) type ConstPtr = *const c_void;

// Public LilvInstanceImpl layout from lilv.h, used by the C inline instance accessors.
#[repr(C)]
pub(super) struct Instance {
    pub descriptor: *const LV2_Descriptor,
    pub handle: LV2_Handle,
    pimpl: Ptr,
}

macro_rules! lilv_api {
    ($($func:ident: $signature:ty),* $(,)?) => {
        pub(super) struct Lilv {
            _library: Library,
            $(pub $func: $signature),*
        }

        impl Lilv {
            fn open() -> Result<Self, libloading::Error> {
                // SAFETY: open the installed system library. Every symbol below has the
                // corresponding public Lilv C signature, and the library stays loaded.
                unsafe {
                    let library = Library::new("liblilv-0.so.0")?;
                    $(let $func = *library.get::<$signature>(concat!("lilv_", stringify!($func), "\0").as_bytes())?;)*
                    Ok(Self { _library: library, $($func),* })
                }
            }
        }
    }
}

lilv_api! {
    world_new: unsafe extern "C" fn() -> Ptr,
    world_load_all: unsafe extern "C" fn(Ptr),
    world_load_bundle: unsafe extern "C" fn(Ptr, ConstPtr),
    world_get_all_plugins: unsafe extern "C" fn(ConstPtr) -> ConstPtr,
    plugins_begin: unsafe extern "C" fn(ConstPtr) -> Ptr,
    plugins_get: unsafe extern "C" fn(ConstPtr, Ptr) -> ConstPtr,
    plugins_next: unsafe extern "C" fn(ConstPtr, Ptr) -> Ptr,
    plugins_is_end: unsafe extern "C" fn(ConstPtr, Ptr) -> bool,
    plugins_get_by_uri: unsafe extern "C" fn(ConstPtr, ConstPtr) -> ConstPtr,
    plugin_verify: unsafe extern "C" fn(ConstPtr) -> bool,
    plugin_get_uri: unsafe extern "C" fn(ConstPtr) -> ConstPtr,
    plugin_get_bundle_uri: unsafe extern "C" fn(ConstPtr) -> ConstPtr,
    plugin_get_name: unsafe extern "C" fn(ConstPtr) -> Ptr,
    plugin_get_author_name: unsafe extern "C" fn(ConstPtr) -> Ptr,
    plugin_get_required_features: unsafe extern "C" fn(ConstPtr) -> Ptr,
    plugin_get_num_ports: unsafe extern "C" fn(ConstPtr) -> u32,
    plugin_get_port_by_index: unsafe extern "C" fn(ConstPtr, u32) -> ConstPtr,
    plugin_has_latency: unsafe extern "C" fn(ConstPtr) -> bool,
    plugin_get_latency_port_index: unsafe extern "C" fn(ConstPtr) -> u32,
    plugin_instantiate: unsafe extern "C" fn(ConstPtr, f64, *const *const LV2_Feature) -> *mut Instance,
    instance_free: unsafe extern "C" fn(*mut Instance),
    port_is_a: unsafe extern "C" fn(ConstPtr, ConstPtr, ConstPtr) -> bool,
    port_has_property: unsafe extern "C" fn(ConstPtr, ConstPtr, ConstPtr) -> bool,
    port_get_name: unsafe extern "C" fn(ConstPtr, ConstPtr) -> Ptr,
    port_get_range: unsafe extern "C" fn(ConstPtr, ConstPtr, *mut Ptr, *mut Ptr, *mut Ptr),
    nodes_begin: unsafe extern "C" fn(ConstPtr) -> Ptr,
    nodes_get: unsafe extern "C" fn(ConstPtr, Ptr) -> ConstPtr,
    nodes_next: unsafe extern "C" fn(ConstPtr, Ptr) -> Ptr,
    nodes_is_end: unsafe extern "C" fn(ConstPtr, Ptr) -> bool,
    nodes_free: unsafe extern "C" fn(Ptr),
    plugin_get_uis: unsafe extern "C" fn(ConstPtr) -> Ptr,
    uis_begin: unsafe extern "C" fn(ConstPtr) -> Ptr,
    uis_get: unsafe extern "C" fn(ConstPtr, Ptr) -> ConstPtr,
    uis_next: unsafe extern "C" fn(ConstPtr, Ptr) -> Ptr,
    uis_is_end: unsafe extern "C" fn(ConstPtr, Ptr) -> bool,
    uis_free: unsafe extern "C" fn(Ptr),
    ui_is_a: unsafe extern "C" fn(ConstPtr, ConstPtr) -> bool,
    ui_get_uri: unsafe extern "C" fn(ConstPtr) -> ConstPtr,
    ui_get_binary_uri: unsafe extern "C" fn(ConstPtr) -> ConstPtr,
    ui_get_bundle_uri: unsafe extern "C" fn(ConstPtr) -> ConstPtr,
    new_uri: unsafe extern "C" fn(Ptr, *const c_char) -> Ptr,
    new_file_uri: unsafe extern "C" fn(Ptr, *const c_char, *const c_char) -> Ptr,
    node_equals: unsafe extern "C" fn(ConstPtr, ConstPtr) -> bool,
    node_free: unsafe extern "C" fn(Ptr),
    node_as_string: unsafe extern "C" fn(ConstPtr) -> *const c_char,
    node_as_float: unsafe extern "C" fn(ConstPtr) -> f32,
    node_is_float: unsafe extern "C" fn(ConstPtr) -> bool,
    node_is_int: unsafe extern "C" fn(ConstPtr) -> bool,
    file_uri_parse: unsafe extern "C" fn(*const c_char, *mut *mut c_char) -> *mut c_char,
    free: unsafe extern "C" fn(Ptr),
}

fn lilv() -> Result<&'static Lilv, Error> {
    static LIB: OnceLock<Option<Lilv>> = OnceLock::new();
    LIB.get_or_init(|| Lilv::open().ok())
        .as_ref()
        .ok_or(Error::Unavailable(
            "LV2 requires the system Lilv runtime library (liblilv-0.so.0)",
        ))
}

pub(super) fn available() -> bool {
    lilv().is_ok()
}

/// One Lilv world for every LV2 plug-in and scan in this process. Creating and dropping a
/// world per instance dlopen/dlcloses the same plug-ins repeatedly and leaves broken global
/// state in some plug-ins (Calf Organ crashes when Calf Vinyl is later loaded from a fresh
/// world). The world lives until the process exits; plugin and UI pointers borrowed from it
/// remain valid for the lifetime of every loaded instance.
struct SharedWorld {
    raw: NonNull<c_void>,
}

// SAFETY: the world is created once and loaded under `LOADED_BUNDLES`; after loading, its
// plugin and node collections are read-only queries on the process main thread.
unsafe impl Send for SharedWorld {}
unsafe impl Sync for SharedWorld {}

fn shared_world() -> Result<(&'static Lilv, NonNull<c_void>), Error> {
    static WORLD: OnceLock<Option<SharedWorld>> = OnceLock::new();
    let api = lilv()?;
    let world = WORLD.get_or_init(|| {
        // SAFETY: world_new returns a fresh owned world or null.
        let raw = NonNull::new(unsafe { (api.world_new)() })?;
        // Load the system bundles once, so a single world serves every bundle this process
        // opens (including siblings that share TTL data).
        // SAFETY: `raw` is a live world.
        unsafe { (api.world_load_all)(raw.as_ptr()) };
        Some(SharedWorld { raw })
    });
    let world = world
        .as_ref()
        .ok_or(Error::Refused("create an LV2 world"))?;
    Ok((api, world.raw))
}

pub(super) struct World {
    pub api: &'static Lilv,
    raw: NonNull<c_void>,
}

impl World {
    pub fn for_bundle(path: &Path) -> Result<(Self, Node), Error> {
        if !path.join("manifest.ttl").is_file() {
            return Err(Error::NotAPlugin("no LV2 manifest.ttl".into()));
        }
        let canonical = path
            .canonicalize()
            .map_err(|e| Error::NotAPlugin(e.to_string()))?;
        let mut bytes = canonical.clone().into_os_string().into_vec();
        // Lilv requires an absolute file URI with a trailing slash.
        bytes.push(b'/');
        let path = CString::new(bytes).map_err(|e| Error::NotAPlugin(e.to_string()))?;
        let (api, raw) = shared_world()?;
        let world = Self { api, raw };
        // SAFETY: the world and terminated path are live; a null hostname denotes a local path.
        let uri = unsafe {
            Node::take(
                api,
                (api.new_file_uri)(raw.as_ptr(), ptr::null(), path.as_ptr()),
            )
        }
        .ok_or(Error::Refused("parse the LV2 bundle path"))?;
        // Load each bundle once into the shared world. (world_load_all may already have loaded
        // bundles on LV2_PATH; loading one explicitly is harmless and covers custom folders.)
        static LOADED_BUNDLES: OnceLock<Mutex<HashSet<std::path::PathBuf>>> = OnceLock::new();
        let loaded = LOADED_BUNDLES.get_or_init(|| Mutex::new(HashSet::new()));
        let mut loaded = loaded.lock().unwrap_or_else(|e| e.into_inner());
        if loaded.insert(canonical) {
            // SAFETY: both arguments are live and the bundle URI was made in this world.
            unsafe { (api.world_load_bundle)(raw.as_ptr(), uri.ptr()) };
        }
        drop(loaded);
        Ok((world, uri))
    }

    pub fn uri(&self, uri: &CStr) -> Result<Node, Error> {
        // SAFETY: the world and terminated URI are live; the return value is owned or null.
        unsafe {
            Node::take(
                self.api,
                (self.api.new_uri)(self.raw.as_ptr(), uri.as_ptr()),
            )
        }
        .ok_or(Error::Refused("parse an LV2 URI"))
    }

    pub fn plugins(&self) -> ConstPtr {
        // SAFETY: `raw` is a live world, which owns the returned collection.
        unsafe { (self.api.world_get_all_plugins)(self.raw.as_ptr()) }
    }
}

pub(super) struct Node(&'static Lilv, NonNull<c_void>);

impl Node {
    /// `raw` must be a freshly allocated Lilv node owned by the caller (or null).
    pub(super) unsafe fn take(api: &'static Lilv, raw: Ptr) -> Option<Self> {
        NonNull::new(raw).map(|raw| Self(api, raw))
    }

    pub fn ptr(&self) -> ConstPtr {
        self.1.as_ptr()
    }

    pub fn text(&self) -> Option<String> {
        // SAFETY: this node is live; the returned text is copied before it is freed.
        unsafe { self.0.text(self.ptr()) }
    }

    pub fn number(&self) -> Option<f32> {
        let node = self.ptr();
        // SAFETY: this node is live and checked to be numeric before conversion.
        unsafe {
            if (self.0.node_is_float)(node) || (self.0.node_is_int)(node) {
                let v = (self.0.node_as_float)(node);
                return v.is_finite().then_some(v);
            }
        }
        None
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        // SAFETY: this is an owned Lilv node, freed exactly once.
        unsafe { (self.0.node_free)(self.1.as_ptr()) }
    }
}

impl Lilv {
    /// `node` must be null or a live Lilv node.
    pub(super) unsafe fn text(&self, node: ConstPtr) -> Option<String> {
        if node.is_null() {
            return None;
        }
        // SAFETY: the caller guarantees a live node; the returned string belongs to it.
        let string = unsafe { (self.node_as_string)(node) };
        // SAFETY: Lilv returns a terminated string or null. Copy it before returning.
        (!string.is_null()).then(|| {
            unsafe { CStr::from_ptr(string) }
                .to_string_lossy()
                .into_owned()
        })
    }

    /// `node` must be a live URI node or null.
    pub(super) unsafe fn file_uri(&self, node: ConstPtr) -> Option<std::ffi::OsString> {
        if node.is_null() {
            return None;
        }
        // SAFETY: we copy the nul-terminated path returned by Lilv, then free it with Lilv.
        unsafe {
            let text = (self.node_as_string)(node);
            if text.is_null() {
                return None;
            }
            let path = (self.file_uri_parse)(text, ptr::null_mut());
            if path.is_null() {
                return None;
            }
            let result = std::ffi::OsString::from_vec(CStr::from_ptr(path).to_bytes().to_vec());
            (self.free)(path.cast());
            Some(result)
        }
    }
}
