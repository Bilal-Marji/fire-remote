//! Everything `unsafe`: the calls between Windows' driver framework and the safe API.
//! Public only so that `filter_driver!` can use it.
#![allow(missing_docs)]

use core::marker::PhantomData;
use core::mem::forget;
use core::ptr::{null_mut, without_provenance_mut};
use std::panic::{AssertUnwindSafe, catch_unwind};

use wdk_sys::{
    _WDF_EXECUTION_LEVEL, _WDF_IO_QUEUE_DISPATCH_TYPE, _WDF_REQUEST_SEND_OPTIONS_FLAGS,
    _WDF_SYNCHRONIZATION_SCOPE, _WDF_TRI_STATE, DEVICE_REGISTRY_PROPERTY, KEY_READ, KEY_SET_VALUE,
    NT_SUCCESS, PLUGPLAY_REGKEY_DEVICE, PWDF_REQUEST_COMPLETION_PARAMS, PWDFDEVICE_INIT,
    REG_BINARY, STATUS_BUFFER_TOO_SMALL, STATUS_INVALID_PARAMETER, STATUS_SUCCESS,
    STATUS_UNSUCCESSFUL, ULONG, UNICODE_STRING, WDF_DRIVER_CONFIG, WDF_IO_QUEUE_CONFIG,
    WDF_NO_HANDLE, WDF_NO_OBJECT_ATTRIBUTES, WDF_OBJECT_ATTRIBUTES, WDF_OBJECT_CONTEXT_TYPE_INFO,
    WDF_REGKEY_DEVICE_SUBKEY, WDF_REQUEST_SEND_OPTIONS, WDFCONTEXT, WDFDEVICE, WDFDRIVER,
    WDFIOTARGET, WDFKEY, WDFMEMORY, WDFOBJECT, WDFQUEUE, WDFREQUEST,
    call_unsafe_wdf_function_binding,
};
pub use wdk_sys::{NTSTATUS, PCUNICODE_STRING, PDRIVER_OBJECT};

use crate::{Action, Answer, Device, Filter};

const fn size<T>() -> ULONG {
    assert!(size_of::<T>() <= ULONG::MAX as usize);
    size_of::<T>() as ULONG
}

/// # Safety
/// Call only from `DriverEntry`, with the pointers Windows passed to it.
pub unsafe fn start<F: Filter>(driver: PDRIVER_OBJECT, path: PCUNICODE_STRING) -> NTSTATUS {
    let mut config = WDF_DRIVER_CONFIG {
        Size: size::<WDF_DRIVER_CONFIG>(),
        EvtDriverDeviceAdd: Some(device_add::<F>),
        ..WDF_DRIVER_CONFIG::default()
    };
    // SAFETY: the caller passes valid pointers, and `config` lives through the call.
    unsafe {
        call_unsafe_wdf_function_binding!(
            WdfDriverCreate,
            driver,
            path,
            WDF_NO_OBJECT_ATTRIBUTES,
            &mut config,
            WDF_NO_HANDLE.cast::<WDFDRIVER>(),
        )
    }
}

/// A device that is certain to exist for as long as `'a`.
#[derive(Debug)]
pub struct LiveDevice<'a>(WDFDEVICE, PhantomData<&'a ()>);

impl LiveDevice<'_> {
    /// Writes a value to the driver's own registry key for this device.
    pub(crate) fn save(&self, name: &str, data: &[u8]) -> Result<(), NTSTATUS> {
        // The driver's subkey is the only place a user-mode driver may write to.
        const OWN_KEY: ULONG = PLUGPLAY_REGKEY_DEVICE | WDF_REGKEY_DEVICE_SUBKEY;
        // Windows' user-mode framework reads the name up to a 0, even though the length is given too.
        let mut name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let (Ok(name_len), Ok(len)) = (u16::try_from(name.len() * 2), ULONG::try_from(data.len()))
        else {
            return Err(STATUS_INVALID_PARAMETER);
        };
        let name = UNICODE_STRING {
            Length: name_len - 2,
            MaximumLength: name_len,
            Buffer: name.as_mut_ptr(),
        };
        let mut key: WDFKEY = null_mut();
        // SAFETY: the device exists while `self` does, and `key` receives a handle.
        let status = unsafe {
            call_unsafe_wdf_function_binding!(
                WdfDeviceOpenRegistryKey,
                self.0,
                OWN_KEY,
                KEY_READ | KEY_SET_VALUE,
                WDF_NO_OBJECT_ATTRIBUTES,
                &mut key,
            )
        };
        if !NT_SUCCESS(status) {
            return Err(status);
        }
        // SAFETY: `key` is open, and `name` and `data` live through the call, which only reads them.
        let status = unsafe {
            call_unsafe_wdf_function_binding!(
                WdfRegistryAssignValue,
                key,
                &name,
                REG_BINARY,
                len,
                data.as_ptr().cast_mut().cast(),
            )
        };
        // SAFETY: we opened `key`, and it is not used after this.
        unsafe { call_unsafe_wdf_function_binding!(WdfRegistryClose, key) };
        if NT_SUCCESS(status) {
            Ok(())
        } else {
            Err(status)
        }
    }
}

