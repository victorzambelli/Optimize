//! Short Direct3D 11 compute benchmark. Uses only system libraries, one small
//! buffer pair and bursts of a few milliseconds, well below the driver timeout.
use std::{
    ffi::c_void,
    fmt::Write,
    ptr::{null, null_mut},
    sync::Mutex,
    time::{Duration, Instant},
};
use windows_sys::{
    core::GUID,
    Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
};

type Hr = i32;
/// One COM reference. Methods are called by their documented table position.
struct Com(*mut c_void);
impl Com {
    unsafe fn method(&self, index: usize) -> *const c_void {
        *(*self.0.cast::<*const *const c_void>()).add(index)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: IUnknown::Release of an owned reference.
        unsafe {
            let f: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(self.method(2));
            f(self.0);
        }
    }
}
macro_rules! call {
    ($o:expr, $i:expr, ($($t:ty),*) -> $r:ty, $($a:expr),*) => {{
        let f: unsafe extern "system" fn(*mut c_void, $($t),*) -> $r = std::mem::transmute($o.method($i));
        f($o.0, $($a),*)
    }};
}
#[repr(C)]
struct BufferDesc {
    bytes: u32,
    usage: u32,
    bind: u32,
    cpu: u32,
    misc: u32,
    stride: u32,
}
#[repr(C)]
struct QueryDesc {
    kind: u32,
    misc: u32,
}
const SOURCE: &str = "RWStructuredBuffer<float4> d:register(u0);[numthreads(256,1,1)]void main(uint i:SV_DispatchThreadID){float4 a=d[i],b=float4(1.0001,0.9999,1.0002,0.9998);[loop]for(int n=0;n<256;n++){a=a*b+b;b=b*a+0.5;a=frac(a);b=frac(b)+0.5;}d[i]=a;}";
/// Threads x iterations x two multiply-add operations on four components.
const ITEMS: u32 = 1 << 16;
const FLOPS: f64 = ITEMS as f64 * 256.0 * 2.0 * 8.0;
const COPY: u32 = 64 << 20;

