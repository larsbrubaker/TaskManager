//! Own IOKit registry references on the sampler thread.
use objc2_core_foundation::{CFDictionary, CFRetained, CFString, CFType};
use objc2_io_kit::*;
use std::ffi::CStr;

pub(crate) struct Object(io_object_t);
impl Drop for Object {
    fn drop(&mut self) {
        IOObjectRelease(self.0);
    }
}
impl Object {
    pub(super) fn service(&self) -> io_service_t {
        self.0
    }
    pub(crate) fn property(&self, key: &str) -> Option<CFRetained<CFType>> {
        // SAFETY: live registry entry and CFString key. Create returns a retained value.
        unsafe { IORegistryEntryCreateCFProperty(self.0, Some(&CFString::from_str(key)), None, 0) }
    }
    pub(crate) fn id(&self) -> Option<String> {
        let mut id = 0;
        // SAFETY: the output points at a writable u64 and the entry is retained.
        (unsafe { IORegistryEntryGetRegistryEntryID(self.0, &mut id) } == 0)
            .then(|| format!("iokit-{id:x}"))
    }
}

impl Object {
    pub(crate) fn services(class: &CStr) -> impl Iterator<Item = Self> {
        // SAFETY: class is NUL-terminated. Matching returns a mutable CF dictionary.
        let filter = unsafe { IOServiceMatching(class.as_ptr()) };
        Self::matching(filter.map(|f| CFRetained::<CFDictionary>::from(&f)))
    }
    pub(super) fn by_name(name: &CStr) -> Option<Self> {
        // SAFETY: name remains valid for this call. Zero selects the default main port.
        let filter = unsafe { IOBSDNameMatching(0, 0, name.as_ptr()) }?;
        Self::matching(Some(CFRetained::<CFDictionary>::from(&filter))).next()
    }
    fn matching(filter: Option<CFRetained<CFDictionary>>) -> impl Iterator<Item = Self> {
        let iter = filter.and_then(|dict| {
            let mut port = 0;
            // SAFETY: matching consumes the dictionary. port is writable.
            let status = unsafe { IOServiceGetMatchingServices(0, Some(dict), &mut port) };
            (status == 0 && port != 0).then(|| Self(port))
        });
        std::iter::from_fn(move || {
            let service = IOIteratorNext(iter.as_ref()?.0);
            (service != 0).then(|| Self(service))
        })
    }
    pub(super) fn parent(&self) -> Option<Self> {
        let mut parent = 0;
        // SAFETY: retained child, static service plane, writable output.
        let status = unsafe {
            IORegistryEntryGetParentEntry(
                self.0,
                kIOServicePlane.as_ptr().cast_mut().cast(),
                &mut parent,
            )
        };
        (status == 0 && parent != 0).then(|| Self(parent))
    }
    pub(super) fn is(&self, class: &CStr) -> bool {
        // SAFETY: IOKit accepts a NUL-terminated read-only class name.
        unsafe { IOObjectConformsTo(self.0, class.as_ptr().cast_mut().cast()) }
    }
    pub(super) fn same(&self, other: &Self) -> bool {
        IOObjectIsEqualTo(self.0, other.0)
    }
}
