//! Machine readings for `@clpp.sys`: CPU, memory, disks, network, processes,
//! GPUs and temperatures. They talk to the system directly (Windows API,
//! Linux /proc and /sys) without extra libraries, and cost well under a
//! millisecond, except `processes`, which opens every process once.
//!
//! Readings that compare two moments (CPU use, network speed, process CPU)
//! keep the previous moment here; the first call measures over a short wait.
//! Values a machine does not report are -1. Other systems and the browser
//! get empty results.

use super::SVal;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A dictionary with string keys.
fn record(fields: Vec<(&str, SVal)>) -> SVal {
    SVal::Map(fields.into_iter().map(|(k, v)| (SVal::Str(k.to_string()), v)).collect())
}

fn num(n: u64) -> SVal {
    SVal::Int(n.min(i64::MAX as u64) as i64)
}

/// Rounds a percentage to one decimal.
fn percent(p: f64) -> SVal {
    SVal::Float((p.clamp(0.0, 100.0) * 10.0).round() / 10.0)
}

// ---------------------------------------------------------------- CPU use

/// (busy, total) time of the whole CPU and of each core.
type CpuTimes = (Vec<(u64, u64)>, Instant);

static CPU_LAST: Mutex<Option<CpuTimes>> = Mutex::new(None);
static CPU_USE: Mutex<Vec<f64>> = Mutex::new(Vec::new());

/// Use of the whole CPU (index 0) and of each core, in percent, since the
/// previous reading. Readings closer than 100 ms give the last values again.
fn cpu_use() -> Vec<f64> {
    let mut last = CPU_LAST.lock().unwrap();
    let mut usage = CPU_USE.lock().unwrap();
    if let Some((_, at)) = last.as_ref() {
        if at.elapsed() < Duration::from_millis(100) && !usage.is_empty() {
            return usage.clone();
        }
    }
    if last.is_none() {
        let Some(first) = os::cpu_times() else { return Vec::new() };
        *last = Some((first, Instant::now()));
        std::thread::sleep(Duration::from_millis(120));
    }
    let Some(now) = os::cpu_times() else { return Vec::new() };
    let before = &last.as_ref().unwrap().0;
    *usage = now
        .iter()
        .enumerate()
        .map(|(i, (busy, total))| {
            let (b0, t0) = before.get(i).copied().unwrap_or((0, 0));
            let dt = total.saturating_sub(t0);
            if dt == 0 { 0.0 } else { busy.saturating_sub(b0) as f64 * 100.0 / dt as f64 }
        })
        .collect();
    *last = Some((now, Instant::now()));
    usage.clone()
}

// ---------------------------------------------------------------- network speed

static NET_LAST: Mutex<Option<(HashMap<String, (u64, u64)>, Instant)>> = Mutex::new(None);

/// name, description, received, sent, link speed (bits/s), or -1.
pub struct Link {
    name: String,
    description: String,
    received: u64,
    sent: u64,
    speed: i64,
}

// ---------------------------------------------------------------- process CPU

static PROC_LAST: Mutex<Option<(HashMap<u32, u64>, Instant)>> = Mutex::new(None);

/// One process: CPU time is in 100 ns units on every system.
pub struct Proc {
    pid: u32,
    parent: u32,
    name: String,
    threads: u32,
    memory: u64,
    cpu_time: Option<u64>,
}

// ---------------------------------------------------------------- GPUs

pub struct Gpu {
    name: String,
    temperature: i64,
    usage: i64,
    memory_used: i64,
    memory_total: i64,
    power: i64,
    fan: i64,
}

// ---------------------------------------------------------------- calls

/// The machine members of `@clpp.sys`, or None for the others.
pub fn call(member: &str) -> Option<SVal> {
    Some(match member {
        "cpuName" => SVal::Str(os::cpu_name()),
        "cpuFrequency" => SVal::Int(os::cpu_mhz()),
        "cpuUsage" => percent(cpu_use().first().copied().unwrap_or(0.0)),
        "coreUsage" => SVal::List(cpu_use().into_iter().skip(1).map(percent).collect()),
        "memory" => {
            let (total, available, swap_total, swap_used) = os::memory();
            record(vec![
                ("total", num(total)),
                ("used", num(total.saturating_sub(available))),
                ("available", num(available)),
                ("swapTotal", num(swap_total)),
                ("swapUsed", num(swap_used)),
            ])
        }
        "uptime" => num(os::uptime()),
        "disks" => SVal::List(
            os::disks()
                .into_iter()
                .map(|(name, mount, kind, fs, total, available)| {
                    record(vec![
                        ("name", SVal::Str(name)),
                        ("mount", SVal::Str(mount)),
                        ("kind", SVal::Str(kind.to_string())),
                        ("fileSystem", SVal::Str(fs)),
                        ("total", num(total)),
                        ("used", num(total.saturating_sub(available))),
                        ("available", num(available)),
                    ])
                })
                .collect(),
        ),
        "network" => network(),
        "processes" => processes(),
        "gpus" => SVal::List(gpus().into_iter().map(gpu_record).collect()),
        "temperatures" => {
            let mut list: Vec<SVal> = os::temperatures()
                .into_iter()
                .map(|(label, c)| record(vec![("label", SVal::Str(label)), ("celsius", SVal::Float(c))]))
                .collect();
            for (i, g) in gpus().into_iter().enumerate() {
                if g.temperature >= 0 {
                    list.push(record(vec![("label", SVal::Str(format!("GPU {}: {}", i, g.name))), ("celsius", SVal::Float(g.temperature as f64))]));
                }
            }
            SVal::List(list)
        }
        _ => return None,
    })
}

