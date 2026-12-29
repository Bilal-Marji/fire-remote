//! The remote's own microphone, for Windows voice typing.
//! While talking: remote -> Opus packets -> VB-CABLE's "CABLE Input" -> "CABLE Output", which Windows sees as a microphone.
//! Nothing here runs, and no sound is saved, at any other time.
//! How the remote sends sound was worked out by github.com/justanotheruseer/fire-remote-client and github.com/todayporton/remotio.
use std::{fs::File, io::Write, sync::mpsc::*, thread::JoinHandle, time::{Duration, Instant}};
use windows::Win32::{Devices::FunctionDiscovery::PKEY_Device_FriendlyName, Media::Audio::*, System::Com::*};
use windows_core::{interface, Interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, HSTRING, PCWSTR};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Event {
    /// The remote's microphone is on, so voice typing can start.
    Ready = 1,
    /// VB-CABLE isn't installed: use the PC's microphone.
    NoCable,
    /// Finished. The second one means voice typing is still listening and should be closed.
    Ended,
    EndedStillListening,
    /// The remote sent no sound.
    Silent,
}

enum Msg { Sound(Vec<u8>), Stop }

pub struct Mic { tx: Option<Sender<Msg>>, thread: Option<JoinHandle<()>> }

impl Mic {
    /// `remote` is the device path of the remote's vendor reports.
    pub fn start(remote: String, notify: impl Fn(Event) + Send + 'static) -> Mic {
        let (tx, rx) = channel();
        let thread = std::thread::spawn(move || unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED);
            let device = File::options().read(true).write(true).open(&remote).ok();
            let end = session(rx, device, &notify).unwrap_or(Event::NoCable);
            if com.is_ok() { CoUninitialize(); }
            notify(end);
        });
        Mic { tx: Some(tx), thread: Some(thread) }
    }
    pub fn sound(&self, packet: &[u8]) { if let Some(t) = &self.tx { let _ = t.send(Msg::Sound(packet.into())); } }
    pub fn stop(&self) { if let Some(t) = &self.tx { let _ = t.send(Msg::Stop); } }
}

/// Turns the remote's microphone off and puts the PC's microphone back before going away.
impl Drop for Mic {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}

const RATE: u32 = 16_000;

unsafe fn session(rx: Receiver<Msg>, mut remote: Option<File>, notify: &impl Fn(Event)) -> windows_core::Result<Event> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let (speaker, cable) = (find(&devices, eRender, "CABLE Input")?, find(&devices, eCapture, "CABLE Output")?);
    let client: IAudioClient = speaker.Activate(CLSCTX_ALL, None)?;
    let format = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
    client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 4_000_000, 0, &format, None)?;
    let (out, room): (IAudioRenderClient, u32) = (client.GetService()?, client.GetBufferSize()?);
    let Some(mut decoder) = Decoder::new() else { return Ok(Event::NoCable) };
    let mut mic = |on: bool| { let mut r = [0u8; 11]; r[0] = 0xF2; r[1] = on as u8; remote.as_mut().is_some_and(|f| f.write_all(&r).is_ok()) };
    // Sound arrives unevenly, so start a little behind.
    let cushion = RATE / 1000 * 80;
    out.GetBuffer(cushion)?;
    out.ReleaseBuffer(cushion, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
    let _microphone = DefaultMicrophone::switch(&devices, &cable);
    client.Start()?;
    mic(true);
    notify(Event::Ready);

    let start = Instant::now();
    let (mut heard, mut asked, mut looked, mut listened) = (start, start, start, false);
    let after = |t: Instant, ms: u64| t.elapsed() > Duration::from_millis(ms);
    let end = loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Msg::Sound(packet)) => {
                heard = Instant::now();
                let pcm = decoder.decode(&packet);
                let n = pcm.len() as u32;
                if n > 0 && client.GetCurrentPadding()? + n <= room {
                    std::ptr::copy_nonoverlapping(pcm.as_ptr(), out.GetBuffer(n)?.cast(), pcm.len());
                    out.ReleaseBuffer(n, 0)?;
                }
            }
            Ok(Msg::Stop) => break if listening(&cable) { Event::EndedStillListening } else { Event::Ended },
            Err(RecvTimeoutError::Disconnected) => break Event::Ended,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if after(heard, 4000) { break Event::Silent; }
        if after(heard, 700) && after(asked, 1000) { asked = Instant::now(); mic(true); }
        if after(looked, 500) {
            looked = Instant::now();
            let now = listening(&cable);
            // Voice typing stops by itself after a pause. Then the remote's microphone goes off too.
            if (listened && !now) || (!listened && after(start, 15_000)) || after(start, 600_000) { break if now { Event::EndedStillListening } else { Event::Ended }; }
            listened |= now;
        }
    };
    mic(false);
    let _ = client.Stop();
    Ok(end)
}

struct Decoder { opus: *mut unsafe_libopus::OpusDecoder, pcm: [i16; RATE as usize * 120 / 1000] } // 120 ms is the longest packet there is

