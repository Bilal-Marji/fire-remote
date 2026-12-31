// Pretends to be Windows' driver framework: loads a finished driver DLL, sends it requests, and
// writes down everything it does. No device, installation or admin rights involved.
//   harness <driver.dll>            run every scenario and print a transcript
//   harness <driver.dll> stress     many requests to two devices from several threads, with timing
//   harness <driver.dll> unknown    a remote the driver has no profile for: nothing may change
//   harness <driver.dll> noid       Windows won't say what the device is: same transcript as normal
//   harness <driver.dll> race       answers on another thread, sometimes before the driver's send returns,
//                                   and removes the device the moment its last request is finished
//   harness <driver.dll> longid     a very long list of hardware IDs: same transcript as normal
//   harness <driver.dll> leak       adds and removes 100,000 devices and watches memory
//   harness <driver.dll> count      for counting-driver: each device must remember its own count
//   harness <driver.dll> record     for the recording driver: the original description must be saved
//   harness <driver.dll> nokey      the same when the registry key is missing: same transcript as normal
// Exit code 0 means no rule was broken.
#define WIN32_NO_STATUS
#include <windows.h>
#undef WIN32_NO_STATUS
#include <ntstatus.h>
#include <wdf.h>
#include <psapi.h>
#include <hidport.h>
#include <cstdio>
#include <cstring>
#include <atomic>
#include <chrono>
#include <thread>
#include <vector>
#include <string>
#include <functional>
#include <map>
#include <mutex>
typedef std::vector<unsigned char> Bytes;

static std::atomic<int> g_bad{0};
static bool g_quiet;
#define SAY(...) do { if (!g_quiet) printf(__VA_ARGS__); } while (0)
#define RULE(ok, ...) do { if (!(ok)) { g_bad++; printf("  RULE BROKEN: " __VA_ARGS__); printf("\n"); } } while (0)

enum Owner { DRIVER, BELOW, DONE };
struct Request {
    Owner owner = DRIVER; bool formatted = false, forget = false, has_memory = true, null_buffer = false;
    bool refuse = false; NTSTATUS refuse_status = 0;
    PFN_WDF_REQUEST_COMPLETION_ROUTINE routine = nullptr; WDFCONTEXT context = nullptr;
    Bytes buffer; int completions = 0; NTSTATUS status = 0; ULONG_PTR info = 0;
    std::function<void()> on_send; std::atomic<bool> finished{false}; // for the race mode
};
static WDF_DRIVER_GLOBALS g_globals;
static int g_driver, g_init;
static WDF_DRIVER_CONFIG g_dcfg; static WDF_IO_QUEUE_CONFIG g_qcfg;
static bool g_keep; // race mode keeps dead devices, so that using one is noticed
static bool g_filter, g_fail_device, g_fail_queue; static int g_devices, g_queues, g_destroyed;
// A device, which also stands in for its own queue and target.
struct Dev { ULONG live = 0x11FE; PCWDF_OBJECT_CONTEXT_TYPE_INFO type = nullptr; PFN_WDF_OBJECT_CONTEXT_DESTROY destroy = nullptr; void *context = nullptr; };
static Dev *g_dev; static std::wstring g_ids; static bool g_no_ids;
static Dev *D(void *h) { RULE(h && ((Dev *)h)->live == 0x11FE, "used a device that doesn't exist"); return (Dev *)h; }
static void Remove(Dev *d) { if (d->destroy) d->destroy((WDFOBJECT)d); d->live = 0xDEAD; free(d->context); g_destroyed++; if (!g_keep) delete d; }
static Request *R(void *h) { return (Request *)h; }

static void Unexpected() { printf("  RULE BROKEN: called a framework function the harness does not know\n"); fflush(stdout); _exit(3); }
static NTSTATUS DriverCreate(PWDF_DRIVER_GLOBALS g, PDRIVER_OBJECT d, PCUNICODE_STRING p, PWDF_OBJECT_ATTRIBUTES, PWDF_DRIVER_CONFIG c, WDFDRIVER *) {
    RULE(g == &g_globals, "wrong globals"); RULE(d && p, "null driver or path");
    RULE(c->Size == sizeof(*c), "driver config size %lu", c->Size); g_dcfg = *c; return STATUS_SUCCESS; }