fn network() -> SVal {
    let links = os::links();
    let mut last = NET_LAST.lock().unwrap();
    let seconds = last.as_ref().map(|(_, at)| at.elapsed().as_secs_f64()).unwrap_or(0.0);
    let before = last.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
    let list = links
        .iter()
        .map(|l| {
            let (r0, s0) = before.get(&l.name).copied().unwrap_or((l.received, l.sent));
            let rate = |now: u64, then: u64| if seconds > 0.0 { (now.saturating_sub(then) as f64 / seconds) as u64 } else { 0 };
            record(vec![
                ("name", SVal::Str(l.name.clone())),
                ("description", SVal::Str(l.description.clone())),
                ("received", num(rate(l.received, r0))),
                ("sent", num(rate(l.sent, s0))),
                ("totalReceived", num(l.received)),
                ("totalSent", num(l.sent)),
                ("speed", SVal::Int(l.speed)),
            ])
        })
        .collect();
    *last = Some((links.into_iter().map(|l| (l.name, (l.received, l.sent))).collect(), Instant::now()));
    SVal::List(list)
}

fn processes() -> SVal {
    let procs = os::processes();
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
    let mut last = PROC_LAST.lock().unwrap();
    // 100 ns units of wall time since the previous reading, for all cores.
    let wall = last.as_ref().map(|(_, at)| at.elapsed().as_secs_f64() * 1e7 * cores).unwrap_or(0.0);
    let before = last.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
    let mut list: Vec<SVal> = Vec::new();
    let mut now = HashMap::new();
    for p in &procs {
        let cpu = match (p.cpu_time, before.get(&p.pid)) {
            (Some(t), Some(t0)) if wall > 0.0 => t.saturating_sub(*t0) as f64 * 100.0 / wall,
            _ => 0.0,
        };
        if let Some(t) = p.cpu_time {
            now.insert(p.pid, t);
        }
        list.push(record(vec![
            ("pid", SVal::Int(p.pid as i64)),
            ("parent", SVal::Int(p.parent as i64)),
            ("name", SVal::Str(p.name.clone())),
            ("cpu", percent(cpu)),
            ("memory", num(p.memory)),
            ("threads", SVal::Int(p.threads as i64)),
        ]));
    }
    *last = Some((now, Instant::now()));
    SVal::List(list)
}

fn gpu_record(g: Gpu) -> SVal {
    record(vec![
        ("name", SVal::Str(g.name)),
        ("temperature", SVal::Int(g.temperature)),
        ("usage", SVal::Int(g.usage)),
        ("memoryUsed", SVal::Int(g.memory_used)),
        ("memoryTotal", SVal::Int(g.memory_total)),
        ("power", SVal::Int(g.power)),
        ("fan", SVal::Int(g.fan)),
    ])
}

// ---------------------------------------------------------------- NVIDIA (NVML)

/// Every graphics card: NVIDIA through its driver's NVML library, AMD
/// through ADL (Windows) or amdgpu (Linux), and, on Windows, the name, use
/// and memory of any card through DXGI and the system's GPU counters.
fn gpus() -> Vec<Gpu> {
    #[cfg(windows)]
    {
        gpu_win::gpus()
    }
    #[cfg(target_os = "linux")]
    {
        let mut list = nvml::gpus();
        list.extend(os::amd_gpus());
        list
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Vec::new()
    }
}

#[cfg(any(windows, target_os = "linux"))]
mod nvml {
    use super::Gpu;
    use std::ffi::c_void;
    use std::sync::OnceLock;

    type Device = *mut c_void;

    struct Api {
        count: unsafe extern "C" fn(*mut u32) -> i32,
        handle: unsafe extern "C" fn(u32, *mut Device) -> i32,
        name: unsafe extern "C" fn(Device, *mut u8, u32) -> i32,
        temperature: unsafe extern "C" fn(Device, u32, *mut u32) -> i32,
        utilization: unsafe extern "C" fn(Device, *mut [u32; 2]) -> i32,
        memory: unsafe extern "C" fn(Device, *mut [u64; 3]) -> i32,
        power: unsafe extern "C" fn(Device, *mut u32) -> i32,
        fan: unsafe extern "C" fn(Device, *mut u32) -> i32,
    }

    // The function pointers come from a library that stays loaded.
    unsafe impl Send for Api {}
    unsafe impl Sync for Api {}

    static API: OnceLock<Option<Api>> = OnceLock::new();

    fn load() -> Option<Api> {
        let files: &[&str] = if cfg!(windows) {
            &["nvml.dll", "C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll"]
        } else {
            &["libnvidia-ml.so.1", "libnvidia-ml.so"]
        };
        let lib = files.iter().map(|f| unsafe { super::os::open(f) }).find(|h| *h != 0)?;
        let sym = |name: &str| -> Option<usize> {
            let addr = unsafe { super::os::symbol(lib, name) };
            (addr != 0).then_some(addr)
        };
        unsafe {
            let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(sym("nvmlInit_v2")?);
            if init() != 0 {
                return None;
            }
            Some(Api {
                count: std::mem::transmute(sym("nvmlDeviceGetCount_v2")?),
                handle: std::mem::transmute(sym("nvmlDeviceGetHandleByIndex_v2")?),
                name: std::mem::transmute(sym("nvmlDeviceGetName")?),
                temperature: std::mem::transmute(sym("nvmlDeviceGetTemperature")?),
                utilization: std::mem::transmute(sym("nvmlDeviceGetUtilizationRates")?),
                memory: std::mem::transmute(sym("nvmlDeviceGetMemoryInfo")?),
                power: std::mem::transmute(sym("nvmlDeviceGetPowerUsage")?),
                fan: std::mem::transmute(sym("nvmlDeviceGetFanSpeed")?),
            })
        }
    }

