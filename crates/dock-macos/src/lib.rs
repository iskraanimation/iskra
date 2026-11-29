//! The menu of the app's icon in the macOS Dock, which muda does not make. macOS asks the
//! app's delegate for it (`applicationDockMenu:`); the delegate is winit's, which has no such
//! method, so one is added to its class, answering with a menu of muda's. Its items are chosen
//! as the menu bar's are, through muda's events. Elsewhere than on macOS there is nothing.

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicPtr, Ordering};

    use muda::{ContextMenu, Submenu};
    use objc2::runtime::{AnyObject, Imp, ProtocolObject, Sel};
    use objc2::{MainThreadMarker, sel};
    use objc2_app_kit::{NSApplication, NSApplicationDelegate};

    /// The NSMenu the delegate answers with.
    static MENU: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

    thread_local! {
        /// The menu of the Dock, kept alive on the main thread, where the system asks for it.
        static KEPT: RefCell<Option<Submenu>> = const { RefCell::new(None) };
    }

    /// The delegate's `applicationDockMenu:`.
    extern "C-unwind" fn dock_menu(_delegate: *mut AnyObject, _selector: Sel, _app: *mut AnyObject) -> *mut AnyObject {
        MENU.load(Ordering::Acquire).cast()
    }

    /// Make `menu` the menu of the app's icon in the Dock, kept from here on. To be called on
    /// the main thread once the app is there. Says whether it is: not off the main thread,
    /// without a delegate, or where the delegate's class answers already.
    pub fn set_dock_menu(menu: &Submenu) -> bool {
        let Some(mtm) = MainThreadMarker::new() else { return false };
        let app = NSApplication::sharedApplication(mtm);
        let Some(delegate) = app.delegate() else { return false };
        let ns_menu = menu.ns_menu();
        // Kept first, and given second: the system never sees a menu that may go.
        KEPT.with(|kept| *kept.borrow_mut() = Some(menu.clone()));
        MENU.store(ns_menu, Ordering::Release);
        // SAFETY: the delegate is a live object, so its class is; the method added takes the
        // receiver, the selector and one object and returns one ("@@:@"), as `dock_menu` does,
        // and the menu it returns is kept above for as long as the process lives. A class that
        // has the method already is left as it is, and `class_addMethod` says so.
        let added = unsafe {
            let object = (&*delegate as *const ProtocolObject<dyn NSApplicationDelegate>).cast::<AnyObject>();
            let class = objc2::ffi::object_getClass(object).cast_mut();
            let imp = std::mem::transmute::<extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject, Imp>(dock_menu);
            objc2::ffi::class_addMethod(class, sel!(applicationDockMenu:), imp, c"@@:@".as_ptr()).as_bool()
        };
        if added {
            // The system notes what a delegate answers when it is given one: given again, it
            // asks anew.
            app.setDelegate(Some(&delegate));
        }
        added
    }
}

#[cfg(target_os = "macos")]
pub use macos::set_dock_menu;