static VOID SetFilter(PWDF_DRIVER_GLOBALS, PWDFDEVICE_INIT i) { RULE((void *)i == &g_init, "wrong init"); g_filter = true; }
static NTSTATUS DeviceCreate(PWDF_DRIVER_GLOBALS, PWDFDEVICE_INIT *i, PWDF_OBJECT_ATTRIBUTES a, WDFDEVICE *d) {
    RULE((void *)*i == &g_init, "wrong init"); RULE(g_filter, "device created before it was marked a filter");
    if (g_fail_device) return STATUS_INSUFFICIENT_RESOURCES;
    Dev *n = new Dev;
    if (a) {
        RULE(a->Size == sizeof(*a), "attributes size %lu", a->Size); RULE(a->ExecutionLevel != WdfExecutionLevelInvalid && a->SynchronizationScope != WdfSynchronizationScopeInvalid, "invalid attributes");
        n->destroy = a->EvtDestroyCallback;
        if (a->ContextTypeInfo) { n->type = a->ContextTypeInfo; RULE(n->type->Size == sizeof(*n->type) && n->type->UniqueType == n->type, "bad context type"); n->context = calloc(1, n->type->ContextSize); }
    }
    *i = nullptr; *d = (WDFDEVICE)n; g_dev = n; g_devices++; return STATUS_SUCCESS; }
static PVOID Context(PWDF_DRIVER_GLOBALS, WDFOBJECT o, PCWDF_OBJECT_CONTEXT_TYPE_INFO t) { RULE(D(o)->type == t, "wrong context type"); return D(o)->context; }
static NTSTATUS QueryProperty(PWDF_DRIVER_GLOBALS, PWDFDEVICE_INIT i, DEVICE_REGISTRY_PROPERTY p, ULONG len, PVOID buf, PULONG out) {
    RULE((void *)i == &g_init, "wrong init"); RULE(p == DevicePropertyHardwareID, "asked for property %d", p);
    if (g_no_ids) { *out = 0; return STATUS_OBJECT_NAME_NOT_FOUND; }
    *out = (ULONG)(g_ids.size() * 2); if (len < *out) return STATUS_BUFFER_TOO_SMALL; memcpy(buf, g_ids.data(), *out); return STATUS_SUCCESS; }
static NTSTATUS QueueCreate(PWDF_DRIVER_GLOBALS, WDFDEVICE d, PWDF_IO_QUEUE_CONFIG c, PWDF_OBJECT_ATTRIBUTES, WDFQUEUE *) {
    D(d); if (g_fail_queue) return STATUS_INSUFFICIENT_RESOURCES; RULE(c->Size == sizeof(*c), "queue config size %lu", c->Size);
    RULE(c->DispatchType != WdfIoQueueDispatchParallel || c->Settings.Parallel.NumberOfPresentedRequests != 0, "queue would present 0 requests");
    g_qcfg = *c; g_queues++; return STATUS_SUCCESS; }
static WDFDEVICE QueueDevice(PWDF_DRIVER_GLOBALS, WDFQUEUE q) { return (WDFDEVICE)D(q); }
static WDFIOTARGET Target(PWDF_DRIVER_GLOBALS, WDFDEVICE d) { return (WDFIOTARGET)D(d); }
static WDFDEVICE TargetDevice(PWDF_DRIVER_GLOBALS, WDFIOTARGET t) { return (WDFDEVICE)D(t); }
static VOID Format(PWDF_DRIVER_GLOBALS, WDFREQUEST r) { RULE(R(r)->owner == DRIVER, "formatted a request it does not own"); R(r)->formatted = true; }
static VOID SetRoutine(PWDF_DRIVER_GLOBALS, WDFREQUEST r, PFN_WDF_REQUEST_COMPLETION_ROUTINE f, WDFCONTEXT c) {
    RULE(R(r)->owner == DRIVER, "changed a request it does not own"); R(r)->routine = f; R(r)->context = c; }