impl Decoder {
    fn new() -> Option<Self> {
        let mut error = 0;
        let opus = unsafe { unsafe_libopus::opus_decoder_create(RATE as i32, 1, &mut error) };
        (error == 0 && !opus.is_null()).then_some(Decoder { opus, pcm: [0; RATE as usize * 120 / 1000] })
    }
    /// A damaged packet gives no sound.
    fn decode(&mut self, packet: &[u8]) -> &[i16] {
        let n = unsafe { unsafe_libopus::opus_decode(self.opus, packet.as_ptr(), packet.len() as i32, self.pcm.as_mut_ptr(), self.pcm.len() as i32, 0) };
        &self.pcm[..n.max(0) as usize]
    }
}

impl Drop for Decoder {
    fn drop(&mut self) { unsafe { unsafe_libopus::opus_decoder_destroy(self.opus) } }
}

unsafe fn find(devices: &IMMDeviceEnumerator, flow: EDataFlow, name: &str) -> windows_core::Result<IMMDevice> {
    let all = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
    for i in 0..all.GetCount()? {
        let d = all.Item(i)?;
        if d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string().starts_with(name) { return Ok(d); }
    }
    Err(windows_core::Error::from_hresult(HRESULT(0x80070490u32 as i32))) // not found
}

/// Is any app recording from this microphone right now?
unsafe fn listening(microphone: &IMMDevice) -> bool {
    let check = || -> windows_core::Result<bool> {
        let list = microphone.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
        for i in 0..list.GetCount()? { if list.GetSession(i)?.GetState()? == AudioSessionStateActive { return Ok(true); } }
        Ok(false)
    };
    check().unwrap_or(false)
}

/// Windows has no documented way to choose the default microphone. This is what its own sound settings use.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn unused0(&self) -> HRESULT; fn unused1(&self) -> HRESULT; fn unused2(&self) -> HRESULT; fn unused3(&self) -> HRESULT; fn unused4(&self) -> HRESULT;
    fn unused5(&self) -> HRESULT; fn unused6(&self) -> HRESULT; fn unused7(&self) -> HRESULT; fn unused8(&self) -> HRESULT; fn unused9(&self) -> HRESULT;
    fn set_default(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

/// Makes the cable the default microphone, and puts the old one back when dropped.
struct DefaultMicrophone { policy: IPolicyConfig, before: Vec<(ERole, HSTRING)> }

impl DefaultMicrophone {
    unsafe fn switch(devices: &IMMDeviceEnumerator, cable: &IMMDevice) -> Option<Self> {
        let unknown: IUnknown = CoCreateInstance(&GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9), None, CLSCTX_ALL).ok()?;
        let mut s = DefaultMicrophone { policy: unknown.cast().ok()?, before: vec![] };
        let cable = id(cable)?;
        for role in [eConsole, eMultimedia, eCommunications] {
            let old = devices.GetDefaultAudioEndpoint(eCapture, role).ok().and_then(|d| id(&d));
            if old.as_ref() == Some(&cable) { continue; }
            if s.policy.set_default(PCWSTR(cable.as_ptr()), role).is_ok() { if let Some(old) = old { s.before.push((role, old)); } }
        }
        Some(s)
    }
}

impl Drop for DefaultMicrophone {
    fn drop(&mut self) { for (role, old) in &self.before { unsafe { let _ = self.policy.set_default(PCWSTR(old.as_ptr()), *role); } } }
}

unsafe fn id(d: &IMMDevice) -> Option<HSTRING> {
    let p = d.GetId().ok()?;
    let s = p.to_hstring();
    CoTaskMemFree(Some(p.0 as *const _));
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_packets_are_harmless() {
        let mut d = Decoder::new().unwrap();
        let mut x = 1u32;
        for i in 0..4_000 {
            let mut p: Vec<u8> = (0..i % 82).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
            if let (Some(first), true) = (p.first_mut(), i % 3 > 0) { *first = 0xB8; } // what the remote sends
            d.decode(&p);
        }
    }

    /// Needs VB-CABLE, and FIRE_REMOTE_PACKETS: a file of 80-byte packets recorded from the remote.
    /// Plays them through the cable at normal speed while something else records "CABLE Output".
    #[test]
    #[ignore]
    fn plays_through_the_cable() {
        let packets = std::fs::read(std::env::var("FIRE_REMOTE_PACKETS").unwrap()).unwrap();
        let (tx, rx) = channel();
        let mic = Mic::start("no remote".into(), move |e| tx.send(e).unwrap());
        assert_eq!(rx.recv().unwrap(), Event::Ready);
        let start = Instant::now();
        for (i, p) in packets.chunks_exact(80).enumerate() {
            mic.sound(p);
            std::thread::sleep((Duration::from_millis(20) * (i as u32 + 1)).saturating_sub(start.elapsed()));
        }
        println!("listening when stopped: {:?}", { mic.stop(); rx.recv().unwrap() });
    }
}