fn library(name: &str, symbol: &[u8]) -> Result<unsafe extern "system" fn() -> isize, String> {
    // SAFETY: System32 only, terminated names.
    unsafe {
        let m = LoadLibraryExW(
            crate::w(name).as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if m.is_null() {
            return Err(format!("{name} indisponível"));
        }
        GetProcAddress(m, symbol.as_ptr()).ok_or_else(|| format!("{name} incompatível"))
    }
}
fn check(hr: Hr, what: &str) -> Result<(), String> {
    if hr < 0 {
        Err(format!("{what} (0x{:08X})", hr as u32))
    } else {
        Ok(())
    }
}

struct Gpu {
    device: Com,
    context: Com,
}
impl Gpu {
    /// Driver type 1 is hardware. Type 5 is the Windows software renderer used by the test.
    fn new(driver: u32) -> Result<Self, String> {
        type Create = unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            u32,
            *const u32,
            u32,
            u32,
            *mut *mut c_void,
            *mut u32,
            *mut *mut c_void,
        ) -> Hr;
        let (mut device, mut context, mut level) = (null_mut(), null_mut(), 0);
        // SAFETY: documented signature, outputs owned by the wrappers on success.
        unsafe {
            let f: Create = std::mem::transmute(library("d3d11.dll", b"D3D11CreateDevice\0")?);
            check(
                f(
                    null_mut(),
                    driver,
                    null_mut(),
                    0,
                    [0xb000u32].as_ptr(),
                    1,
                    7,
                    &mut device,
                    &mut level,
                    &mut context,
                ),
                "Direct3D 11 indisponível",
            )?;
        }
        Ok(Self {
            device: Com(device),
            context: Com(context),
        })
    }
    fn name(&self) -> Option<String> {
        let dxgi = GUID::from_u128(0x54ec77fa_1377_44e6_8c32_88fd5f44c84c);
        // SAFETY: QueryInterface, IDXGIDevice::GetAdapter and IDXGIAdapter::GetDesc.
        unsafe {
            let mut raw = null_mut();
            if call!(self.device, 0, (*const GUID, *mut *mut c_void) -> Hr, &dxgi, &mut raw) < 0 {
                return None;
            }
            let dxgi = Com(raw);
            let mut raw = null_mut();
            if call!(dxgi, 7, (*mut *mut c_void) -> Hr, &mut raw) < 0 {
                return None;
            }
            let adapter = Com(raw);
            // DXGI_ADAPTER_DESC starts with a 128-character name and fits in 304 bytes.
            let mut desc = [0u64; 48];
            if call!(adapter, 8, (*mut c_void) -> Hr, desc.as_mut_ptr().cast()) < 0 {
                return None;
            }
            let text = std::slice::from_raw_parts(desc.as_ptr().cast::<u16>(), 128);
            let n = text.iter().position(|&c| c == 0).unwrap_or(128);
            Some(
                String::from_utf16_lossy(&text[..n])
                    .trim()
                    .replace(char::is_control, " "),
            )
        }
    }
    fn buffer(&self, bytes: u32, structured: bool) -> Result<Com, String> {
        let desc = BufferDesc {
            bytes,
            usage: 0,
            bind: 0x80, // unordered access
            cpu: 0,
            misc: if structured { 0x40 } else { 0x20 },
            stride: if structured { 16 } else { 0 },
        };
        let mut raw = null_mut();
        // SAFETY: ID3D11Device::CreateBuffer without initial data.
        unsafe {
            check(
                call!(self.device, 3, (*const BufferDesc, *const c_void, *mut *mut c_void) -> Hr, &desc, null(), &mut raw),
                "memória de vídeo indisponível",
            )?;
        }
        Ok(Com(raw))
    }
    /// Waits for every command already sent. Bounded even if the device is lost.
    fn finish(&self) -> Result<(), String> {
        let mut raw = null_mut();
        // SAFETY: event query, End, Flush and GetData with a BOOL output.
        unsafe {
            check(
                call!(self.device, 24, (*const QueryDesc, *mut *mut c_void) -> Hr, &QueryDesc { kind: 0, misc: 0 }, &mut raw),
                "consulta indisponível",
            )?;
            let query = Com(raw);
            call!(self.context, 28, (*mut c_void) -> (), query.0);
            call!(self.context, 111, () -> (),);
            let start = Instant::now();
            loop {
                let mut done = 0i32;
                let hr = call!(self.context, 29, (*mut c_void, *mut c_void, u32, u32) -> Hr, query.0, (&mut done as *mut i32).cast(), 4, 0);
                check(hr, "dispositivo de vídeo reiniciado")?;
                if hr == 0 && done != 0 {
                    return Ok(());
                }
                if start.elapsed() > Duration::from_secs(5) {
                    return Err("a GPU não respondeu em 5 s".into());
                }
                std::hint::spin_loop();
            }
        }
    }
    fn compute(&self, budget: Duration, stop: &dyn Fn() -> bool) -> Result<f64, String> {
        type Compile = unsafe extern "system" fn(
            *const c_void,
            usize,
            *const u8,
            *const c_void,
            *mut c_void,
            *const u8,
            *const u8,
            u32,
            u32,
            *mut *mut c_void,
            *mut *mut c_void,
        ) -> Hr;
        let (mut raw, mut shader, mut view) = (null_mut(), null_mut(), null_mut());
        // SAFETY: documented signatures and table positions, owned outputs.
        unsafe {
            let f: Compile = std::mem::transmute(library("d3dcompiler_47.dll", b"D3DCompile\0")?);
            let mut errors = null_mut();
            let hr = f(
                SOURCE.as_ptr().cast(),
                SOURCE.len(),
                null(),
                null(),
                null_mut(),
                c"main".as_ptr().cast(),
                c"cs_5_0".as_ptr().cast(),
                0,
                0,
                &mut raw,
                &mut errors,
            );
            if !errors.is_null() {
                drop(Com(errors));
            }
            check(hr, "programa de teste recusado")?;
            let code = Com(raw);
            // ID3DBlob: GetBufferPointer and GetBufferSize.
            let data = call!(code, 3, () -> *const c_void,);
            let len = call!(code, 4, () -> usize,);
            check(
                call!(self.device, 18, (*const c_void, usize, *mut c_void, *mut *mut c_void) -> Hr, data, len, null_mut(), &mut shader),
                "programa de teste recusado",
            )?;
            let shader = Com(shader);
            let data = self.buffer(ITEMS * 16, true)?;
            check(
                call!(self.device, 8, (*mut c_void, *const c_void, *mut *mut c_void) -> Hr, data.0, null(), &mut view),
                "memória de vídeo indisponível",
            )?;
            let view = Com(view);
            call!(self.context, 69, (*mut c_void, *const c_void, u32) -> (), shader.0, null(), 0);
            call!(self.context, 68, (u32, u32, *const *mut c_void, *const u32) -> (), 0, 1, &view.0, null());
            let mut run = |n: u32| -> Result<Duration, String> {
                let start = Instant::now();
                for _ in 0..n {
                    call!(self.context, 41, (u32, u32, u32) -> (), ITEMS / 256, 1, 1);
                }
                self.finish()?;
                Ok(start.elapsed())
            };
            let result = burst(&mut run, budget, stop).map(|n| n * FLOPS / 1e9);
            call!(self.context, 110, () -> (),);
            result
        }
    }
    fn copy(&self, budget: Duration, stop: &dyn Fn() -> bool, bytes: u32) -> Result<f64, String> {
        let (a, b) = (self.buffer(bytes, false)?, self.buffer(bytes, false)?);
        let mut run = |n: u32| -> Result<Duration, String> {
            let start = Instant::now();
            for i in 0..n {
                let (to, from) = if i % 2 == 0 { (&a, &b) } else { (&b, &a) };
                // SAFETY: ID3D11DeviceContext::CopyResource with equal buffers.
                unsafe { call!(self.context, 47, (*mut c_void, *mut c_void) -> (), to.0, from.0) };
            }
            self.finish()?;
            Ok(start.elapsed())
        };
        burst(&mut run, budget, stop).map(|n| n * f64::from(bytes) / 1e9)
    }
}
const CANCELLED: &str = "cancelado";
/// Repetitions per second. Grows each burst up to about 25 ms.
fn burst(
    run: &mut dyn FnMut(u32) -> Result<Duration, String>,
    budget: Duration,
    stop: &dyn Fn() -> bool,
) -> Result<f64, String> {
    let start = Instant::now();
    run(1)?;
    let (mut n, mut best) = (1u32, 0f64);
    while start.elapsed() < budget {
        if stop() {
            return Err(CANCELLED.into());
        }
        let t = run(n)?.as_secs_f64().max(1e-6);
        best = best.max(f64::from(n) / t);
        if t < 0.0125 && n < 4096 {
            n *= 2;
        }
    }
    if best > 0.0 {
        Ok(best)
    } else {
        Err("sem amostras no tempo disponível".into())
    }
}