static BOOLEAN Send(PWDF_DRIVER_GLOBALS, WDFREQUEST r, WDFIOTARGET t, PWDF_REQUEST_SEND_OPTIONS o) {
    RULE(R(r)->owner == DRIVER, "sent a request it does not own"); RULE(R(r)->formatted, "sent without formatting"); D(t);
    if (o) { RULE(o->Size == sizeof(*o), "send options size %lu", o->Size); R(r)->forget = (o->Flags & WDF_REQUEST_SEND_OPTION_SEND_AND_FORGET) != 0; }
    RULE(!R(r)->forget || !R(r)->routine, "send-and-forget with a completion routine");
    RULE(R(r)->forget || R(r)->routine, "sent with nobody waiting for the answer");
    if (R(r)->refuse) return FALSE;
    R(r)->owner = BELOW; if (R(r)->on_send) R(r)->on_send(); return TRUE; }
static NTSTATUS GetStatus(PWDF_DRIVER_GLOBALS, WDFREQUEST r) { RULE(R(r)->owner == DRIVER, "read a request it does not own"); return R(r)->refuse_status; }
static VOID Finish(WDFREQUEST r, NTSTATUS s, ULONG_PTR n) {
    RULE(R(r)->owner == DRIVER, "completed a request it does not own"); R(r)->owner = DONE; R(r)->completions++; R(r)->status = s; R(r)->info = n; R(r)->finished = true; }
static VOID Complete(PWDF_DRIVER_GLOBALS, WDFREQUEST r, NTSTATUS s) { Finish(r, s, 0); }
static VOID CompleteInfo(PWDF_DRIVER_GLOBALS, WDFREQUEST r, NTSTATUS s, ULONG_PTR n) { Finish(r, s, n); }
static NTSTATUS OutMemory(PWDF_DRIVER_GLOBALS, WDFREQUEST r, WDFMEMORY *m) {
    RULE(R(r)->owner == DRIVER, "used the buffer of a request it does not own");
    if (!R(r)->has_memory || R(r)->null_buffer) return STATUS_BUFFER_TOO_SMALL; *m = (WDFMEMORY)r; return STATUS_SUCCESS; }
static PVOID Buffer(PWDF_DRIVER_GLOBALS, WDFMEMORY m, size_t *n) {
    RULE(R(m)->owner == DRIVER, "used the buffer of a request it does not own");
    if (n) *n = R(m)->buffer.size() - 16; return R(m)->buffer.data() + 8; }

// The registry key a driver has for one device.
static bool g_no_key; static std::atomic<int> g_keys{0}, g_saves{0}; static std::mutex g_reg_lock; static std::map<std::wstring, Bytes> g_reg;
struct Key { ULONG live = 0x4E1; };
static NTSTATUS OpenKey(PWDF_DRIVER_GLOBALS, WDFDEVICE d, ULONG type, ACCESS_MASK access, PWDF_OBJECT_ATTRIBUTES, WDFKEY *k) {
    D(d); RULE(type == (PLUGPLAY_REGKEY_DEVICE | WDF_REGKEY_DEVICE_SUBKEY), "opened key type %lu, where a user-mode driver can't write", type);
    RULE(access == (KEY_READ | KEY_SET_VALUE), "asked for registry access %lX", access);
    if (g_no_key) return STATUS_OBJECT_NAME_NOT_FOUND; *k = (WDFKEY) new Key; g_keys++; return STATUS_SUCCESS; }
static NTSTATUS AssignValue(PWDF_DRIVER_GLOBALS, WDFKEY k, PCUNICODE_STRING n, ULONG type, ULONG len, PVOID p) {
    RULE(((Key *)k)->live == 0x4E1, "used a closed key"); RULE(type == REG_BINARY, "saved type %lu", type);
    // Real Windows reads the name up to its end marker, whatever Length says.
    RULE(n->MaximumLength >= n->Length + 2 && n->Buffer[n->Length / 2] == 0, "a value name without an end marker");
    std::lock_guard<std::mutex> l(g_reg_lock); g_reg[std::wstring(n->Buffer, n->Length / 2)] = Bytes((unsigned char *)p, (unsigned char *)p + len); g_saves++; return STATUS_SUCCESS; }
static VOID CloseKey(PWDF_DRIVER_GLOBALS, WDFKEY k) { RULE(((Key *)k)->live == 0x4E1, "closed a key twice"); g_keys--; delete (Key *)k; }