    pub fn gpus() -> Vec<Gpu> {
        let Some(api) = API.get_or_init(load) else { return Vec::new() };
        let mut out = Vec::new();
        unsafe {
            let mut n = 0u32;
            if (api.count)(&mut n) != 0 {
                return out;
            }
            for i in 0..n {
                let mut dev: Device = std::ptr::null_mut();
                if (api.handle)(i, &mut dev) != 0 {
                    continue;
                }
                let mut name = [0u8; 96];
                let name = if (api.name)(dev, name.as_mut_ptr(), name.len() as u32) == 0 {
                    let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
                    String::from_utf8_lossy(&name[..end]).into_owned()
                } else {
                    "NVIDIA GPU".to_string()
                };
                let one = |f: unsafe extern "C" fn(Device, *mut u32) -> i32| {
                    let mut v = 0u32;
                    if f(dev, &mut v) == 0 { v as i64 } else { -1 }
                };
                let mut t = 0u32;
                let temperature = if (api.temperature)(dev, 0, &mut t) == 0 { t as i64 } else { -1 };
                let mut util = [0u32; 2];
                let usage = if (api.utilization)(dev, &mut util) == 0 { util[0] as i64 } else { -1 };
                let mut mem = [0u64; 3];
                let (memory_total, memory_used) = if (api.memory)(dev, &mut mem) == 0 { (mem[0] as i64, mem[2] as i64) } else { (-1, -1) };
                let power = one(api.power);
                out.push(Gpu {
                    name,
                    temperature,
                    usage,
                    memory_used,
                    memory_total,
                    // NVML reports milliwatts.
                    power: if power < 0 { -1 } else { power / 1000 },
                    fan: one(api.fan),
                });
            }
        }
        out
    }
}

// ---------------------------------------------------------------- GPUs on Windows