/// Runs the driver author's code. Returns `None` if it panics.
fn guard<T>(f: impl FnOnce() -> T) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(value) => Some(value),
        Err(payload) => {
            // Dropping it could panic again, out here where nothing would catch it.
            forget(payload);
            None
        }
    }
}

/// The memory the framework keeps with each device: a pointer to its filter, null until set.
struct TypeInfo(WDF_OBJECT_CONTEXT_TYPE_INFO);
// SAFETY: it is never changed, and its pointers are to statics.
unsafe impl Sync for TypeInfo {}
static CONTEXT: TypeInfo = TypeInfo(WDF_OBJECT_CONTEXT_TYPE_INFO {
    Size: size::<WDF_OBJECT_CONTEXT_TYPE_INFO>(),
    ContextName: c"umdf-filter".as_ptr(),
    ContextSize: size_of::<*mut ()>(),
    UniqueType: &raw const CONTEXT.0,
    EvtDriverGetUniqueContextType: None,
});

/// Where a device's filter pointer is kept.
///
/// # Safety
/// `device` must be a device made by `device_add::<F>` that still exists.
unsafe fn slot<F: Filter>(device: WDFOBJECT) -> *mut *mut F {
    // SAFETY: the caller passes a live device, and it was created with this context type.
    unsafe {
        call_unsafe_wdf_function_binding!(
            WdfObjectGetTypedContextWorker,
            device,
            &raw const CONTEXT.0,
        )
    }
    .cast()
}

extern "C" fn device_add<F: Filter>(_: WDFDRIVER, mut init: PWDFDEVICE_INIT) -> NTSTATUS {
    // SAFETY: `init` comes from the framework and has not been used to create a device yet.
    unsafe { call_unsafe_wdf_function_binding!(WdfFdoInitSetFilter, init) };
    // SAFETY: as above.
    let info = unsafe { describe(init) };

    let mut attributes = WDF_OBJECT_ATTRIBUTES {
        Size: size::<WDF_OBJECT_ATTRIBUTES>(),
        EvtDestroyCallback: Some(device_destroy::<F>),
        ExecutionLevel: _WDF_EXECUTION_LEVEL::WdfExecutionLevelInheritFromParent,
        SynchronizationScope: _WDF_SYNCHRONIZATION_SCOPE::WdfSynchronizationScopeInheritFromParent,
        ContextTypeInfo: &raw const CONTEXT.0,
        ..WDF_OBJECT_ATTRIBUTES::default()
    };
    let mut device: WDFDEVICE = null_mut();
    // SAFETY: `init` is still unused, `attributes` lives through the call, and `device` receives
    // the new handle.
    let status = unsafe {
        call_unsafe_wdf_function_binding!(WdfDeviceCreate, &mut init, &mut attributes, &mut device)
    };
    if !NT_SUCCESS(status) {
        return status;
    }

    if let Some(filter) = guard(|| Box::new(F::new(&info))) {
        // SAFETY: `device` was just created by us.
        let slot = unsafe { slot::<F>(device.cast()) };
        // SAFETY: the slot is ours alone, because no request can arrive before the queue exists.
        unsafe { slot.write(Box::into_raw(filter)) };
    }

    let mut queue = WDF_IO_QUEUE_CONFIG {
        Size: size::<WDF_IO_QUEUE_CONFIG>(),
        DispatchType: _WDF_IO_QUEUE_DISPATCH_TYPE::WdfIoQueueDispatchParallel,
        // Requests keep flowing while the device sleeps; the driver below handles power.
        PowerManaged: _WDF_TRI_STATE::WdfFalse,
        DefaultQueue: 1,
        EvtIoDeviceControl: Some(io_device_control::<F>),
        ..WDF_IO_QUEUE_CONFIG::default()
    };
    // What C's WDF_IO_QUEUE_CONFIG_INIT_DEFAULT_QUEUE does for parallel queues: no limit.
    queue.Settings.Parallel.NumberOfPresentedRequests = ULONG::MAX;
    // SAFETY: `device` was just created, and `queue` lives through the call.
    unsafe {
        call_unsafe_wdf_function_binding!(
            WdfIoQueueCreate,
            device,
            &mut queue,
            WDF_NO_OBJECT_ATTRIBUTES,
            WDF_NO_HANDLE.cast::<WDFQUEUE>(),
        )
    }
}

