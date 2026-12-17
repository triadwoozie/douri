//! Linux LV2 audio effects, with Lilv metadata and LV2 buffers owned by the host.

#[path = "lv2_ui.rs"]
mod ui;

use crate::controls::Parameters;
use crate::lv2_abi::{ConstPtr, Lilv, Node, Ptr, World};
use crate::{Backend, Error, Format, ParamInfo, PluginCategory, PluginInfo, SongPosition};
use lv2_sys::{
    LV2_Atom, LV2_Atom_Sequence, LV2_Feature, LV2_Options_Option, LV2_URID_Map, LV2_URID_Unmap,
};
use prowave_ladspa::ControlInfo;
use std::cell::{RefCell, UnsafeCell};
use std::ffi::{c_char, CStr, CString};
use std::path::Path;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const ATOM_BYTES: usize = 16_384;
const MAP: &CStr = c"http://lv2plug.in/ns/ext/urid#map";
const UNMAP: &CStr = c"http://lv2plug.in/ns/ext/urid#unmap";
const OPTIONS: &CStr = c"http://lv2plug.in/ns/ext/options#options";
const BOUNDED: &CStr = c"http://lv2plug.in/ns/ext/buf-size#boundedBlockLength";
const SEPARATE: &CStr = c"http://lv2plug.in/ns/lv2core#inPlaceBroken";

static URIDS: Mutex<Vec<CString>> = Mutex::new(Vec::new());

fn urid(uri: &CStr) -> u32 {
    let mut uris = URIDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(index) = uris.iter().position(|known| known.as_c_str() == uri) {
        return index as u32 + 1;
    }
    uris.push(uri.to_owned());
    uris.len() as u32
}

unsafe extern "C" fn map_urid(_: Ptr, uri: *const c_char) -> u32 {
    if uri.is_null() {
        return 0;
    }
    // SAFETY: the URID map ABI passes a nul-terminated URI.
    urid(unsafe { CStr::from_ptr(uri) })
}

unsafe extern "C" fn unmap_urid(_: Ptr, id: u32) -> *const c_char {
    URIDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id.wrapping_sub(1) as usize)
        .map_or(ptr::null(), |uri| uri.as_ptr())
}

struct Features {
    map: LV2_URID_Map,
    unmap: LV2_URID_Unmap,
    rate: f32,
    block: i32,
    atom_size: i32,
    options: [LV2_Options_Option; 4],
}

impl Features {
    fn new(rate: f64, block: usize) -> Box<Self> {
        let option = |key, kind| LV2_Options_Option {
            context: lv2_sys::LV2_Options_Context_LV2_OPTIONS_INSTANCE,
            subject: 0,
            key: urid(key),
            size: 4,
            type_: urid(kind),
            value: ptr::null(),
        };
        let mut out = Box::new(Self {
            map: LV2_URID_Map {
                handle: ptr::null_mut(),
                map: Some(map_urid),
            },
            unmap: LV2_URID_Unmap {
                handle: ptr::null_mut(),
                unmap: Some(unmap_urid),
            },
            rate: rate as f32,
            block: block as i32,
            atom_size: ATOM_BYTES as i32,
            options: [
                option(
                    c"http://lv2plug.in/ns/ext/parameters#sampleRate",
                    c"http://lv2plug.in/ns/ext/atom#Float",
                ),
                option(
                    c"http://lv2plug.in/ns/ext/buf-size#maxBlockLength",
                    c"http://lv2plug.in/ns/ext/atom#Int",
                ),
                option(
                    c"http://lv2plug.in/ns/ext/buf-size#sequenceSize",
                    c"http://lv2plug.in/ns/ext/atom#Int",
                ),
                LV2_Options_Option {
                    context: 0,
                    subject: 0,
                    key: 0,
                    size: 0,
                    type_: 0,
                    value: ptr::null(),
                },
            ],
        });
        // The storage behind these pointers stays in the same allocation as the box moves.
        out.options[0].value = ptr::addr_of!(out.rate).cast();
        out.options[1].value = ptr::addr_of!(out.block).cast();
        out.options[2].value = ptr::addr_of!(out.atom_size).cast();
        out
    }