static WDFFUNC g_table[WdfFunctionTableNumEntries];
struct BindInfo { ULONG Size; PWCHAR Component; ULONG Major, Minor, Build; ULONG FuncCount; WDFFUNC **FuncTable; PVOID Module; };
static NTSTATUS Bind(PVOID, BindInfo *b, PWDF_DRIVER_GLOBALS *g) {
    SAY("bind: %ls %lu.%lu, %lu functions\n", b->Component, b->Major, b->Minor, b->FuncCount);
    RULE(b->FuncCount <= WdfFunctionTableNumEntries, "wants more functions than exist");
    *b->FuncTable = g_table; *g = &g_globals; return STATUS_SUCCESS; }
struct Loader { ULONG Size; NTSTATUS (*Bind)(PVOID, BindInfo *, PWDF_DRIVER_GLOBALS *); PVOID r[3]; PVOID BindClass; ULONG Flags; };
static_assert(sizeof(Loader) == 0x38 && offsetof(Loader, BindClass) == 0x28, "loader layout");

static const Bytes kBad = { 0x06,0xFF,0x00,0x09,0x00,0xA1,0x01,0x85,0xF0,0x95,0x50,0x75,0x08,0x15,0x00,0x25,0xFF,0x81,0x00,0x85,0xF1 };
struct Case { const char *name; ULONG code; Bytes data; size_t cap; NTSTATUS status; ULONG_PTR got; bool refuse, no_memory, null_buffer; };