#[cfg(windows)]
mod gpu_win {
    use super::Gpu;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);

    #[link(name = "dxgi")]
    extern "system" {
        fn CreateDXGIFactory1(iid: *const Guid, factory: *mut *mut c_void) -> i32;
    }

    #[link(name = "pdh")]
    extern "system" {
        fn PdhOpenQueryW(source: *const u16, user: usize, query: *mut usize) -> i32;
        fn PdhAddEnglishCounterW(query: usize, path: *const u16, user: usize, counter: *mut usize) -> i32;
        fn PdhCollectQueryData(query: usize) -> i32;
        fn PdhGetFormattedCounterArrayW(counter: usize, format: u32, size: *mut u32, count: *mut u32, items: *mut u8) -> i32;
    }

    /// One adapter from DXGI: name, vendor, dedicated memory, LUID text.
    struct Adapter {
        name: String,
        vendor: u32,
        memory: u64,
        luid: String,
    }

    /// Calls method `slot` of a COM object (its vtable is the first pointer).
    unsafe fn method(object: *mut c_void, slot: usize) -> usize {
        let vtable = *(object as *const *const usize);
        *vtable.add(slot)
    }

    fn adapters() -> Vec<Adapter> {
        // IID_IDXGIFactory1 {770aae78-f26f-4dba-a829-253c83d1b387}
        let iid = Guid(0x770aae78, 0xf26f, 0x4dba, [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87]);
        let mut out = Vec::new();
        unsafe {
            let mut factory: *mut c_void = std::ptr::null_mut();
            if CreateDXGIFactory1(&iid, &mut factory) != 0 || factory.is_null() {
                return out;
            }
            type Enum = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
            type Desc = unsafe extern "system" fn(*mut c_void, *mut [u8; 312]) -> i32;
            type Release = unsafe extern "system" fn(*mut c_void) -> u32;
            let enum_adapters: Enum = std::mem::transmute(method(factory, 12));
            let mut i = 0;
            loop {
                let mut adapter: *mut c_void = std::ptr::null_mut();
                if enum_adapters(factory, i, &mut adapter) != 0 || adapter.is_null() {
                    break;
                }
                i += 1;
                let get_desc: Desc = std::mem::transmute(method(adapter, 10));
                let mut d = [0u8; 312];
                if get_desc(adapter, &mut d) == 0 {
                    let u32_at = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
                    let name: Vec<u16> = d[..256].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                    let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
                    let vendor = u32_at(256);
                    let flags = u32_at(304);
                    // Skip software adapters (Microsoft Basic Render Driver).
                    if flags & 2 == 0 && vendor != 0x1414 {
                        out.push(Adapter {
                            name: String::from_utf16_lossy(&name[..end]).trim().to_string(),
                            vendor,
                            memory: u64::from_le_bytes(d[272..280].try_into().unwrap()),
                            luid: format!("luid_0x{:08X}_0x{:08X}", u32_at(300), u32_at(296)),
                        });
                    }
                }
                let release: Release = std::mem::transmute(method(adapter, 2));
                release(adapter);
            }
            let release: Release = std::mem::transmute(method(factory, 2));
            release(factory);
        }
        out
    }

    // ------------------------------------------------ system GPU counters

    struct Counters {
        query: usize,
        engines: usize,
        memory: usize,
        at: Instant,
    }

    static PDH: Mutex<Option<Counters>> = Mutex::new(None);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// (instance name, value) of every instance of a counter.
    unsafe fn values(counter: usize) -> Vec<(String, f64)> {
        const PDH_FMT_DOUBLE: u32 = 0x200;
        let (mut size, mut count) = (0u32, 0u32);
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut());
        if size == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u8; size as usize + 64];
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, buf.as_mut_ptr()) != 0 {
            return Vec::new();
        }
        // PDH_FMT_COUNTERVALUE_ITEM_W: name pointer, status, padding, double.
        (0..count as usize)
            .map(|i| {
                let item = buf.as_ptr().add(i * 24);
                let name_ptr = *(item as *const *const u16);
                let mut len = 0;
                while *name_ptr.add(len) != 0 {
                    len += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(name_ptr, len));
                (name, std::ptr::read_unaligned(item.add(16) as *const f64))
            })
            .collect()
    }

    /// Use (%) and dedicated memory in use (bytes) per adapter LUID text.
    fn counters() -> HashMap<String, (f64, u64)> {
        let mut out: HashMap<String, (f64, u64)> = HashMap::new();
        let mut guard = PDH.lock().unwrap();
        unsafe {
            if guard.is_none() {
                let mut query = 0usize;
                if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                    return out;
                }
                let (mut engines, mut memory) = (0usize, 0usize);
                PdhAddEnglishCounterW(query, wide("\\GPU Engine(*)\\Utilization Percentage").as_ptr(), 0, &mut engines);
                PdhAddEnglishCounterW(query, wide("\\GPU Adapter Memory(*)\\Dedicated Usage").as_ptr(), 0, &mut memory);
                PdhCollectQueryData(query);
                std::thread::sleep(Duration::from_millis(120));
                *guard = Some(Counters { query, engines, memory, at: Instant::now() });
            }
            let c = guard.as_mut().unwrap();
            if c.at.elapsed() >= Duration::from_millis(50) {
                PdhCollectQueryData(c.query);
                c.at = Instant::now();
            }
            // Use is the busiest engine type, as Task Manager shows it.
            let mut by_type: HashMap<(String, String), f64> = HashMap::new();
            for (name, v) in values(c.engines) {
                let Some(l) = name.find("luid_") else { continue };
                let luid = name[l..].split("_phys").next().unwrap_or("").to_string();
                let kind = name.rsplit("engtype_").next().unwrap_or("").to_string();
                *by_type.entry((luid, kind)).or_insert(0.0) += v;
            }
            for ((luid, _), v) in by_type {
                let e = out.entry(luid).or_insert((0.0, 0));
                e.0 = e.0.max(v.min(100.0));
            }
            for (name, v) in values(c.memory) {
                let luid = name.split("_phys").next().unwrap_or("").to_string();
                out.entry(luid).or_insert((0.0, 0)).1 = v.max(0.0) as u64;
            }
        }
        out
    }

    // ------------------------------------------------ AMD (ADL)

    struct Adl {
        context: usize,
        /// (adapter index, name) of each physical card, one per bus.
        cards: Vec<(i32, String)>,
        temperature: unsafe extern "C" fn(usize, i32, i32, *mut i32) -> i32,
        status: unsafe extern "C" fn(usize, i32, *mut [i32; 18]) -> i32,
        fan: unsafe extern "C" fn(usize, i32, *mut [i32; 8]) -> i32,
        power: Option<unsafe extern "C" fn(usize, i32, i32, *mut i32) -> i32>,
    }

    unsafe impl Send for Adl {}
    unsafe impl Sync for Adl {}

    static ADL: OnceLock<Option<Adl>> = OnceLock::new();

    extern "C" fn adl_alloc(size: i32) -> *mut c_void {
        // ADL keeps what it allocates for the life of the program.
        Box::into_raw(vec![0u8; size.max(1) as usize].into_boxed_slice()) as *mut c_void
    }

    fn adl_load() -> Option<Adl> {
        let lib = unsafe { super::os::open("atiadlxx.dll") };
        if lib == 0 {
            return None;
        }
        let sym = |name: &str| -> Option<usize> {
            let a = unsafe { super::os::symbol(lib, name) };
            (a != 0).then_some(a)
        };
        unsafe {
            let create: unsafe extern "C" fn(extern "C" fn(i32) -> *mut c_void, i32, *mut usize) -> i32 = std::mem::transmute(sym("ADL2_Main_Control_Create")?);
            let mut context = 0usize;
            if create(adl_alloc, 1, &mut context) != 0 {
                return None;
            }
            let count_fn: unsafe extern "C" fn(usize, *mut i32) -> i32 = std::mem::transmute(sym("ADL2_Adapter_NumberOfAdapters_Get")?);
            let info_fn: unsafe extern "C" fn(usize, *mut u8, i32) -> i32 = std::mem::transmute(sym("ADL2_Adapter_AdapterInfo_Get")?);
            let caps_fn: unsafe extern "C" fn(usize, i32, *mut i32, *mut i32, *mut i32) -> i32 = std::mem::transmute(sym("ADL2_Overdrive_Caps")?);
            let mut n = 0i32;
            if count_fn(context, &mut n) != 0 || n <= 0 {
                return None;
            }
            // AdapterInfo (Windows) is 1572 bytes.
            const SIZE: usize = 1572;
            let mut info = vec![0u8; SIZE * n as usize];
            for i in 0..n as usize {
                info[i * SIZE..i * SIZE + 4].copy_from_slice(&(SIZE as i32).to_le_bytes());
            }
            if info_fn(context, info.as_mut_ptr(), info.len() as i32) != 0 {
                return None;
            }
            let mut cards = Vec::new();
            let mut buses = std::collections::HashSet::new();
            for i in 0..n as usize {
                let a = &info[i * SIZE..(i + 1) * SIZE];
                let int = |o: usize| i32::from_le_bytes(a[o..o + 4].try_into().unwrap());
                let (index, bus, present) = (int(4), int(264), int(792));
                if present == 0 || !buses.insert(bus) {
                    continue;
                }
                let (mut supported, mut enabled, mut version) = (0, 0, 0);
                // Overdrive N (version 7) reports temperature, activity and fan.
                if caps_fn(context, index, &mut supported, &mut enabled, &mut version) != 0 || version != 7 {
                    continue;
                }
                let raw = &a[280..536];
                let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
                cards.push((index, String::from_utf8_lossy(&raw[..end]).trim().to_string()));
            }
            Some(Adl {
                context,
                cards,
                temperature: std::mem::transmute(sym("ADL2_OverdriveN_Temperature_Get")?),
                status: std::mem::transmute(sym("ADL2_OverdriveN_PerformanceStatus_Get")?),
                fan: std::mem::transmute(sym("ADL2_OverdriveN_FanControl_Get")?),
                power: sym("ADL2_Overdrive6_CurrentPower_Get").map(|a| std::mem::transmute(a)),
            })
        }
    }

    /// Temperature (°C), activity (%), fan (%), power (W) of the AMD card at `nth`.
    fn adl_reading(nth: usize) -> Option<(i64, i64, i64, i64)> {
        let adl = ADL.get_or_init(adl_load).as_ref()?;
        let (index, _) = adl.cards.get(nth)?;
        unsafe {
            let mut t = 0i32;
            let temperature = if (adl.temperature)(adl.context, *index, 1, &mut t) == 0 { (t / 1000) as i64 } else { -1 };
            let mut st = [0i32; 18];
            let usage = if (adl.status)(adl.context, *index, &mut st) == 0 { st[6] as i64 } else { -1 };
            let mut f = [0i32; 8];
            // iCurrentFanSpeedMode: 1 = percent, 2 = RPM.
            let fan = if (adl.fan)(adl.context, *index, &mut f) == 0 && f[2] == 1 { f[3] as i64 } else { -1 };
            let power = match adl.power {
                // Watts in 8.8 fixed point.
                Some(p) => {
                    let mut w = 0i32;
                    if p(adl.context, *index, 0, &mut w) == 0 { (w >> 8) as i64 } else { -1 }
                }
                None => -1,
            };
            Some((temperature, usage, fan, power))
        }
    }

    pub fn gpus() -> Vec<Gpu> {
        let live = counters();
        let nvidia = super::nvml::gpus();
        let (mut nv_next, mut amd_next) = (0, 0);
        let mut out = Vec::new();
        for a in adapters() {
            let (usage, used) = live.get(&a.luid).copied().unwrap_or((-1.0, 0));
            let mut g = Gpu {
                name: a.name.clone(),
                temperature: -1,
                usage: if usage < 0.0 { -1 } else { usage.round() as i64 },
                memory_used: if live.contains_key(&a.luid) { used as i64 } else { -1 },
                memory_total: a.memory as i64,
                power: -1,
                fan: -1,
            };
            match a.vendor {
                0x10DE => {
                    if let Some(n) = nvidia.get(nv_next) {
                        g.temperature = n.temperature;
                        g.power = n.power;
                        g.fan = n.fan;
                        if n.usage >= 0 {
                            g.usage = n.usage;
                        }
                    }
                    nv_next += 1;
                }
                0x1002 => {
                    if let Some((t, u, f, p)) = adl_reading(amd_next) {
                        g.temperature = t;
                        g.fan = f;
                        g.power = p;
                        if u >= 0 {
                            g.usage = u;
                        }
                    }
                    amd_next += 1;
                }
                _ => {}
            }
            out.push(g);
        }
        out
    }
}