    fn list(&self) -> [LV2_Feature; 5] {
        [
            feature(MAP, ptr::from_ref(&self.map).cast_mut().cast()),
            feature(UNMAP, ptr::from_ref(&self.unmap).cast_mut().cast()),
            feature(OPTIONS, self.options.as_ptr().cast_mut().cast()),
            feature(BOUNDED, ptr::null_mut()),
            feature(SEPARATE, ptr::null_mut()),
        ]
    }
}

fn feature(uri: &CStr, data: Ptr) -> LV2_Feature {
    LV2_Feature {
        URI: uri.as_ptr(),
        data,
    }
}

struct Classes {
    audio: Node,
    input: Node,
    output: Node,
    control: Node,
    atom: Node,
    optional: Node,
    sample_rate: Node,
    integer: Node,
    toggled: Node,
}

impl Classes {
    fn new(world: &World) -> Result<Self, Error> {
        Ok(Self {
            audio: world.uri(c"http://lv2plug.in/ns/lv2core#AudioPort")?,
            input: world.uri(c"http://lv2plug.in/ns/lv2core#InputPort")?,
            output: world.uri(c"http://lv2plug.in/ns/lv2core#OutputPort")?,
            control: world.uri(c"http://lv2plug.in/ns/lv2core#ControlPort")?,
            atom: world.uri(c"http://lv2plug.in/ns/ext/atom#AtomPort")?,
            optional: world.uri(c"http://lv2plug.in/ns/lv2core#connectionOptional")?,
            sample_rate: world.uri(c"http://lv2plug.in/ns/lv2core#sampleRate")?,
            integer: world.uri(c"http://lv2plug.in/ns/lv2core#integer")?,
            toggled: world.uri(c"http://lv2plug.in/ns/lv2core#toggled")?,
        })
    }

    // SAFETY: `plugin` must come from a live world.
    unsafe fn audio_effect(&self, api: &Lilv, plugin: ConstPtr) -> bool {
        let mut input = false;
        let mut output = false;
        // SAFETY: `plugin` belongs to the live world, and the class nodes live through the loop.
        unsafe {
            for i in 0..(api.plugin_get_num_ports)(plugin).min(MAX_PORTS) {
                let port = (api.plugin_get_port_by_index)(plugin, i);
                if !port.is_null() && (api.port_is_a)(plugin, port, self.audio.ptr()) {
                    input |= (api.port_is_a)(plugin, port, self.input.ptr());
                    output |= (api.port_is_a)(plugin, port, self.output.ptr());
                }
            }
        }
        input && output
    }
}

// Bound scratch storage for metadata supplied by a bundle.
const MAX_PORTS: u32 = 512;

pub(crate) fn scan(path: &Path) -> Result<Vec<PluginInfo>, Error> {
    let (world, bundle) = World::for_bundle(path)?;
    let classes = Classes::new(&world)?;
    let api = world.api;
    let plugins = world.plugins();
    let mut found = Vec::new();
    // SAFETY: the plugin collection, each borrowed plugin/node, and all class nodes are valid
    // until the end of the live world; owned nodes are copied and then freed.
    unsafe {
        let mut iter = (api.plugins_begin)(plugins);
        while !(api.plugins_is_end)(plugins, iter) {
            let plugin = (api.plugins_get)(plugins, iter);
            iter = (api.plugins_next)(plugins, iter);
            if !(api.node_equals)((api.plugin_get_bundle_uri)(plugin), bundle.ptr())
                || !(api.plugin_verify)(plugin)
                || !classes.audio_effect(api, plugin)
            {
                continue;
            }
            if let Some(id) = api.text((api.plugin_get_uri)(plugin)) {
                let name = Node::take(api, (api.plugin_get_name)(plugin))
                    .and_then(|node| node.text())
                    .unwrap_or_else(|| id.clone());
                let vendor = Node::take(api, (api.plugin_get_author_name)(plugin))
                    .and_then(|node| node.text())
                    .unwrap_or_default();
                found.push(PluginInfo {
                    format: Format::Lv2,
                    id,
                    name,
                    vendor,
                    path: path.to_path_buf(),
                    category: PluginCategory::Effect,
                });
            }
        }
    }
    Ok(found)
}