static LAST: Mutex<Option<(String, [Option<f64>; 2])>> = Mutex::new(None);
pub fn report(stop: &dyn Fn() -> bool) -> String {
    let note = match crate::thermal::guard() {
        Ok(note) => note,
        Err(reason) => return reason,
    };
    let gpu = match Gpu::new(1) {
        Ok(g) => g,
        Err(e) => return format!("Teste de GPU indisponível: {e}."),
    };
    let name = gpu.name().unwrap_or_else(|| "GPU sem nome".into());
    let time = Duration::from_millis(1000);
    let results = [gpu.compute(time, stop), gpu.copy(time, stop, COPY)];
    if stop()
        || results
            .iter()
            .any(|r| r.as_ref().is_err_and(|e| e == CANCELLED))
    {
        return "Teste de GPU cancelado.".into();
    }
    let mut out = format!("TESTE DE GPU   •   Direct3D 11\n\n{name}\n\n");
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let before = last
        .take()
        .filter(|(n, _)| *n == name)
        .map_or([None; 2], |l| l.1);
    for ((title, unit), (r, old)) in [
        ("Cálculo em precisão simples", "GFLOPS"),
        ("Cópia dentro da memória da GPU", "GB/s"),
    ]
    .into_iter()
    .zip(results.iter().zip(before))
    {
        match r {
            Ok(v) => {
                let _ = write!(out, "{title}\n{v:.1} {unit}");
                if let Some(o) = old.filter(|o| *o > 0.0) {
                    let _ = write!(out, "   ({:+.1}% vs. anterior)", 100.0 * (v / o - 1.0));
                }
                out.push_str("\n\n");
            }
            Err(e) => {
                let _ = writeln!(out, "{title}\nIndisponível: {e}\n");
            }
        }
    }
    *last = Some((name, results.map(Result::ok)));
    let _ = write!(out, "{note}\n\nCerca de 1 segundo por medida, na GPU padrão do Windows para este programa. Em notebooks com duas GPUs, pode ser a integrada. Serve para comparar o mesmo computador ao longo do tempo. Não mede jogos, codificação de vídeo nem estabilidade.");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Software renderer: validates every call without using the real GPU.
    #[test]
    fn software_device() {
        let g = Gpu::new(5).unwrap();
        assert!(!g.name().unwrap().is_empty());
        let time = Duration::from_millis(60);
        assert!(g.compute(time, &|| false).unwrap() > 0.0);
        assert!(g.copy(time, &|| false, 1 << 20).unwrap() > 0.0);
        assert_eq!(g.copy(time, &|| true, 1 << 20).unwrap_err(), CANCELLED);
    }
    #[test]
    fn bursts_stay_short() {
        let mut largest = 0;
        let mut run = |n: u32| {
            largest = largest.max(n);
            std::thread::sleep(Duration::from_millis(2 * u64::from(n)));
            Ok(Duration::from_millis(2 * u64::from(n)))
        };
        assert!(burst(&mut run, Duration::from_millis(120), &|| false).unwrap() > 0.0);
        assert!(largest <= 16);
        assert!(
            burst(&mut |_| Err("x".into()), Duration::from_millis(9), &|| {
                false
            })
            .is_err()
        );
    }
}