/// Asks Windows what the device is. Empty if it doesn't say.
///
/// # Safety
/// `init` must come from the framework and not have been used to create a device yet.
unsafe fn describe(init: PWDFDEVICE_INIT) -> Device {
    let mut list = vec![0u16; 1024];
    // The list could grow between two tries, so allow a few.
    for _ in 0..8 {
        let mut bytes = 0;
        // SAFETY: the caller vouches for `init`, and the length describes `list`.
        let status = unsafe {
            call_unsafe_wdf_function_binding!(
                WdfFdoInitQueryProperty,
                init,
                DEVICE_REGISTRY_PROPERTY::DevicePropertyHardwareID,
                (list.len() * 2) as ULONG,
                list.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        let used = (bytes as usize).div_ceil(2);
        if NT_SUCCESS(status) {
            return Device::from_id_list(&list[..used.min(list.len())]);
        }
        if status != STATUS_BUFFER_TOO_SMALL {
            break;
        }
        list = vec![0; used];
    }
    Device::default()
}

extern "C" fn device_destroy<F: Filter>(device: WDFOBJECT) {
    // SAFETY: the framework calls this once per device, while its memory still exists.
    let slot = unsafe { slot::<F>(device) };
    // SAFETY: the slot is valid, and nothing else runs for this device any more.
    let filter = unsafe { slot.replace(null_mut()) };
    if !filter.is_null() {
        // SAFETY: it came from `Box::into_raw`, and all requests that borrowed it are finished.
        let filter = unsafe { Box::from_raw(filter) };
        let _ = guard(|| drop(filter));
    }
}

/// The device's filter, or `None` if creating it failed.
///
/// # Safety
/// `device` must be a device made by `device_add::<F>`, and must outlive the borrow.
unsafe fn filter_of<'a, F: Filter>(device: WDFDEVICE) -> Option<&'a F> {
    // SAFETY: the caller vouches for `device`.
    let slot = unsafe { slot::<F>(device.cast()) };
    // SAFETY: the slot was set before the queue existed and changes only on destroy.
    let filter = unsafe { slot.read() };
    // SAFETY: null, or a filter that lives as long as the device.
    unsafe { filter.as_ref() }
}

extern "C" fn io_device_control<F: Filter>(
    queue: WDFQUEUE,
    request: WDFREQUEST,
    _output_len: usize,
    _input_len: usize,
    code: ULONG,
) {
    // SAFETY: `queue` is the live queue this request came from.
    let device = unsafe { call_unsafe_wdf_function_binding!(WdfIoQueueGetDevice, queue) };
    // SAFETY: an unfinished request keeps its device alive, and we made the device.
    let filter = unsafe { filter_of::<F>(device) };
    let action = filter
        .and_then(|f| guard(|| f.on_request(code)))
        .unwrap_or(Action::Forward);

    if let (Action::AnswerNow, Some(filter)) = (action, filter) {
        // SAFETY: we own `request`, which was never sent.
        let (status, len) = unsafe { answer(filter, device, request, code, None) };
        // SAFETY: we still own `request`, and its buffer is no longer borrowed.
        unsafe { finish(request, status, len) };
        return;
    }

    // SAFETY: `device` is the live device that owns the queue.
    let below = unsafe { call_unsafe_wdf_function_binding!(WdfDeviceGetIoTarget, device) };
    // SAFETY: we own `request` until it is sent or completed.
    unsafe { call_unsafe_wdf_function_binding!(WdfRequestFormatRequestUsingCurrentType, request) };

    let mut forget = WDF_REQUEST_SEND_OPTIONS {
        Size: size::<WDF_REQUEST_SEND_OPTIONS>(),
        Flags: _WDF_REQUEST_SEND_OPTIONS_FLAGS::WDF_REQUEST_SEND_OPTION_SEND_AND_FORGET as ULONG,
        ..WDF_REQUEST_SEND_OPTIONS::default()
    };
    let options = match action {
        Action::Forward | Action::AnswerNow => &raw mut forget,
        Action::ForwardAndEdit => {
            // The context is only a number (the code), never used as a pointer.
            let context = without_provenance_mut(code as usize);
            // SAFETY: we still own `request`, and the routine lives as long as the driver.
            unsafe {
                call_unsafe_wdf_function_binding!(
                    WdfRequestSetCompletionRoutine,
                    request,
                    Some(completed::<F>),
                    context,
                );
            }
            null_mut()
        }
    };
    // SAFETY: `request` is formatted and owned by us; `options` is null or points to `forget`.
    let sent =
        unsafe { call_unsafe_wdf_function_binding!(WdfRequestSend, request, below, options) };
    // Once sent, the request is no longer ours. The framework passes cancellation on, and
    // `completed` hears about it like any other answer.
    if sent == 0 {
        // SAFETY: sending failed, for example because the device is gone, so we still own it.
        let status = unsafe { call_unsafe_wdf_function_binding!(WdfRequestGetStatus, request) };
        // SAFETY: as above, and it is not used after this.
        unsafe { call_unsafe_wdf_function_binding!(WdfRequestComplete, request, status) };
    }
}

extern "C" fn completed<F: Filter>(
    request: WDFREQUEST,
    target: WDFIOTARGET,
    params: PWDF_REQUEST_COMPLETION_PARAMS,
    context: WDFCONTEXT,
) {
    let code = context.addr() as ULONG;
    // SAFETY: the framework passes valid parameters to a completion routine.
    let io = unsafe { (*params).IoStatus };
    // SAFETY: the framework fills in the status, and any bytes are a valid NTSTATUS.
    let mut status = unsafe { io.__bindgen_anon_1.Status };
    let mut len = io.Information as usize;

    if NT_SUCCESS(status) {
        // SAFETY: `target` is the live target the request came back from.
        let device = unsafe { call_unsafe_wdf_function_binding!(WdfIoTargetGetDevice, target) };
        // SAFETY: an unfinished request keeps its device alive, and we made the device.
        if let Some(filter) = unsafe { filter_of::<F>(device) } {
            // SAFETY: the request came back, so we own it again.
            (status, len) = unsafe { answer(filter, device, request, code, Some((status, len))) };
        }
    }
    // Finishing the last request lets the device and its filter disappear at any moment, so nothing
    // may use them from here on.
    // SAFETY: the request came back, so we own it again.
    unsafe { finish(request, status, len) };
}

/// Lets the filter edit the answer. Returns the status and length to complete the request with.
/// `from_device` is what the device said, or `None` if it was never asked.
///
/// # Safety
/// The caller must own `request`, and `device` must be the device it was sent to.
unsafe fn answer<F: Filter>(
    filter: &F,
    device: WDFDEVICE,
    request: WDFREQUEST,
    code: u32,
    from_device: Option<(NTSTATUS, usize)>,
) -> (NTSTATUS, usize) {
    let (status, len) = from_device.unwrap_or((STATUS_SUCCESS, 0));
    let edit = |buffer: &mut [u8]| {
        // An unfinished request keeps its device alive, and it can't finish while this runs.
        let mut answer = Answer::new(buffer, len).with_device(LiveDevice(device, PhantomData));
        filter.on_answer(code, &mut answer);
        answer.reported_len()
    };
    // SAFETY: the caller owns `request`.
    match guard(|| unsafe { with_output(request, edit) }) {
        Some(Ok(new)) => (status, new),
        // No buffer. A device's answer stands; without one, the request failed.
        Some(Err(error)) => from_device.unwrap_or((error, 0)),
        None => (STATUS_UNSUCCESSFUL, 0),
    }
}

/// # Safety
/// The caller must own `request`, and must not use it afterwards.
unsafe fn finish(request: WDFREQUEST, status: NTSTATUS, len: usize) {
    // SAFETY: the caller owns `request`.
    unsafe {
        call_unsafe_wdf_function_binding!(
            WdfRequestCompleteWithInformation,
            request,
            status,
            len as _,
        );
    }
}

/// Lends the request's output buffer to `f`. Fails if it has no buffer.
///
/// # Safety
/// The caller must own `request`, which must not be completed yet.
unsafe fn with_output<T>(
    request: WDFREQUEST,
    f: impl FnOnce(&mut [u8]) -> T,
) -> Result<T, NTSTATUS> {
    let mut memory: WDFMEMORY = null_mut();
    // SAFETY: the caller owns `request`, and `memory` receives a handle.
    let status = unsafe {
        call_unsafe_wdf_function_binding!(WdfRequestRetrieveOutputMemory, request, &mut memory)
    };
    if !NT_SUCCESS(status) {
        return Err(status);
    }
    let mut capacity = 0usize;
    // SAFETY: `memory` stays valid until the request is completed.
    let data =
        unsafe { call_unsafe_wdf_function_binding!(WdfMemoryGetBuffer, memory, &mut capacity) };
    if data.is_null() {
        return Err(STATUS_BUFFER_TOO_SMALL);
    }
    // SAFETY: the framework says `capacity` bytes are here. Only the request's owner may use
    // them, and the slice ends with this function.
    Ok(f(unsafe {
        core::slice::from_raw_parts_mut(data.cast::<u8>(), capacity)
    }))
}
