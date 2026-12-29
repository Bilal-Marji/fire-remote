// UMDF filter that sits on top of Windows' own HID-over-GATT driver, for one remote model.
// It passes requests through untouched, except for two answers coming back up:
//   - "get report descriptor" gets the one-byte correction
//   - "read report" (a button press) is routed to the mapper app
// Both are in fixmap.h. Nothing is stored, logged or sent anywhere.
#define WIN32_NO_STATUS
#include <windows.h>
#undef WIN32_NO_STATUS
#include <ntstatus.h>
#include <wdf.h>
#include <hidport.h>
#include "fixmap.h"

DRIVER_INITIALIZE DriverEntry;
EVT_WDF_DRIVER_DEVICE_ADD EvtDeviceAdd;
EVT_WDF_IO_QUEUE_IO_DEVICE_CONTROL EvtIoDeviceControl;
EVT_WDF_REQUEST_COMPLETION_ROUTINE OnDescriptor;
EVT_WDF_REQUEST_COMPLETION_ROUTINE OnReport;

NTSTATUS DriverEntry(PDRIVER_OBJECT DriverObject, PUNICODE_STRING RegistryPath)
{
    WDF_DRIVER_CONFIG cfg;
    WDF_DRIVER_CONFIG_INIT(&cfg, EvtDeviceAdd);
    return WdfDriverCreate(DriverObject, RegistryPath, WDF_NO_OBJECT_ATTRIBUTES, &cfg, WDF_NO_HANDLE);
}

NTSTATUS EvtDeviceAdd(WDFDRIVER Driver, PWDFDEVICE_INIT Init)
{
    WDFDEVICE dev; WDF_IO_QUEUE_CONFIG q; NTSTATUS st;
    UNREFERENCED_PARAMETER(Driver);
    WdfFdoInitSetFilter(Init);
    st = WdfDeviceCreate(&Init, WDF_NO_OBJECT_ATTRIBUTES, &dev);
    if (!NT_SUCCESS(st)) return st;
    WDF_IO_QUEUE_CONFIG_INIT_DEFAULT_QUEUE(&q, WdfIoQueueDispatchParallel);
    q.PowerManaged = WdfFalse;
    q.EvtIoDeviceControl = EvtIoDeviceControl;      // other request types pass through by default
    return WdfIoQueueCreate(dev, &q, WDF_NO_OBJECT_ATTRIBUTES, WDF_NO_HANDLE);
}

VOID EvtIoDeviceControl(WDFQUEUE Queue, WDFREQUEST Req, size_t OutLen, size_t InLen, ULONG Code)
{
    WDFIOTARGET below = WdfDeviceGetIoTarget(WdfIoQueueGetDevice(Queue));
    WDF_REQUEST_SEND_OPTIONS opt;
    UNREFERENCED_PARAMETER(OutLen); UNREFERENCED_PARAMETER(InLen);

    WdfRequestFormatRequestUsingCurrentType(Req);
    if (Code == IOCTL_HID_GET_REPORT_DESCRIPTOR || Code == IOCTL_HID_READ_REPORT) {
        WdfRequestSetCompletionRoutine(Req, Code == IOCTL_HID_READ_REPORT ? OnReport : OnDescriptor, NULL);
        if (WdfRequestSend(Req, below, WDF_NO_SEND_OPTIONS)) return;
    } else {
        WDF_REQUEST_SEND_OPTIONS_INIT(&opt, WDF_REQUEST_SEND_OPTION_SEND_AND_FORGET);
        if (WdfRequestSend(Req, below, &opt)) return;
    }
    WdfRequestComplete(Req, WdfRequestGetStatus(Req));
}

VOID OnDescriptor(WDFREQUEST Req, WDFIOTARGET Target, PWDF_REQUEST_COMPLETION_PARAMS P, WDFCONTEXT Ctx)
{
    NTSTATUS st = P->IoStatus.Status; size_t got = P->IoStatus.Information, cap = 0; WDFMEMORY mem;
    UNREFERENCED_PARAMETER(Target); UNREFERENCED_PARAMETER(Ctx);
    if (NT_SUCCESS(st) && NT_SUCCESS(WdfRequestRetrieveOutputMemory(Req, &mem))) {
        unsigned char *b = (unsigned char *)WdfMemoryGetBuffer(mem, &cap);
        FixReportMap(b, got < cap ? got : cap);
    }
    WdfRequestCompleteWithInformation(Req, st, got);
}

VOID OnReport(WDFREQUEST Req, WDFIOTARGET Target, PWDF_REQUEST_COMPLETION_PARAMS P, WDFCONTEXT Ctx)
{
    NTSTATUS st = P->IoStatus.Status; size_t got = P->IoStatus.Information, cap = 0; WDFMEMORY mem;
    UNREFERENCED_PARAMETER(Target); UNREFERENCED_PARAMETER(Ctx);
    if (NT_SUCCESS(st) && got && NT_SUCCESS(WdfRequestRetrieveOutputMemory(Req, &mem))) {
        unsigned char *b = (unsigned char *)WdfMemoryGetBuffer(mem, &cap);
        if (got <= cap) got = RouteReport(b, got, cap);
    }
    WdfRequestCompleteWithInformation(Req, st, got);
}
