//! Write Windows user-mode (UMDF 2) filter drivers in safe Rust.
//!
//! A filter driver sits on top of another driver and can change the answers that come back.
//! Implement [`Filter`], then call [`filter_driver!`] once.
//!
//! Your code never holds a request, only borrows its answer. The library sends every request on
//! and completes it exactly once, so a request can't be lost, completed twice, or used too late.
//!
//! # Example
//!
//! Counts button presses and leaves them as they are. The crate must be a `cdylib`.
//!
//! ```no_run
//! use std::sync::atomic::{AtomicU32, Ordering};
//! use umdf_filter::{Action, Answer, Device, Filter, filter_driver, hid};
//!
//! struct Counter(AtomicU32);
//!
//! impl Filter for Counter {
//!     fn new(_device: &Device) -> Self {
//!         Self(AtomicU32::new(0))
//!     }
//!
//!     fn on_request(&self, code: u32) -> Action {
//!         match code {
//!             hid::READ_REPORT => Action::ForwardAndEdit,
//!             _ => Action::Forward,
//!         }
//!     }
//!
//!     fn on_answer(&self, _code: u32, _answer: &mut Answer<'_>) {
//!         self.0.fetch_add(1, Ordering::Relaxed);
//!     }
//! }
//!
//! filter_driver!(Counter);
//! # fn main() {}
//! ```
//!
//! # What it doesn't do
//!
//! - It only sees device control requests. Reads and writes pass through untouched.
//! - It can't hold on to a request and answer it later.
//! - It is for user-mode drivers only, and has only been built for 64-bit Intel and AMD PCs.

mod answer;
mod device;
pub mod hid;
#[doc(hidden)]
pub mod raw;

pub use answer::{Answer, NotSaved};
pub use device::Device;

/// What to do with a request on its way down to the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Pass it on. [`Filter::on_answer`] is not called.
    Forward,
    /// Pass it on, then call [`Filter::on_answer`] if the device answers successfully.
    ForwardAndEdit,
    /// Don't pass it on. [`Filter::on_answer`] is called with an empty answer to fill in.
    AnswerNow,
}

/// A filter driver. Windows makes one value for each device the driver sits on, so its fields can
/// remember things about that device.
///
/// Windows may call it from several threads at once, so fields that change need a lock or an
/// atomic. The value is dropped when the device goes away.
///
/// Windows can unload the driver after that, so stop any threads you started in `Drop`.
pub trait Filter: Send + Sync + Sized + 'static {
    /// Called when a device appears.
    ///
    /// If this panics, all of that device's requests pass straight through.
    fn new(device: &Device) -> Self;

    /// Called for each device control request. `code` is its control code, such as
    /// [`hid::READ_REPORT`]. Other kinds of request pass straight through.
    ///
    /// If this panics, the request is forwarded.
    fn on_request(&self, code: u32) -> Action;

    /// Called with the device's answer. It is not called if the request failed, was cancelled,
    /// or has no output buffer.
    ///
    /// If this panics, the request fails with `STATUS_UNSUCCESSFUL`.
    fn on_answer(&self, code: u32, answer: &mut Answer<'_>);
}

/// Makes this DLL a filter driver: `filter_driver!(MyFilter)`. Use this once per DLL.
#[macro_export]
macro_rules! filter_driver {
    ($filter:ty) => {
        #[allow(unsafe_code)]
        const _: () = {
            // SAFETY: Windows looks this name up in each driver, and a second use of the macro
            // in the same DLL fails to link.
            #[unsafe(export_name = "DriverEntry")]
            unsafe extern "system" fn driver_entry(
                driver: $crate::raw::PDRIVER_OBJECT,
                registry_path: $crate::raw::PCUNICODE_STRING,
            ) -> $crate::raw::NTSTATUS {
                // SAFETY: Windows calls this once with valid pointers, which are passed on.
                unsafe { $crate::raw::start::<$filter>(driver, registry_path) }
            }
        };
    };
}