// ---------------------------------------------------------------- Windows

#[cfg(windows)]
mod os {
    use super::{Link, Proc};
    use std::ffi::c_void;

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    impl FileTime {
        fn get(self) -> u64 {
            (self.high as u64) << 32 | self.low as u64
        }
    }

    #[repr(C)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended: u64,
    }

    #[repr(C)]
    struct ProcessEntry {
        size: u32,
        usage: u32,
        pid: u32,
        heap: usize,
        module: u32,
        threads: u32,
        parent: u32,
        priority: i32,
        flags: u32,
        exe: [u16; 260],
    }

    #[repr(C)]
    #[derive(Default)]
    struct MemoryCounters {
        cb: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        quota: [usize; 6],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
        fn GetTickCount64() -> u64;
        fn GetLogicalDriveStringsW(len: u32, buffer: *mut u16) -> u32;
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn GetDiskFreeSpaceExW(root: *const u16, free_to_caller: *mut u64, total: *mut u64, free: *mut u64) -> i32;
        fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_len: u32, serial: *mut u32, max_len: *mut u32, flags: *mut u32, fs: *mut u16, fs_len: u32) -> i32;
        fn SetErrorMode(mode: u32) -> u32;
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
        fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
        fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn GetProcessTimes(process: Handle, created: *mut FileTime, exited: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
        fn K32GetProcessMemoryInfo(process: Handle, counters: *mut MemoryCounters, cb: u32) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn NtQuerySystemInformation(class: u32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(key: isize, subkey: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, size: *mut u32) -> i32;
    }

    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetIfTable2(table: *mut *mut u8) -> u32;
        fn FreeMibTable(table: *mut c_void);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn text(w: &[u16]) -> String {
        let end = w.iter().position(|c| *c == 0).unwrap_or(w.len());
        String::from_utf16_lossy(&w[..end])
    }

    pub unsafe fn open(file: &str) -> usize {
        LoadLibraryW(wide(file).as_ptr()) as usize
    }

    pub unsafe fn symbol(lib: usize, name: &str) -> usize {
        let Ok(c) = std::ffi::CString::new(name) else { return 0 };
        GetProcAddress(lib as *mut c_void, c.as_ptr() as *const u8) as usize
    }

    const CPU_KEY: &str = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0";
    const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;

    pub fn cpu_name() -> String {
        let mut buf = [0u16; 128];
        let mut size = (buf.len() * 2) as u32;
        let ok = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, wide(CPU_KEY).as_ptr(), wide("ProcessorNameString").as_ptr(), 0x2, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut size) };
        if ok == 0 { text(&buf).split_whitespace().collect::<Vec<_>>().join(" ") } else { String::new() }
    }

    pub fn cpu_mhz() -> i64 {
        let mut mhz = 0u32;
        let mut size = 4u32;
        let ok = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, wide(CPU_KEY).as_ptr(), wide("~MHz").as_ptr(), 0x10, std::ptr::null_mut(), &mut mhz as *mut u32 as *mut c_void, &mut size) };
        if ok == 0 { mhz as i64 } else { -1 }
    }

    /// (busy, total) for the whole CPU, then each core, in 100 ns units.
    pub fn cpu_times() -> Option<Vec<(u64, u64)>> {
        let (mut idle, mut kernel, mut user) = (FileTime::default(), FileTime::default(), FileTime::default());
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
            return None;
        }
        // Kernel time includes idle time.
        let total = kernel.get() + user.get();
        let mut out = vec![(total.saturating_sub(idle.get()), total)];
        // SystemProcessorPerformanceInformation: idle, kernel, user, dpc, interrupt (i64), count (u32).
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let mut buf = vec![[0i64; 6]; cores];
        let mut ret = 0u32;
        let ok = unsafe { NtQuerySystemInformation(8, buf.as_mut_ptr() as *mut c_void, (cores * 48) as u32, &mut ret) };
        if ok == 0 {
            for core in buf.iter().take(ret as usize / 48) {
                let total = (core[1] + core[2]) as u64;
                out.push((total.saturating_sub(core[0] as u64), total));
            }
        }
        Some(out)
    }

    /// total, available, swap total, swap used (bytes).
    pub fn memory() -> (u64, u64, u64, u64) {
        let mut m: MemoryStatus = unsafe { std::mem::zeroed() };
        m.length = std::mem::size_of::<MemoryStatus>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return (0, 0, 0, 0);
        }
        // The page file is the commit limit beyond physical memory.
        let swap_total = m.total_page_file.saturating_sub(m.total_phys);
        let committed = m.total_page_file.saturating_sub(m.avail_page_file);
        let swap_used = committed.saturating_sub(m.total_phys.saturating_sub(m.avail_phys)).min(swap_total);
        (m.total_phys, m.avail_phys, swap_total, swap_used)
    }

    pub fn uptime() -> u64 {
        unsafe { GetTickCount64() / 1000 }
    }

    /// name, mount, kind, file system, total, available.
    pub fn disks() -> Vec<(String, String, &'static str, String, u64, u64)> {
        let mut buf = [0u16; 512];
        let len = unsafe { GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) } as usize;
        let mut out = Vec::new();
        // An empty card reader would show "no disk" dialogs without this.
        let old = unsafe { SetErrorMode(0x0001 | 0x8000) };
        for root in buf[..len.min(buf.len())].split(|c| *c == 0).filter(|r| !r.is_empty()) {
            let root_w: Vec<u16> = root.iter().copied().chain(std::iter::once(0)).collect();
            let kind = match unsafe { GetDriveTypeW(root_w.as_ptr()) } {
                2 => "removable",
                3 => "fixed",
                4 => "network",
                5 => "cdrom",
                6 => "ram",
                _ => "unknown",
            };
            let (mut free_caller, mut total, mut free) = (0u64, 0u64, 0u64);
            if unsafe { GetDiskFreeSpaceExW(root_w.as_ptr(), &mut free_caller, &mut total, &mut free) } == 0 {
                continue;
            }
            let mut label = [0u16; 261];
            let mut fs = [0u16; 261];
            unsafe { GetVolumeInformationW(root_w.as_ptr(), label.as_mut_ptr(), 261, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), fs.as_mut_ptr(), 261) };
            let mount = String::from_utf16_lossy(root).replace('\\', "/");
            let letter = mount.trim_end_matches('/').to_string();
            let label = text(&label);
            let name = if label.is_empty() { letter } else { format!("{} ({})", label, letter) };
            out.push((name, mount, kind, text(&fs), total, free_caller));
        }
        unsafe { SetErrorMode(old) };
        out
    }

    /// Network adapters that are hardware, not filters, and up.
    pub fn links() -> Vec<Link> {
        let mut table: *mut u8 = std::ptr::null_mut();
        if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() {
            return Vec::new();
        }
        let mut out = Vec::new();
        unsafe {
            let count = *(table as *const u32) as usize;
            // MIB_IF_ROW2 is 1352 bytes; the rows start after an 8-byte header.
            for i in 0..count {
                let row = table.add(8 + i * 1352);
                let u32_at = |off: usize| *(row.add(off) as *const u32);
                let u64_at = |off: usize| std::ptr::read_unaligned(row.add(off) as *const u64);
                let flags = *row.add(1152);
                let hardware = flags & 1 != 0;
                let filter = flags & 2 != 0;
                let kind = u32_at(1128);
                let up = u32_at(1156) == 1;
                if !hardware || filter || kind == 24 || !up {
                    continue;
                }
                let alias = std::slice::from_raw_parts(row.add(28) as *const u16, 257);
                let descr = std::slice::from_raw_parts(row.add(542) as *const u16, 257);
                out.push(Link {
                    name: text(alias),
                    description: text(descr),
                    received: u64_at(1208),
                    sent: u64_at(1280),
                    speed: u64_at(1200).min(i64::MAX as u64) as i64,
                });
            }
            FreeMibTable(table as *mut c_void);
        }
        out
    }

    pub fn processes() -> Vec<Proc> {
        let snap = unsafe { CreateToolhelp32Snapshot(0x2, 0) };
        if snap as isize == -1 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut e: ProcessEntry = unsafe { std::mem::zeroed() };
        e.size = std::mem::size_of::<ProcessEntry>() as u32;
        let mut more = unsafe { Process32FirstW(snap, &mut e) } != 0;
        while more {
            let (mut memory, mut cpu_time) = (0u64, None);
            // PROCESS_QUERY_LIMITED_INFORMATION is enough for times and memory.
            let h = unsafe { OpenProcess(0x1000, 0, e.pid) };
            if !h.is_null() {
                let mut c = MemoryCounters { cb: std::mem::size_of::<MemoryCounters>() as u32, ..Default::default() };
                if unsafe { K32GetProcessMemoryInfo(h, &mut c, c.cb) } != 0 {
                    memory = c.working_set as u64;
                }
                let (mut a, mut b, mut k, mut u) = (FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default());
                if unsafe { GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u) } != 0 {
                    cpu_time = Some(k.get() + u.get());
                }
                unsafe { CloseHandle(h) };
            }
            let name = if e.pid == 0 { "System Idle Process".to_string() } else { text(&e.exe) };
            out.push(Proc { pid: e.pid, parent: e.parent, name, threads: e.threads, memory, cpu_time });
            more = unsafe { Process32NextW(snap, &mut e) } != 0;
        }
        unsafe { CloseHandle(snap) };
        out
    }

    /// Windows only reports CPU temperatures through hardware drivers.
    pub fn temperatures() -> Vec<(String, f64)> {
        Vec::new()
    }
}

