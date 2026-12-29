//! DXGI Present_Start (42), one stream per swap chain. No frame contents.
use anyhow::{Result, ensure};
use std::{
    collections::HashMap,
    mem::{size_of, zeroed},
    ptr::null,
    sync::{Arc, Mutex},
    time::Instant,
};
use windows_sys::{Win32::System::Diagnostics::Etw::*, core::GUID};
const DXGI: GUID = GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);
type Counts = Mutex<HashMap<(u32, u64), u32>>;
unsafe extern "system" fn event(ptr: *mut EVENT_RECORD) {
    unsafe {
        let r = &*ptr;
        if r.EventHeader.ProviderId.data1 != DXGI.data1
            || r.EventHeader.EventDescriptor.Id != 42
            || r.UserDataLength < 12
            || r.UserData.is_null()
        {
            return;
        }
        let p = r.UserData.cast::<u8>();
        if p.add(8).cast::<u32>().read_unaligned() & 1 != 0 {
            return;
        }
        let key = (r.EventHeader.ProcessId, p.cast::<u64>().read_unaligned());
        let counts = &*r.UserContext.cast::<Counts>();
        if let Ok(mut m) = counts.lock() {
            if m.len() < 1024 || m.contains_key(&key) {
                let c = m.entry(key).or_default();
                *c = c.saturating_add(1);
            }
        }
    }
}
#[repr(C)]
struct Props {
    p: EVENT_TRACE_PROPERTIES,
    space: [u16; 512],
}
fn props() -> Props {
    let mut a: Props = unsafe { zeroed() };
    a.p.Wnode.BufferSize = size_of::<Props>() as u32;
    a.p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    a.p.Wnode.ClientContext = 1;
    a.p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    a.p.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    a.p.FlushTimer = 1;
    a.p.BufferSize = 32;
    a.p.MinimumBuffers = 2;
    a.p.MaximumBuffers = 16;
    a
}
pub struct Trace {
    session: CONTROLTRACE_HANDLE,
    counts: Arc<Counts>,
    at: Instant,
}
impl Drop for Trace {
    fn drop(&mut self) {
        unsafe {
            ControlTraceW(
                self.session,
                null(),
                &mut props().p,
                EVENT_TRACE_CONTROL_STOP,
            );
        }
    }
}
impl Trace {
    pub fn start() -> Result<Self> {
        unsafe {
            let mut name: Vec<u16> = if std::env::args_os().any(|a| a == "--sample") {
                "MiniDisplay.Sample.DXGI"
            } else {
                "MiniDisplay.Desktop.DXGI"
            }
            .encode_utf16()
            .chain([0])
            .collect();
            let mut session = CONTROLTRACE_HANDLE { Value: 0 };
            let mut rc = StartTraceW(&mut session, name.as_ptr(), &mut props().p);
            // Desktop worker owns the device mutex. Reclaim its own session after a forced exit.
            if rc == 183 && !std::env::args_os().any(|a| a == "--sample") {
                ControlTraceW(
                    CONTROLTRACE_HANDLE { Value: 0 },
                    name.as_ptr(),
                    &mut props().p,
                    EVENT_TRACE_CONTROL_STOP,
                );
                rc = StartTraceW(&mut session, name.as_ptr(), &mut props().p);
            }
            ensure!(rc == 0, "StartTrace {rc}");
            let trace = Self {
                session,
                counts: Arc::default(),
                at: Instant::now(),
            };
            let rc = EnableTraceEx2(
                session,
                &DXGI,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER,
                5,
                0x8000000000000002,
                0,
                1000,
                null(),
            );
            ensure!(rc == 0, "DXGI {rc}");
            let mut log: EVENT_TRACE_LOGFILEW = zeroed();
            log.LoggerName = name.as_mut_ptr();
            log.Anonymous1.ProcessTraceMode =
                PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
            log.Anonymous2.EventRecordCallback = Some(event);
            let counts = trace.counts.clone();
            log.Context = Arc::as_ptr(&counts) as *mut _;
            let consumer = OpenTraceW(&mut log);
            ensure!(consumer.Value != u64::MAX, "OpenTrace");
            if let Err(e) = std::thread::Builder::new()
                .name("DXGI".into())
                .spawn(move || {
                    ProcessTrace(&consumer, 1, null(), null());
                    CloseTrace(consumer);
                    drop((counts, name));
                })
            {
                CloseTrace(consumer);
                return Err(e.into());
            }
            Ok(trace)
        }
    }
    pub fn read(&mut self, pid: u32) -> (u32, u32) {
        let elapsed = self.at.elapsed().as_secs_f64().max(0.1);
        self.at = Instant::now();
        let ((id, _), n) = self
            .counts
            .lock()
            .unwrap()
            .drain()
            .filter(|((id, _), _)| *id != std::process::id() && (pid == 0 || *id == pid))
            .max_by_key(|(_, n)| *n)
            .unwrap_or_default();
        (id, (n as f64 / elapsed).round().min(32767.) as u32)
    }
}