enum PortBuffer {
    Audio(Vec<f32>),
    Control(f32),
    Atom { data: Vec<u64>, output: bool },
    Optional,
}

impl PortBuffer {
    fn pointer(&mut self) -> Ptr {
        match self {
            Self::Audio(data) => data.as_mut_ptr().cast(),
            Self::Control(value) => ptr::from_mut(value).cast(),
            Self::Atom { data, .. } => data.as_mut_ptr().cast(),
            Self::Optional => ptr::null_mut(),
        }
    }

    fn init_atom(&mut self, sequence_id: u32, chunk_id: u32) {
        let Self::Atom { data, output } = self else {
            return;
        };
        let bytes = std::mem::size_of_val(data.as_slice());
        // SAFETY: the buffer is aligned to eight bytes and is larger than a sequence header.
        let sequence = unsafe { &mut *data.as_mut_ptr().cast::<LV2_Atom_Sequence>() };
        sequence.atom.type_ = if *output { chunk_id } else { sequence_id };
        sequence.atom.size = if *output {
            (bytes - std::mem::size_of::<LV2_Atom>()) as u32
        } else {
            std::mem::size_of_val(&sequence.body) as u32
        };
        sequence.body.unit = urid(c"http://lv2plug.in/ns/ext/time#frames");
        sequence.body.pad = 0;
    }
}

struct LiveInstance {
    raw: NonNull<crate::lv2_abi::Instance>,
    api: &'static Lilv,
    active: bool,
}

impl LiveInstance {
    fn handle(&self) -> Ptr {
        // SAFETY: the instance remains live until `drop`.
        unsafe { self.raw.as_ref().handle }
    }

    fn descriptor(&self) -> &lv2_sys::LV2_Descriptor {
        // SAFETY: Lilv provided this instance with a live descriptor, valid until it is freed.
        unsafe { &*self.raw.as_ref().descriptor }
    }

    fn activate(&mut self) {
        if let Some(activate) = self.descriptor().activate {
            // SAFETY: all required ports have been connected and the instance is live.
            unsafe { activate(self.handle()) };
        }
        self.active = true;
    }

    fn deactivate(&mut self) {
        if self.active {
            if let Some(deactivate) = self.descriptor().deactivate {
                // SAFETY: the live instance has previously been activated.
                unsafe { deactivate(self.handle()) };
            }
            self.active = false;
        }
    }
}

impl Drop for LiveInstance {
    fn drop(&mut self) {
        self.deactivate();
        // SAFETY: the instance is live and only this wrapper owns it.
        unsafe { (self.api.instance_free)(self.raw.as_ptr()) };
    }
}

struct Audio {
    instance: LiveInstance, // drop before the buffers it uses
    buffers: Vec<PortBuffer>,
}

pub(crate) struct Lv2Backend {
    audio: UnsafeCell<Audio>, // drop before features
    handle: Ptr,
    features: Box<Features>,
    controls: Vec<ControlInfo>,
    params: Parameters,
    input: Vec<usize>,
    output: Vec<usize>,
    latency_port: Option<usize>,
    latency: AtomicUsize,
    block: usize,
    sequence_id: u32,
    chunk_id: u32,
    uri: CString,
    ui: Option<ui::Metadata>,
    editor: RefCell<Option<ui::LiveUi>>,
    ui_feedback: ui::Feedback,
}