// ---------------------------------------------------------------- Linux

#[cfg(target_os = "linux")]
mod os {
    use super::{Link, Proc};
    use std::ffi::{c_char, c_void};

    #[link(name = "dl")]
    extern "C" {
        fn dlopen(file: *const c_char, mode: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    extern "C" {
        fn statvfs(path: *const c_char, buf: *mut [u64; 16]) -> i32;
        fn sysconf(name: i32) -> i64;
    }

    pub unsafe fn open(file: &str) -> usize {
        let Ok(c) = std::ffi::CString::new(file) else { return 0 };
        dlopen(c.as_ptr(), 2) as usize
    }

    pub unsafe fn symbol(lib: usize, name: &str) -> usize {
        let Ok(c) = std::ffi::CString::new(name) else { return 0 };
        dlsym(lib as *mut c_void, c.as_ptr()) as usize
    }

    fn read(path: &str) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    /// The first number after `key:` in a "key: value" file, like /proc/meminfo.
    fn field(text: &str, key: &str) -> Option<u64> {
        text.lines().find(|l| l.starts_with(key) && l[key.len()..].trim_start().starts_with(':'))?.split(':').nth(1)?.split_whitespace().next()?.parse().ok()
    }

    pub fn cpu_name() -> String {
        read("/proc/cpuinfo").lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default()
    }

    pub fn cpu_mhz() -> i64 {
        if let Ok(khz) = read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq").trim().parse::<i64>() {
            return khz / 1000;
        }
        read("/proc/cpuinfo").lines().find(|l| l.starts_with("cpu MHz")).and_then(|l| l.split(':').nth(1)).and_then(|s| s.trim().parse::<f64>().ok()).map(|m| m as i64).unwrap_or(-1)
    }

    pub fn cpu_times() -> Option<Vec<(u64, u64)>> {
        let stat = read("/proc/stat");
        let out: Vec<(u64, u64)> = stat
            .lines()
            .filter(|l| l.starts_with("cpu"))
            .map(|l| {
                let v: Vec<u64> = l.split_whitespace().skip(1).filter_map(|n| n.parse().ok()).collect();
                let total: u64 = v.iter().take(8).sum();
                let idle = v.get(3).copied().unwrap_or(0) + v.get(4).copied().unwrap_or(0);
                (total.saturating_sub(idle), total)
            })
            .collect();
        (!out.is_empty()).then_some(out)
    }

    pub fn memory() -> (u64, u64, u64, u64) {
        let m = read("/proc/meminfo");
        let kb = |k: &str| field(&m, k).unwrap_or(0) * 1024;
        let swap_total = kb("SwapTotal");
        (kb("MemTotal"), kb("MemAvailable"), swap_total, swap_total.saturating_sub(kb("SwapFree")))
    }

    pub fn uptime() -> u64 {
        read("/proc/uptime").split_whitespace().next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0) as u64
    }

