//! The pointer on macOS: one of gevrek's own sets in place of the
//! system's pointers (`desktop.cursor`), for every program, for as long as
//! gevrek runs.
//!
//! macOS has no public way to do this. The window server has calls of its
//! own for it, which Mousecape found out and has used for years; they are
//! looked up by name, and where they are not there, or say no, the pointer
//! stays the system's and the log says so. Nothing is written anywhere:
//! the system's pointers come back when gevrek stops, and with the next
//! login in any case.

use crate::ffi::{CFArrayRef, CFTypeRef, CGPoint, CGSize, Cf};
use gevrek_cursors::{picture, CursorSet, Shape, FRAME_MS};
use gevrek_model::cursor::CursorConfig;
use std::ffi::{c_void, CStr};
use std::sync::OnceLock;

type Connection = i32;
type CgError = i32;

struct Api {
    connection: unsafe extern "C" fn() -> Connection,
    register: unsafe extern "C" fn(
        Connection,
        *const i8,
        bool,
        bool,
        CGSize,
        CGPoint,
        usize,
        f64,
        CFArrayRef,
        *mut i32,
    ) -> CgError,
    unregister_all: unsafe extern "C" fn(Connection) -> CgError,
    set: unsafe extern "C" fn(Connection, i32) -> CgError,
}

extern "C" {
    fn dlsym(handle: *mut c_void, name: *const i8) -> *mut c_void;
}

/// Every library that is loaded (`RTLD_DEFAULT`): Core Graphics is, which
/// brings these calls with it.
const LOADED: *mut c_void = -2isize as *mut c_void;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    static kCGColorSpaceSRGB: CFTypeRef;
    fn CGColorSpaceCreateWithName(name: CFTypeRef) -> CFTypeRef;
    fn CGDataProviderCreateWithCFData(data: CFTypeRef) -> CFTypeRef;
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: CFTypeRef,
        bitmap_info: u32,
        provider: CFTypeRef,
        decode: *const f64,
        should_interpolate: bool,
        intent: i32,
    ) -> CFTypeRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFTypeArrayCallBacks: c_void;
    fn CFDataCreate(alloc: CFTypeRef, bytes: *const u8, length: isize) -> CFTypeRef;
    fn CFArrayCreate(
        alloc: CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        callbacks: *const c_void,
    ) -> CFArrayRef;
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let call = |name: &CStr| {
            // SAFETY: a name that ends with a zero, among what is loaded.
            let found = unsafe { dlsym(LOADED, name.as_ptr().cast()) };
            (!found.is_null()).then_some(found)
        };
        // SAFETY: the signatures are the ones Mousecape declares and calls
        // them with (CGSInternal/CGSCursor.h, CGSConnection.h).
        unsafe {
            Some(Api {
                connection: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn() -> Connection,
                >(call(c"CGSMainConnectionID")?),
                register: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(
                        Connection,
                        *const i8,
                        bool,
                        bool,
                        CGSize,
                        CGPoint,
                        usize,
                        f64,
                        CFArrayRef,
                        *mut i32,
                    ) -> CgError,
                >(call(c"CGSRegisterCursorWithImages")?),
                unregister_all: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Connection) -> CgError,
                >(call(c"CoreCursorUnregisterAll")?),
                set: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(Connection, i32) -> CgError,
                >(call(c"CoreCursorSet")?),
            })
        }
    })
    .as_ref()
}

/// The system's pointers by the window server's names for them, and what
/// each is given. (Those that count, take a picture or go up in smoke are
/// left as they are.)
const SYSTEM: [(&CStr, Shape); 41] = [
    (c"com.apple.coregraphics.Arrow", Shape::Arrow),
    (c"com.apple.coregraphics.ArrowCtx", Shape::Menu),
    (c"com.apple.coregraphics.IBeam", Shape::Text),
    (c"com.apple.coregraphics.IBeamXOR", Shape::Text),
    (c"com.apple.coregraphics.Alias", Shape::Alias),
    (c"com.apple.coregraphics.Copy", Shape::Copy),
    (c"com.apple.coregraphics.Move", Shape::Move),
    (c"com.apple.coregraphics.Wait", Shape::Wait),
    (c"com.apple.cursor.2", Shape::Alias),
    (c"com.apple.cursor.3", Shape::NotAllowed),
    (c"com.apple.cursor.4", Shape::Progress),
    (c"com.apple.cursor.5", Shape::Copy),
    (c"com.apple.cursor.7", Shape::Crosshair),
    (c"com.apple.cursor.8", Shape::Crosshair),
    (c"com.apple.cursor.11", Shape::Grabbing),
    (c"com.apple.cursor.12", Shape::Grab),
    (c"com.apple.cursor.13", Shape::Hand),
    (c"com.apple.cursor.17", Shape::ColResize),
    (c"com.apple.cursor.18", Shape::ColResize),
    (c"com.apple.cursor.19", Shape::ColResize),
    (c"com.apple.cursor.20", Shape::Cell),
    (c"com.apple.cursor.21", Shape::RowResize),
    (c"com.apple.cursor.22", Shape::RowResize),
    (c"com.apple.cursor.23", Shape::RowResize),
    (c"com.apple.cursor.24", Shape::Menu),
    (c"com.apple.cursor.26", Shape::VerticalText),
    (c"com.apple.cursor.27", Shape::ResizeEw),
    (c"com.apple.cursor.28", Shape::ResizeEw),
    (c"com.apple.cursor.29", Shape::ResizeNesw),
    (c"com.apple.cursor.30", Shape::ResizeNesw),
    (c"com.apple.cursor.31", Shape::ResizeNs),
    (c"com.apple.cursor.32", Shape::ResizeNs),
    (c"com.apple.cursor.33", Shape::ResizeNwse),
    (c"com.apple.cursor.34", Shape::ResizeNwse),
    (c"com.apple.cursor.35", Shape::ResizeNwse),
    (c"com.apple.cursor.36", Shape::ResizeNs),
    (c"com.apple.cursor.37", Shape::ResizeNesw),
    (c"com.apple.cursor.38", Shape::ResizeEw),
    (c"com.apple.cursor.40", Shape::Help),
    (c"com.apple.cursor.42", Shape::ZoomIn),
    (c"com.apple.cursor.43", Shape::ZoomOut),
];