pub(crate) fn load(path: &Path, id: &str, rate: f64, block: usize) -> Result<Lv2Backend, Error> {
    let (world, bundle) = World::for_bundle(path)?;
    let api = world.api;
    let uri = CString::new(id).map_err(|_| Error::NotAPlugin("invalid LV2 URI".into()))?;
    let node = world.uri(&uri)?;
    let classes = Classes::new(&world)?;
    let mut buffers = Vec::new();
    let mut controls = Vec::new();
    let (mut input, mut output) = (Vec::new(), Vec::new());
    let features = Features::new(rate, block);
    let sequence_id = urid(c"http://lv2plug.in/ns/ext/atom#Sequence");
    let chunk_id = urid(c"http://lv2plug.in/ns/ext/atom#Chunk");
    // SAFETY: all Lilv pointers below refer to this live world or are newly owned values.
    let (mut instance, latency_port, ui) = unsafe {
        let plugin = (api.plugins_get_by_uri)(world.plugins(), node.ptr());
        if plugin.is_null() || !(api.node_equals)((api.plugin_get_bundle_uri)(plugin), bundle.ptr())
        {
            return Err(Error::NotAPlugin(format!(
                "no LV2 plug-in `{id}` in this bundle"
            )));
        }
        if !classes.audio_effect(api, plugin) {
            return Err(Error::NotAnEffect);
        }
        let required = (api.plugin_get_required_features)(plugin);
        if !required.is_null() {
            let mut unsupported = None;
            let mut iter = (api.nodes_begin)(required);
            while !(api.nodes_is_end)(required, iter) {
                let node = (api.nodes_get)(required, iter);
                let feat = (api.node_as_string)(node);
                if !feat.is_null() {
                    let feat = CStr::from_ptr(feat);
                    if ![MAP, UNMAP, OPTIONS, BOUNDED, SEPARATE].contains(&feat) {
                        unsupported = Some(feat.to_string_lossy().into_owned());
                        break;
                    }
                }
                iter = (api.nodes_next)(required, iter);
            }
            (api.nodes_free)(required);
            if let Some(feat) = unsupported {
                return Err(Error::NotAPlugin(format!(
                    "unsupported required LV2 feature: {feat}"
                )));
            }
        }
        let ports = (api.plugin_get_num_ports)(plugin);
        if ports > MAX_PORTS {
            return Err(Error::Refused("connect too many LV2 ports"));
        }
        for index in 0..ports {
            let port = (api.plugin_get_port_by_index)(plugin, index);
            if port.is_null() {
                return Err(Error::Refused("connect a missing LV2 port"));
            }
            let is = |class: &Node| (api.port_is_a)(plugin, port, class.ptr());
            let has = |property: &Node| (api.port_has_property)(plugin, port, property.ptr());
            let port_buffer = if is(&classes.audio) && is(&classes.input) {
                input.push(index as usize);
                PortBuffer::Audio(vec![0.0; block])
            } else if is(&classes.audio) && is(&classes.output) {
                output.push(index as usize);
                PortBuffer::Audio(vec![0.0; block])
            } else if is(&classes.control) {
                let mut value = 0.0;
                if is(&classes.input) {
                    let [mut default, mut min, mut max] = [ptr::null_mut(); 3];
                    (api.port_get_range)(plugin, port, &mut default, &mut min, &mut max);
                    let read = |raw| Node::take(api, raw).and_then(|node| node.number());
                    let default = read(default);
                    let min = read(min).unwrap_or(0.0);
                    let max = read(max).unwrap_or(1.0);
                    let scale = if has(&classes.sample_rate) {
                        rate as f32
                    } else {
                        1.0
                    };
                    let control = ControlInfo {
                        name: Node::take(api, (api.port_get_name)(plugin, port))
                            .and_then(|node| node.text())
                            .unwrap_or_else(|| format!("Param {index}")),
                        port: index as usize,
                        min: min * scale,
                        max: max * scale,
                        default: default.unwrap_or(min) * scale,
                        toggled: has(&classes.toggled),
                        integer: has(&classes.integer),
                        log: false,
                    };
                    value = control.clamp(control.default);
                    controls.push(control);
                }
                PortBuffer::Control(value)
            } else if is(&classes.atom) && (is(&classes.input) || is(&classes.output)) {
                PortBuffer::Atom {
                    data: vec![0; ATOM_BYTES / 8],
                    output: is(&classes.output),
                }
            } else if has(&classes.optional) {
                PortBuffer::Optional
            } else {
                return Err(Error::NotAPlugin(format!(
                    "unsupported required LV2 port {index}"
                )));
            };
            buffers.push(port_buffer);
        }
        let provided = features.list();
        let mut pointers = [ptr::null(); 6];
        for (slot, value) in pointers.iter_mut().zip(&provided) {
            *slot = ptr::from_ref(value);
        }
        let raw = NonNull::new((api.plugin_instantiate)(plugin, rate, pointers.as_ptr()))
            .ok_or(Error::Refused("instantiate the LV2 plug-in"))?;
        let latency = (api.plugin_has_latency)(plugin)
            .then(|| (api.plugin_get_latency_port_index)(plugin) as usize);
        (
            LiveInstance {
                raw,
                api,
                active: false,
            },
            latency,
            ui::metadata(&world, plugin),
        )
    };
    let connect = instance
        .descriptor()
        .connect_port
        .ok_or(Error::Refused("connect LV2 ports"))?;
    if instance.descriptor().run.is_none() {
        return Err(Error::Refused("run the LV2 plug-in"));
    }
    for (index, buffer) in buffers.iter_mut().enumerate() {
        buffer.init_atom(sequence_id, chunk_id);
        // SAFETY: the index and buffer come from the descriptor; addresses stay stable until
        // the instance is freed. Null is only used for a port marked connectionOptional.
        unsafe { connect(instance.handle(), index as u32, buffer.pointer()) };
    }
    instance.activate();
    let handle = instance.handle();
    let params = Parameters::new(
        controls
            .iter()
            .map(|c| ParamInfo {
                name: c.name.clone(),
                default: c.to_norm(c.default),
            })
            .collect(),
    );
    let backend = Lv2Backend {
        audio: UnsafeCell::new(Audio { instance, buffers }),
        handle,
        features,
        controls,
        params,
        input,
        output,
        latency_port,
        latency: AtomicUsize::new(0),
        block,
        sequence_id,
        chunk_id,
        uri,
        ui,
        editor: RefCell::new(None),
        ui_feedback: ui::Feedback::default(),
    };
    if latency_port.is_some() {
        backend.process(
            &mut vec![0.0; block],
            &mut vec![0.0; block],
            &[],
            &SongPosition::default(),
        );
        backend.reset();
    }
    Ok(backend)
}

