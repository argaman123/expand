//! Offers on the Mac's clipboard ([`super`]): one item per file, whose URL macOS asks for when it is
//! pasted ("promised" data). macOS asks on the app's main thread, which waits meanwhile; sharing
//! runs on its own.
//!
//! An offer is for this Mac only: for Universal Clipboard (the user's other Apple devices) macOS
//! itself asks for a file's URL as soon as it is offered, so the contents would cross at once, as
//! if there were no offer. It can't be refused: macOS never asks again after an answer with
//! nothing in it.

use super::{Fetch, Kind};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, AnyThread, DefinedClass};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardContentsOptions, NSPasteboardItem, NSPasteboardItemDataProvider, NSPasteboardType,
    NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeTIFF, NSPasteboardWriting,
};
use objc2_foundation::{NSArray, NSData, NSObject, NSObjectProtocol, NSString, NSURL};
use std::sync::Mutex;

/// The change our last offer made. Locked while an offer is being put there, so nobody takes it
/// for a copy of someone's in between.
static OURS: Mutex<Option<u64>> = Mutex::new(None);

struct Promise {
    kind: Kind,
    /// Which of the files this item is.
    file: usize,
    fetch: Fetch,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ExpandClipboardPromise"]
    #[ivars = Promise]
    struct Provider;

    unsafe impl NSObjectProtocol for Provider {}

    unsafe impl NSPasteboardItemDataProvider for Provider {
        #[unsafe(method(pasteboard:item:provideDataForType:))]
        fn provide(&self, _board: Option<&NSPasteboard>, item: &NSPasteboardItem, wanted: &NSPasteboardType) {
            let promise = self.ivars();
            let Some(path) = (promise.fetch)().and_then(|paths| paths.get(promise.file).cloned()) else { return };
            match promise.kind {
                Kind::Files(_) => {
                    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
                    if let Some(text) = url.absoluteString() {
                        item.setString_forType(&text, wanted);
                    }
                }
                Kind::Image => {
                    if let Ok(png) = std::fs::read(&path) {
                        item.setData_forType(&NSData::with_bytes(&png), wanted);
                    }
                }
            }
        }
    }
);

impl Provider {
    fn new(promise: Promise) -> Retained<Provider> {
        let this = Provider::alloc().set_ivars(promise);
        unsafe { msg_send![super(this), init] }
    }
}

fn on_main_thread(work: impl FnOnce() + Send + 'static) {
    use std::ffi::c_void;
    extern "C" {
        static _dispatch_main_q: c_void;
        fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    }
    extern "C" fn run(context: *mut c_void) {
        let work = unsafe { Box::from_raw(context as *mut Box<dyn FnOnce() + Send>) };
        work();
    }
    let work: Box<dyn FnOnce() + Send> = Box::new(work);
    unsafe { dispatch_async_f(&_dispatch_main_q, Box::into_raw(Box::new(work)) as *mut c_void, run) };
}

pub fn offer(kind: Kind, fetch: Fetch) {
    on_main_thread(move || {
        let mut ours = OURS.lock().unwrap();
        let (count, wanted) = match kind {
            Kind::Files(n) => (n, unsafe { NSPasteboardTypeFileURL }),
            Kind::Image => (1, unsafe { NSPasteboardTypePNG }),
        };
        let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = (0..count)
            .map(|file| {
                let item = NSPasteboardItem::new();
                let provider = Provider::new(Promise { kind, file, fetch: fetch.clone() });
                // The item keeps its provider until it has given everything or is replaced.
                item.setDataProvider_forTypes(ProtocolObject::from_ref(&*provider), &NSArray::from_slice(&[wanted]));
                ProtocolObject::from_retained(item)
            })
            .collect();
        let board = NSPasteboard::generalPasteboard();
        board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
        if !board.writeObjects(&NSArray::from_retained_slice(&items)) {
            crate::sharelog::line("clipboard: an offer could NOT be put on the clipboard".to_string());
        }
        *ours = Some(board.changeCount() as u64);
    });
}

pub fn withdraw() {
    on_main_thread(|| {
        let mut ours = OURS.lock().unwrap();
        let board = NSPasteboard::generalPasteboard();
        if ours.take() == Some(board.changeCount() as u64) {
            board.clearContents();
        }
    });
}

pub fn is_ours(count: u64) -> bool {
    *OURS.lock().unwrap() == Some(count)
}

/// Whether an image is on the clipboard, without reading it.
pub fn has_image() -> bool {
    let kinds = unsafe { [NSPasteboardTypePNG, NSPasteboardTypeTIFF] };
    NSPasteboard::generalPasteboard().availableTypeFromArray(&NSArray::from_slice(&kinds)).is_some()
}