/// The pointer as it was put on.
#[derive(Debug, Default)]
pub struct Pointer {
    given: Option<(CursorSet, u32)>,
}

impl Pointer {
    /// Make the system's pointers what the configuration asks for.
    pub fn follow(&mut self, config: &CursorConfig) {
        if config.set == CursorSet::System {
            self.restore();
            return;
        }
        let wanted = (config.set, config.logical_size());
        if self.given == Some(wanted) {
            return;
        }
        let Some(api) = api() else {
            log::warn!("This macOS has no way to change the pointer: it stays the system's");
            return;
        };
        let refused = SYSTEM
            .iter()
            .filter(|(name, shape)| !give(api, name, *shape, wanted))
            .count();
        // (Noted in any case: what was put on is taken off again.)
        self.given = Some(wanted);
        if refused == 0 {
            log::info!("The pointer is gevrek's set '{}'", wanted.0.title());
        } else {
            log::warn!("macOS refused {refused} of the pointer's pictures");
        }
    }

    /// The system's own pointers again, where they are not.
    pub fn restore(&mut self) {
        if self.given.take().is_none() {
            return;
        }
        let Some(api) = api() else { return };
        // SAFETY: the calls take numbers only.
        unsafe {
            let connection = (api.connection)();
            let error = (api.unregister_all)(connection);
            if error != 0 {
                log::warn!("The system's own pointers were not put back (error {error})");
                return;
            }
            // (Each shown once, so that the server draws its own anew.)
            for number in 0..45 {
                (api.set)(connection, number);
            }
        }
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Every moment of a shape below the one before, as one image `scale`
/// pixels a point, which is how the window server takes them.
fn strip(set: CursorSet, shape: Shape, size: u32) -> Option<Cf> {
    let frames = (0..shape.frames())
        .map(|frame| picture(set, shape, size, frame))
        .collect::<Option<Vec<_>>>()?;
    let side = frames.first()?.side as usize;
    let pixels: Vec<u8> = frames.into_iter().flat_map(|frame| frame.pixels).collect();
    // The colours are multiplied by the alpha, which comes last.
    const PREMULTIPLIED_LAST: u32 = 1;
    // SAFETY: the data is copied from a buffer of the length given; every
    // object is owned by a `Cf` as soon as it is made; the image's rows
    // and height are the buffer's.
    unsafe {
        let data = Cf::owned(CFDataCreate(
            std::ptr::null(),
            pixels.as_ptr(),
            pixels.len() as isize,
        ))?;
        let provider = Cf::owned(CGDataProviderCreateWithCFData(data.as_ptr()))?;
        let space = Cf::owned(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))?;
        Cf::owned(CGImageCreate(
            side,
            pixels.len() / (side * 4),
            8,
            32,
            side * 4,
            space.as_ptr(),
            PREMULTIPLIED_LAST,
            provider.as_ptr(),
            std::ptr::null(),
            false,
            0,
        ))
    }
}

fn give(api: &Api, name: &CStr, shape: Shape, (set, size): (CursorSet, u32)) -> bool {
    let Some(first) = picture(set, shape, size, 0) else {
        return false;
    };
    // For displays of one pixel a point, and of two.
    let Some(images) = [size, size * 2]
        .into_iter()
        .map(|size| strip(set, shape, size))
        .collect::<Option<Vec<Cf>>>()
    else {
        return false;
    };
    let raw: Vec<CFTypeRef> = images.iter().map(Cf::as_ptr).collect();
    let side = f64::from(first.side);
    let mut seed = 0;
    // SAFETY: the array holds a reference to each image; the name ends
    // with a zero; all of it outlives the call.
    unsafe {
        let Some(array) = Cf::owned(CFArrayCreate(
            std::ptr::null(),
            raw.as_ptr(),
            raw.len() as isize,
            &raw const kCFTypeArrayCallBacks,
        )) else {
            return false;
        };
        (api.register)(
            (api.connection)(),
            name.as_ptr().cast(),
            true,
            true,
            CGSize {
                width: side,
                height: side,
            },
            CGPoint {
                x: f64::from(first.hot.0),
                y: f64::from(first.hot.1),
            },
            shape.frames(),
            f64::from(FRAME_MS) / 1000.0,
            array.as_ptr(),
            &mut seed,
        ) == 0
    }
}