impl Backend for Lv2Backend {
    fn params(&self) -> Vec<ParamInfo> {
        self.params.info()
    }
    fn main_param(&self, index: usize) -> f32 {
        self.params.get(index)
    }
    fn main_set_param(&self, index: usize, norm: f32) {
        self.params.set(index, norm);
    }
    fn main_text(&self, index: usize, norm: f32) -> String {
        self.controls
            .get(index)
            .map_or_else(String::new, |c| c.text(c.at_norm(norm)))
    }
    fn main_latency(&self) -> usize {
        self.latency.load(Ordering::Relaxed)
    }
    fn main_save(&self) -> Option<Vec<u8>> {
        Some(self.params.save())
    }
    fn main_load(&self, state: &[u8]) -> bool {
        self.params.restore(state)
    }

    fn process(
        &self,
        left: &mut [f32],
        right: &mut [f32],
        changes: &[(u32, f32)],
        _: &SongPosition,
    ) {
        let frames = left.len().min(right.len()).min(self.block);
        if frames == 0 {
            return;
        }
        let (left, right) = (&mut left[..frames], &mut right[..frames]);
        // SAFETY: `Backend` calls `process` and `reset` exclusively on the audio thread.
        let audio = unsafe { &mut *self.audio.get() };
        for &(index, norm) in changes {
            self.params.set(index as usize, norm);
        }
        for (index, control) in self.controls.iter().enumerate() {
            if let PortBuffer::Control(value) = &mut audio.buffers[control.port] {
                *value = control.at_norm(self.params.get(index));
            }
        }
        for (index, &port) in self.input.iter().enumerate() {
            if let PortBuffer::Audio(data) = &mut audio.buffers[port] {
                match index {
                    0 if self.input.len() == 1 => {
                        for (output, (l, r)) in data.iter_mut().zip(left.iter().zip(right.iter())) {
                            *output = 0.5 * (l + r);
                        }
                    }
                    0 => data[..frames].copy_from_slice(left),
                    1 => data[..frames].copy_from_slice(right),
                    _ => data[..frames].fill(0.0),
                }
            }
        }
        for buffer in &mut audio.buffers {
            buffer.init_atom(self.sequence_id, self.chunk_id);
        }
        if let Some(run) = audio.instance.descriptor().run {
            // SAFETY: every required port is connected and has room for `frames` samples.
            unsafe { run(audio.instance.handle(), frames as u32) };
        }
        if let PortBuffer::Audio(data) = &audio.buffers[self.output[0]] {
            left.copy_from_slice(&data[..frames]);
        }
        if let PortBuffer::Audio(data) =
            &audio.buffers[*self.output.get(1).unwrap_or(&self.output[0])]
        {
            right.copy_from_slice(&data[..frames]);
        }
        if let Some(PortBuffer::Control(value)) =
            self.latency_port.and_then(|p| audio.buffers.get(p))
        {
            self.latency.store(
                if (0.0..1.0e6).contains(value) {
                    *value as usize
                } else {
                    0
                },
                Ordering::Relaxed,
            );
        }
    }