    pub fn disks() -> Vec<(String, String, &'static str, String, u64, u64)> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for line in read("/proc/mounts").lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            let [device, mount, fs, ..] = parts[..] else { continue };
            if !device.starts_with("/dev/") || device.starts_with("/dev/loop") || !seen.insert(device.to_string()) {
                continue;
            }
            let mount = mount.replace("\\040", " ");
            let Ok(c) = std::ffi::CString::new(mount.clone()) else { continue };
            let mut buf = [0u64; 16];
            if unsafe { statvfs(c.as_ptr(), &mut buf) } != 0 {
                continue;
            }
            // f_frsize, f_blocks, f_bavail
            let (frag, blocks, avail) = (buf[1], buf[2], buf[4]);
            let removable = read(&format!("/sys/class/block/{}/removable", device.trim_start_matches("/dev/"))).trim() == "1";
            out.push((device.to_string(), mount, if removable { "removable" } else { "fixed" }, fs.to_string(), blocks * frag, avail * frag));
        }
        out
    }

    pub fn links() -> Vec<Link> {
        read("/proc/net/dev")
            .lines()
            .skip(2)
            .filter_map(|l| {
                let (name, rest) = l.split_once(':')?;
                let name = name.trim().to_string();
                if name == "lo" {
                    return None;
                }
                let v: Vec<u64> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                let speed = read(&format!("/sys/class/net/{}/speed", name)).trim().parse::<i64>().map(|m| m * 1_000_000).unwrap_or(-1);
                Some(Link { name, description: String::new(), received: *v.first()?, sent: *v.get(8)?, speed })
            })
            .collect()
    }

    pub fn processes() -> Vec<Proc> {
        let ticks = unsafe { sysconf(2) }.max(1) as u64; // _SC_CLK_TCK
        let page = unsafe { sysconf(30) }.max(1) as u64; // _SC_PAGESIZE
        let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
        let mut out = Vec::new();
        for entry in dir.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else { continue };
            let stat = read(&format!("/proc/{}/stat", pid));
            let (Some(open), Some(close)) = (stat.find('('), stat.rfind(')')) else { continue };
            let name = stat[open + 1..close].to_string();
            // Fields after the name, starting at field 3 (state).
            let f: Vec<&str> = stat[close + 1..].split_whitespace().collect();
            let n = |i: usize| f.get(i).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let cpu = (n(11) + n(12)) * 10_000_000 / ticks;
            out.push(Proc { pid, parent: n(1) as u32, name, threads: n(17) as u32, memory: n(21) * page, cpu_time: Some(cpu) });
        }
        out
    }

    /// AMD cards through the amdgpu driver's files.
    pub fn amd_gpus() -> Vec<super::Gpu> {
        let mut out = Vec::new();
        let Ok(dir) = std::fs::read_dir("/sys/class/drm") else { return out };
        let mut cards: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.file_name().map_or(false, |n| { let n = n.to_string_lossy(); n.starts_with("card") && !n.contains('-') })).collect();
        cards.sort();
        for card in cards {
            let dev = card.join("device");
            let at = |f: &str| read(&dev.join(f).to_string_lossy()).trim().to_string();
            if at("vendor") != "0x1002" {
                continue;
            }
            let int = |f: &str| at(f).parse::<i64>().ok();
            let mon = std::fs::read_dir(dev.join("hwmon")).ok().and_then(|mut d| d.next()).and_then(|e| e.ok()).map(|e| e.path());
            let mon_int = |f: &str| mon.as_ref().and_then(|m| read(&m.join(f).to_string_lossy()).trim().parse::<i64>().ok());
            out.push(super::Gpu {
                name: format!("AMD GPU ({})", card.file_name().unwrap().to_string_lossy()),
                temperature: mon_int("temp1_input").map_or(-1, |m| m / 1000),
                usage: int("gpu_busy_percent").unwrap_or(-1),
                memory_used: int("mem_info_vram_used").unwrap_or(-1),
                memory_total: int("mem_info_vram_total").unwrap_or(-1),
                power: mon_int("power1_average").map_or(-1, |u| u / 1_000_000),
                fan: mon_int("pwm1").map_or(-1, |p| p * 100 / 255),
            });
        }
        out
    }

    pub fn temperatures() -> Vec<(String, f64)> {
        let mut out = Vec::new();
        let Ok(dir) = std::fs::read_dir("/sys/class/hwmon") else { return out };
        let mut mons: Vec<_> = dir.flatten().map(|e| e.path()).collect();
        mons.sort();
        for mon in mons {
            let chip = read(&mon.join("name").to_string_lossy()).trim().to_string();
            for i in 1..=32 {
                let Ok(milli) = read(&mon.join(format!("temp{}_input", i)).to_string_lossy()).trim().parse::<f64>() else { continue };
                let label = read(&mon.join(format!("temp{}_label", i)).to_string_lossy()).trim().to_string();
                let label = if label.is_empty() { format!("{} {}", chip, i) } else { format!("{} {}", chip, label) };
                out.push((label, milli / 1000.0));
            }
        }
        out
    }
}