// Answers a request the way the device would.
static void Deliver(Dev *dev, const Case &c, Request &q) {
    size_t n = c.data.size() < c.cap ? c.data.size() : c.cap;
    if (n) memcpy(q.buffer.data() + 8, c.data.data(), n);
    if (q.forget) { q.owner = DONE; q.completions++; q.status = c.status; q.info = c.got; q.finished = true; }
    else {
        WDF_REQUEST_COMPLETION_PARAMS p; memset(&p, 0, sizeof p); p.Size = sizeof p;
        p.IoStatus.Status = c.status; p.IoStatus.Information = c.got; q.owner = DRIVER;
        q.routine((WDFREQUEST)&q, (WDFIOTARGET)dev, &p, q.context);
    }
}
// Sends one request through the driver and answers it.
static void Run(Dev *dev, const Case &c, Request &q) {
    q.buffer.assign(c.cap + 16, 0xCC); // 8 guard bytes on each side
    q.refuse = c.refuse; q.refuse_status = c.status; q.has_memory = !c.no_memory; q.null_buffer = c.null_buffer;
    g_qcfg.EvtIoDeviceControl((WDFQUEUE)dev, (WDFREQUEST)&q, c.cap, 0, c.code);
    if (q.owner == BELOW) {
        Deliver(dev, c, q);
    }
    RULE(q.completions == 1, "%s: finished %d times", c.name, q.completions);
    for (int i = 0; i < 8; i++) RULE(q.buffer[i] == 0xCC && q.buffer[q.buffer.size() - 1 - i] == 0xCC, "%s: wrote outside the buffer", c.name);
}
static std::vector<Case> Cases() {
    const ULONG D = IOCTL_HID_GET_REPORT_DESCRIPTOR, B = IOCTL_HID_READ_REPORT; std::vector<Case> v;
    auto add = [&](const char *n, ULONG code, Bytes d, size_t cap, NTSTATUS s = 0, long long got = -1, bool refuse = false, bool nomem = false, bool nullb = false) {
        v.push_back({ n, code, d, cap, s, got < 0 ? d.size() : (ULONG_PTR)got, refuse, nomem, nullb }); };
    Bytes wrapped = { 1, 2, 3 }; wrapped.insert(wrapped.end(), kBad.begin(), kBad.end()); wrapped.push_back(9);
    Bytes twice = kBad; twice.insert(twice.end(), kBad.begin(), kBad.end());
    add("descriptor: faulty", D, wrapped, 64); add("descriptor: another device", D, { 5, 1, 9, 6, 0xA1, 1, 0xC0 }, 64);
    add("descriptor: fault twice", D, twice, 64); add("descriptor: fault past the filled part", D, kBad, 64, 0, 10);
    add("descriptor: longer than the buffer", D, wrapped, 64, 0, 500); add("descriptor: cut off", D, kBad, 12, 0, 21);
    add("descriptor: failed", D, kBad, 64, STATUS_IO_DEVICE_ERROR, 0);
    add("button: keyboard press", B, { 1, 0x28, 0, 0 }, 8); add("button: keyboard, third key", B, { 1, 0, 0, 0x4F }, 8);
    add("button: keyboard release", B, { 1, 0, 0, 0 }, 8); add("button: media press", B, { 2, 0xCD, 0, 0, 0 }, 8);
    add("button: media, second pair", B, { 2, 0, 0, 0x23, 2 }, 8); add("button: media release", B, { 2, 0, 0, 0, 0 }, 8);
    add("button: app button", B, { 0xEF, 0xA1, 0, 0 }, 8); add("button: unknown report", B, { 7, 1, 2, 3, 4 }, 8);
    add("button: too short", B, { 1, 5 }, 8); add("button: empty", B, {}, 8); add("button: tiny buffer", B, { 1, 5, 6 }, 3);
    add("button: longer than the buffer", B, { 1, 0x28, 0, 0 }, 4, 0, 99);
    add("button: cancelled", B, { 1, 0x28, 0, 0 }, 8, STATUS_CANCELLED, 0); add("button: unplugged while waiting", B, {}, 8, STATUS_DEVICE_NOT_CONNECTED, 0);
    add("button: device already gone", B, {}, 8, STATUS_NO_SUCH_DEVICE, 0, true); add("button: no output buffer", B, { 1, 5, 0, 0 }, 8, 0, 4, false, true);
    add("button: null buffer", B, {}, 0, 0, 0, false, false, true); add("other request", 0xB0003, { 1, 0x28, 0, 0 }, 8);
    add("other request: failed", 0xB0003, {}, 8, STATUS_NOT_SUPPORTED, 0); add("other request: device gone", 0xB0003, {}, 8, STATUS_NO_SUCH_DEVICE, 0, true);
    return v;
}
#define SET(name, fn) g_table[Wdf##name##TableIndex] = (WDFFUNC)(fn)
int wmain(int argc, wchar_t **argv) {
    setvbuf(stdout, nullptr, _IONBF, 0);
    for (auto &f : g_table) f = Unexpected;
    SET(DriverCreate, DriverCreate); SET(FdoInitSetFilter, SetFilter); SET(DeviceCreate, DeviceCreate); SET(IoQueueCreate, QueueCreate);
    SET(IoQueueGetDevice, QueueDevice); SET(DeviceGetIoTarget, Target); SET(RequestFormatRequestUsingCurrentType, Format);
    SET(RequestSetCompletionRoutine, SetRoutine); SET(RequestSend, Send); SET(RequestGetStatus, GetStatus); SET(RequestComplete, Complete);
    SET(RequestCompleteWithInformation, CompleteInfo); SET(RequestRetrieveOutputMemory, OutMemory); SET(MemoryGetBuffer, Buffer);
    SET(ObjectGetTypedContextWorker, Context); SET(FdoInitQueryProperty, QueryProperty); SET(IoTargetGetDevice, TargetDevice);
    SET(DeviceOpenRegistryKey, OpenKey); SET(RegistryAssignValue, AssignValue); SET(RegistryClose, CloseKey);
    wchar_t full[MAX_PATH]; if (argc < 2 || !GetFullPathNameW(argv[1], MAX_PATH, full, nullptr)) return 2;
    HMODULE dll = LoadLibraryW(full); if (!dll) { printf("cannot load: %lu\n", GetLastError()); return 2; }
    auto entry = (NTSTATUS (*)(PVOID, PVOID, PVOID, PUNICODE_STRING))GetProcAddress(dll, "FxDriverEntryUm"); if (!entry) return 2;
    std::wstring mode = argc > 2 ? argv[2] : L""; bool stress = mode == L"stress"; g_quiet = mode != L"" && mode != L"longid" && mode != L"noid" && mode != L"nokey"; g_no_key = mode == L"nokey";
    const wchar_t *pre = L"BTHLEDevice\\{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&020171_PID&"; const wchar_t *pid = mode == L"unknown" ? L"0999" : L"042f";
    if (mode == L"longid") for (int i = 0; i < 200; i++) { g_ids += L"OTHER\\DEVICE_" + std::to_wstring(i); g_ids += L'\0'; }
    g_ids += std::wstring(pre) + pid + L"_REV&003a"; g_ids += L'\0'; g_ids += std::wstring(pre) + pid; g_ids += L'\0'; g_ids += L'\0'; g_no_ids = mode == L"noid";
    Loader loader = { sizeof(Loader), Bind }; wchar_t path[] = L"\\Registry\\Test"; UNICODE_STRING reg = { 28, 30, path }; int object;
    NTSTATUS st = entry(&loader, &loader, &object, &reg); SAY("load: %08lX\n", st); if (st < 0 || !g_dcfg.EvtDriverDeviceAdd) return 2;
    g_fail_device = true; st = g_dcfg.EvtDriverDeviceAdd((WDFDRIVER)&g_driver, (PWDFDEVICE_INIT)&g_init);
    SAY("add device, out of memory: %08lX, queues %d\n", st, g_queues); RULE(st == STATUS_INSUFFICIENT_RESOURCES && !g_queues, "error was not passed on");
    g_fail_device = g_filter = false;
    // The framework removes the device itself when adding it fails halfway.
    g_fail_queue = true; st = g_dcfg.EvtDriverDeviceAdd((WDFDRIVER)&g_driver, (PWDFDEVICE_INIT)&g_init); Remove(g_dev);
    SAY("add device, no queue: %08lX\n", st); RULE(st == STATUS_INSUFFICIENT_RESOURCES, "error was not passed on");
    g_fail_queue = g_filter = false; st = g_dcfg.EvtDriverDeviceAdd((WDFDRIVER)&g_driver, (PWDFDEVICE_INIT)&g_init);
    SAY("add device: %08lX, filter %d, queue type %d power %d default %d limit %lu, other handlers %d\n", st, g_filter, g_qcfg.DispatchType, g_qcfg.PowerManaged, g_qcfg.DefaultQueue,
        g_qcfg.Settings.Parallel.NumberOfPresentedRequests, !!g_qcfg.EvtIoDefault + !!g_qcfg.EvtIoRead + !!g_qcfg.EvtIoWrite + !!g_qcfg.EvtIoInternalDeviceControl + !!g_qcfg.EvtIoStop + !!g_qcfg.EvtIoCanceledOnQueue);
    if (st < 0 || !g_qcfg.EvtIoDeviceControl) return 2;
    std::vector<Case> cases = Cases(); Dev *dev = g_dev;
    auto add = [&] { g_filter = false; NTSTATUS r = g_dcfg.EvtDriverDeviceAdd((WDFDRIVER)&g_driver, (PWDFDEVICE_INIT)&g_init); RULE(r == STATUS_SUCCESS, "adding a device failed: %08lX", r); return g_dev; };
    if (mode == L"unknown") for (auto &c : cases) {
        Request q; Run(dev, c, q); size_t n = min(c.data.size(), c.cap);
        RULE(q.status == c.status && q.info == (c.refuse ? 0 : c.got), "%s: result changed", c.name);
        RULE(c.refuse || !memcmp(q.buffer.data() + 8, c.data.data(), n), "%s: bytes changed", c.name);
    } else if (mode == L"leak") {
        auto used = [] { PROCESS_MEMORY_COUNTERS_EX m; GetProcessMemoryInfo(GetCurrentProcess(), (PROCESS_MEMORY_COUNTERS *)&m, sizeof m); return (long long)m.PrivateUsage; };
        for (int i = 0; i < 1000; i++) Remove(add()); long long before = used();
        for (int i = 0; i < 100000; i++) { Dev *d = add(); Request q; Run(d, cases[i % cases.size()], q); Remove(d); }
        long long grew = used() - before; printf("100000 devices added and removed, memory grew by %lld KB\n", grew / 1024); RULE(grew < 512 * 1024, "memory leak");
    } else if (mode == L"race") {
        g_keep = true; std::vector<Request> want(cases.size()); for (size_t i = 0; i < cases.size(); i++) Run(dev, cases[i], want[i]);
        const int N = 20000; int checked = 0;
        for (int i = 0; i < N; i++) {
            size_t j = i % cases.size(); const Case &c = cases[j]; Dev *d = add(); Request q; std::thread answer; bool early = i / cases.size() % 2;
            q.buffer.assign(c.cap + 16, 0xCC); q.refuse = c.refuse; q.refuse_status = c.status; q.has_memory = !c.no_memory; q.null_buffer = c.null_buffer;
            q.on_send = [&] { answer = std::thread([&] { Deliver(d, c, q); }); if (early) while (!q.finished) YieldProcessor(); };
            std::thread ask([&] { g_qcfg.EvtIoDeviceControl((WDFQUEUE)d, (WDFREQUEST)&q, c.cap, 0, c.code); });
            while (!q.finished) YieldProcessor();
            Remove(d); ask.join(); if (answer.joinable()) answer.join();
            RULE(q.completions == 1 && q.status == want[j].status && q.info == want[j].info && q.buffer == want[j].buffer, "%s: different answer in a race", c.name); checked++;
        }
        printf("%d devices removed while their last request was finishing\n", checked);
    } else if (mode == L"record") {
        for (auto &c : cases) {
            g_saves = 0; g_reg.clear(); Request q; Run(dev, c, q);
            bool want = c.code == IOCTL_HID_GET_REPORT_DESCRIPTOR && c.status == 0 && c.got <= c.cap; // whole descriptions only
            size_t n = min(min(c.data.size(), c.cap), (size_t)c.got); int keys = 0; // a keyboard report with two keys is kept too
            if (c.code == IOCTL_HID_READ_REPORT && c.status == 0 && !c.no_memory && n && c.data[0] == 1) for (size_t i = 1; i < n; i++) keys += c.data[i] != 0;
            if (keys > 1) { RULE(g_reg[L"TwoButtons"] == Bytes(c.data.begin(), c.data.begin() + n), "%s: saved something else", c.name); printf("two keys were saved as sent\n"); }
            RULE(g_saves == want + (keys > 1), "%s: saved %d times", c.name, g_saves.load());
            if (want) RULE(g_reg[L"Description"] == Bytes(c.data.begin(), c.data.begin() + min(c.data.size(), (size_t)c.got)), "%s: saved something else", c.name);
        }
        printf("every whole description was saved as the remote sent it\n");
    } else if (mode == L"count") {
        Dev *a = dev, *b = add(); Case press = { "press", IOCTL_HID_READ_REPORT, { 1, 5, 0, 0 }, 8, 0, 4 }, ask = { "ask", 0xB0F03, {}, 8, 0, 0 };
        for (int i = 0; i < 5; i++) { Request q; Run(a, press, q); } for (int i = 0; i < 3; i++) { Request q; Run(b, press, q); }
        for (auto &x : { std::make_pair(a, 5), std::make_pair(b, 3) }) { Request q; Run(x.first, ask, q); printf("count %d, expected %d\n", q.buffer[8], x.second);
            RULE(q.buffer[8] == x.second && q.info == 4 && !q.formatted, "wrong count, or the device was asked"); }
        ask.no_memory = true; Request q; Run(a, ask, q); RULE(q.status == STATUS_BUFFER_TOO_SMALL && q.info == 0, "no buffer: %08lX", q.status); Remove(b);
    } else if (!stress) for (auto &c : cases) {
        Request q; Run(dev, c, q); printf("%-36s status %08lX length %llu bytes", c.name, q.status, (unsigned long long)q.info);
        for (size_t i = 8; i + 8 < q.buffer.size() && i < 8 + 32; i++) printf(" %02x", q.buffer[i]); printf("\n");
    } else {
        std::vector<Request> want(cases.size()); for (size_t i = 0; i < cases.size(); i++) Run(dev, cases[i], want[i]); Dev *two[] = { dev, add() };
        const int T = 8, N = 100000; std::vector<std::thread> t; auto t0 = std::chrono::steady_clock::now();
        for (int k = 0; k < T; k++) t.emplace_back([&, k] { for (int i = 0; i < N; i++) { size_t j = (i * 7 + k) % cases.size(); Request q; Run(two[k % 2], cases[j], q);
            RULE(q.status == want[j].status && q.info == want[j].info && q.buffer == want[j].buffer, "%s: different answer under load", cases[j].name); } });
        for (auto &x : t) x.join(); Remove(two[1]);
        double ns = std::chrono::duration<double, std::nano>(std::chrono::steady_clock::now() - t0).count();
        printf("%d requests on %d threads, %.0f ns each per thread, harness included\n", T * N, T, ns / N);
    }
    RULE(g_keys == 0, "%d registry keys left open", g_keys.load());
    Remove(dev); RULE(g_devices == g_destroyed, "%d devices made, %d removed", g_devices, g_destroyed);
    printf("rules broken: %d\n", g_bad.load()); return g_bad ? 1 : 0;
}