    fn reset(&self) {
        // SAFETY: see `process`; `reset` has the same exclusive audio-thread contract.
        let instance = unsafe { &mut (*self.audio.get()).instance };
        instance.deactivate();
        instance.activate();
    }

    fn main_has_editor(&self) -> bool {
        self.ui.is_some()
    }

    fn main_editor_open(&self, parent: Ptr) -> Option<(u32, u32)> {
        let metadata = self.ui.as_ref()?;
        if metadata.is_gtk() {
            return None;
        }
        let live = ui::LiveUi::open(self, metadata, parent)?;
        let size = self.ui_feedback.take().unwrap_or((480, 320));
        *self.editor.borrow_mut() = Some(live);
        Some(size)
    }

    fn main_editor_is_gtk(&self) -> bool {
        self.ui.as_ref().is_some_and(ui::Metadata::is_gtk)
    }

    fn main_editor_open_gtk(&self, title: &str) -> Option<(u32, u32)> {
        let metadata = self.ui.as_ref()?;
        if !metadata.is_gtk() {
            return None;
        }
        let (live, size) = ui::LiveUi::open_gtk(self, metadata, title)?;
        *self.editor.borrow_mut() = Some(live);
        Some(size)
    }

    fn main_editor_close(&self) {
        self.editor.borrow_mut().take();
    }
    fn main_editor_resized(&self) -> Option<(u32, u32)> {
        self.ui_feedback.take()
    }
    fn main_editor_gtk_closed(&self) -> bool {
        self.editor
            .borrow()
            .as_ref()
            .is_some_and(ui::LiveUi::gtk_closed)
    }
    fn main_editor_gtk_resize(&self, size: (u32, u32)) {
        if let Some(editor) = self.editor.borrow().as_ref() {
            editor.gtk_resize(size);
        }
    }
    fn main_idle(&self) {
        if let Some(editor) = self.editor.borrow().as_ref() {
            editor.idle(&self.controls, &self.params);
        }
    }
}

impl Drop for Lv2Backend {
    fn drop(&mut self) {
        self.editor.get_mut().take(); // the UI may still use features and instance access
    }
}