// ---------------------------------------------------------------- other systems

#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    use super::{Link, Proc};

    pub fn cpu_name() -> String {
        String::new()
    }
    pub fn cpu_mhz() -> i64 {
        -1
    }
    pub fn cpu_times() -> Option<Vec<(u64, u64)>> {
        None
    }
    pub fn memory() -> (u64, u64, u64, u64) {
        (0, 0, 0, 0)
    }
    pub fn uptime() -> u64 {
        0
    }
    pub fn disks() -> Vec<(String, String, &'static str, String, u64, u64)> {
        Vec::new()
    }
    pub fn links() -> Vec<Link> {
        Vec::new()
    }
    pub fn processes() -> Vec<Proc> {
        Vec::new()
    }
    pub fn temperatures() -> Vec<(String, f64)> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get<'a>(r: &'a SVal, key: &str) -> &'a SVal {
        let SVal::Map(m) = r else { panic!("not a record") };
        &m.iter().find(|(k, _)| matches!(k, SVal::Str(s) if s == key)).unwrap().1
    }

    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn readings_have_sane_values() {
        let SVal::Float(cpu) = call("cpuUsage").unwrap() else { panic!() };
        assert!((0.0..=100.0).contains(&cpu));
        let SVal::List(cores) = call("coreUsage").unwrap() else { panic!() };
        assert_eq!(cores.len(), std::thread::available_parallelism().unwrap().get());
        let mem = call("memory").unwrap();
        let (SVal::Int(total), SVal::Int(used)) = (get(&mem, "total"), get(&mem, "used")) else { panic!() };
        assert!(*total > 0 && used <= total);
        let SVal::List(disks) = call("disks").unwrap() else { panic!() };
        assert!(!disks.is_empty());
        let SVal::List(procs) = call("processes").unwrap() else { panic!() };
        let me = std::process::id() as i64;
        let mine = procs.iter().find(|p| matches!(get(p, "pid"), SVal::Int(n) if *n == me)).expect("this process is listed");
        assert!(matches!(get(mine, "memory"), SVal::Int(n) if *n > 0));
        let SVal::Int(up) = call("uptime").unwrap() else { panic!() };
        assert!(up > 0);
        assert!(call("nothing").is_none());
    }
}
