//! AviUtl Bridge Process (32-bit)
//!
//! This is a separate executable compiled for i686-pc-windows-msvc that
//! loads 32-bit AviUtl filter plugins (.auf) and communicates with the
//! main 64-bit NeoUtl process via stdin/stdout + shared memory.
//!
//! Build with: cargo build --target i686-pc-windows-msvc -p aufbridge

use std::ffi::{c_char, c_int, c_void};
use std::io::{Read, Write};
use std::ptr;

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Memory::*;
use windows::core::*;

// ---- AviUtl C ABI types ----

/// YCbCr pixel used by AviUtl internally.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct PixelYc {
    /// Y  (luminance) : 0..4096
    y: i16,
    /// Cb (blue diff)  : -2048..2047
    cb: i16,
    /// Cr (red diff)   : -2048..2047
    cr: i16,
}

/// AviUtl filter plugin DLL export table.
#[repr(C)]
struct FilterPluginDll {
    flag: c_int,
    x: c_int,
    y: c_int,
    name: *const c_char,
    track_n: c_int,
    check_n: c_int,
    track_name: *const *const c_char,
    check_name: *const *const c_char,
    track_default: *const c_int,
    check_default: *const c_int,
    func_proc: Option<
        unsafe extern "cdecl" fn(fp: *mut FilterPluginDll, fpip: *mut FilterProcInfo) -> c_int,
    >,
    func_init: Option<unsafe extern "cdecl" fn(fp: *mut FilterPluginDll) -> c_int>,
    func_exit: Option<unsafe extern "cdecl" fn(fp: *mut FilterPluginDll) -> c_int>,
    func_update: Option<unsafe extern "cdecl" fn(fp: *mut FilterPluginDll, status: c_int) -> c_int>,
    func_wnd_proc: *const c_void,
    track: *mut c_int,
    check: *mut c_int,
    ex_data_ptr: *mut c_void,
    ex_data_size: c_int,
    information: *const c_char,
    func_save_start: *const c_void,
    func_save_end: *const c_void,
    // Extended fields (AviUtl 1.00+)
    exfunc: *const c_void,
    hwnd: *mut c_void,
    dll_hinst: *mut c_void,
    ex_data_def: *const c_void,
    func_is_saveframe: *const c_void,
    track_s: *const c_int,
    track_e: *const c_int,
}

/// Frame processing info passed to func_proc.
#[repr(C)]
struct FilterProcInfo {
    flag: c_int,
    ycp_edit: *mut PixelYc,
    ycp_temp: *mut PixelYc,
    w: c_int,
    h: c_int,
    max_w: c_int,
    max_h: c_int,
    frame_n: c_int,
    org_w: c_int,
    org_h: c_int,
    audiop: *mut c_void,
    audio_n: c_int,
    audio_ch: c_int,
    _reserved: [*mut c_void; 8],
}

type GetFilterTableFn = unsafe extern "cdecl" fn() -> *mut FilterPluginDll;
type GetFilterTableListFn = unsafe extern "cdecl" fn() -> *mut *mut FilterPluginDll;

// ---- Protocol types (duplicated from neoutl-aviutl::protocol for independence) ----

const PROTOCOL_MAGIC: u32 = 0x4155_4632;

#[repr(C)]
#[derive(Clone, Copy)]
struct MessageHeader {
    magic: u32,
    total_size: u32,
    payload_size: u32,
    reserved: u32,
}

// ---- Color space conversion ----

fn rgba_to_yc(r: u8, g: u8, b: u8) -> PixelYc {
    let rf = r as f64;
    let gf = g as f64;
    let bf = b as f64;

    // BT.601 conversion scaled to AviUtl's range
    let y = (0.299 * rf + 0.587 * gf + 0.114 * bf) * 16.0;
    let cb = (-0.169 * rf - 0.331 * gf + 0.500 * bf) * 16.0;
    let cr = (0.500 * rf - 0.419 * gf - 0.081 * bf) * 16.0;

    PixelYc {
        y: y.clamp(0.0, 4096.0) as i16,
        cb: cb.clamp(-2048.0, 2047.0) as i16,
        cr: cr.clamp(-2048.0, 2047.0) as i16,
    }
}

fn yc_to_rgba(yc: &PixelYc) -> (u8, u8, u8, u8) {
    let y = yc.y as f64 / 16.0;
    let cb = yc.cb as f64 / 16.0;
    let cr = yc.cr as f64 / 16.0;

    // BT.601 inverse
    let r = y + 1.402 * cr;
    let g = y - 0.344 * cb - 0.714 * cr;
    let b = y + 1.772 * cb;

    (
        r.clamp(0.0, 255.0) as u8,
        g.clamp(0.0, 255.0) as u8,
        b.clamp(0.0, 255.0) as u8,
        255,
    )
}

// ---- Main ----

fn main() {
    let args: Vec<String> = std::env::args().collect();

    let mut pipe_name = String::new();
    let mut shmem_name = String::new();

    for arg in &args[1..] {
        if let Some(val) = arg.strip_prefix("--pipe=") {
            pipe_name = val.to_string();
        } else if let Some(val) = arg.strip_prefix("--shmem=") {
            shmem_name = val.to_string();
        }
    }

    // Open shared memory created by the host
    let shmem = unsafe { open_shared_memory(&shmem_name) };
    let shmem_ptr = match shmem {
        Ok(ptr) => ptr,
        Err(e) => {
            eprintln!("Failed to open shared memory: {e}");
            std::process::exit(1);
        }
    };

    let shmem_size = 64 * 1024 * 1024usize; // Must match host's SHARED_MEM_SIZE

    // State
    let mut plugin_table: *mut FilterPluginDll = ptr::null_mut();
    let mut _plugin_lib: Option<windows::Win32::Foundation::HMODULE> = None;
    let mut yc_buffer: Vec<PixelYc> = Vec::new();
    let mut yc_temp: Vec<PixelYc> = Vec::new();

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut stdin_lock = stdin.lock();
    let mut stdout_lock = stdout.lock();

    loop {
        // Read header
        let mut header_bytes = [0u8; 16];
        if stdin_lock.read_exact(&mut header_bytes).is_err() {
            break; // Pipe closed
        }

        let header = unsafe { *(header_bytes.as_ptr() as *const MessageHeader) };
        if header.magic != PROTOCOL_MAGIC {
            eprintln!("Invalid protocol magic");
            break;
        }

        // Read payload
        let mut payload = vec![0u8; header.payload_size as usize];
        if stdin_lock.read_exact(&mut payload).is_err() {
            break;
        }

        let cmd: serde_json::Value = match serde_json::from_slice(&payload) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("Failed to parse command: {e}");
                continue;
            }
        };

        let response = match cmd.as_str().or_else(|| cmd.get("type").and_then(|t| t.as_str())) {
            _ if cmd.get("Handshake").is_some() => {
                serde_json::json!("HandshakeOk")
            }
            _ if cmd.get("LoadPlugin").is_some() => {
                let path = cmd["LoadPlugin"]["path"].as_str().unwrap_or("");
                match unsafe { load_aviutl_plugin(path) } {
                    Ok((lib, table)) => {
                        _plugin_lib = Some(lib);
                        plugin_table = table;
                        // Run init if available
                        unsafe {
                            if let Some(func_init) = (*table).func_init {
                                func_init(table);
                            }
                        }
                        serde_json::json!("Ok")
                    }
                    Err(e) => {
                        serde_json::json!({"Error": {"code": -1, "message": e}})
                    }
                }
            }
            _ if cmd.get("GetPluginInfo").is_some() => {
                if plugin_table.is_null() {
                    serde_json::json!({"Error": {"code": -1, "message": "No plugin loaded"}})
                } else {
                    unsafe {
                        let name = if (*plugin_table).name.is_null() {
                            "Unknown".to_string()
                        } else {
                            std::ffi::CStr::from_ptr((*plugin_table).name)
                                .to_string_lossy()
                                .into_owned()
                        };
                        serde_json::json!({
                            "PluginInfo": {
                                "name": name,
                                "track_n": (*plugin_table).track_n,
                                "check_n": (*plugin_table).check_n
                            }
                        })
                    }
                }
            }
            _ if cmd.get("ProcessFrame").is_some() => {
                if plugin_table.is_null() {
                    serde_json::json!({"Error": {"code": -1, "message": "No plugin loaded"}})
                } else {
                    let pf = &cmd["ProcessFrame"];
                    let frame_no = pf["frame_no"].as_i64().unwrap_or(0) as i32;
                    let width = pf["width"].as_i64().unwrap_or(0) as i32;
                    let height = pf["height"].as_i64().unwrap_or(0) as i32;
                    let offset = pf["pixel_data_offset"].as_u64().unwrap_or(0) as usize;
                    let size = pf["pixel_data_size"].as_u64().unwrap_or(0) as usize;

                    let pixel_count = (width * height) as usize;

                    // Read RGBA from shared memory
                    let rgba_data = unsafe {
                        std::slice::from_raw_parts(shmem_ptr.add(offset), size)
                    };

                    // Convert RGBA → YCbCr
                    yc_buffer.resize(pixel_count, PixelYc::default());
                    yc_temp.resize(pixel_count, PixelYc::default());

                    for i in 0..pixel_count {
                        let si = i * 4;
                        if si + 3 < rgba_data.len() {
                            yc_buffer[i] =
                                rgba_to_yc(rgba_data[si], rgba_data[si + 1], rgba_data[si + 2]);
                        }
                    }

                    // Call the plugin's func_proc
                    unsafe {
                        let func_proc = (*plugin_table).func_proc;
                        if let Some(proc_fn) = func_proc {
                            let mut fpi = FilterProcInfo {
                                flag: 0,
                                ycp_edit: yc_buffer.as_mut_ptr(),
                                ycp_temp: yc_temp.as_mut_ptr(),
                                w: width,
                                h: height,
                                max_w: width,
                                max_h: height,
                                frame_n: frame_no,
                                org_w: width,
                                org_h: height,
                                audiop: ptr::null_mut(),
                                audio_n: 0,
                                audio_ch: 0,
                                _reserved: [ptr::null_mut(); 8],
                            };

                            proc_fn(plugin_table, &mut fpi);
                        }
                    }

                    // Convert YCbCr → RGBA and write to shared memory (at half offset)
                    let output_offset = shmem_size / 2;
                    unsafe {
                        let out_ptr = shmem_ptr.add(output_offset);
                        for i in 0..pixel_count {
                            let (r, g, b, a) = yc_to_rgba(&yc_buffer[i]);
                            let di = i * 4;
                            *out_ptr.add(di) = r;
                            *out_ptr.add(di + 1) = g;
                            *out_ptr.add(di + 2) = b;
                            *out_ptr.add(di + 3) = a;
                        }
                    }

                    serde_json::json!({
                        "FrameReady": {
                            "pixel_data_offset": output_offset as u32,
                            "pixel_data_size": (pixel_count * 4) as u32
                        }
                    })
                }
            }
            _ if cmd.get("Shutdown").is_some() || cmd.as_str() == Some("Shutdown") => {
                // Clean up plugin
                if !plugin_table.is_null() {
                    unsafe {
                        if let Some(func_exit) = (*plugin_table).func_exit {
                            func_exit(plugin_table);
                        }
                    }
                }
                // Send OK and exit
                let resp_payload = serde_json::to_vec(&serde_json::json!("Ok")).unwrap();
                let resp_header = MessageHeader {
                    magic: PROTOCOL_MAGIC,
                    total_size: 16 + resp_payload.len() as u32,
                    payload_size: resp_payload.len() as u32,
                    reserved: 0,
                };
                let _ = stdout_lock.write_all(unsafe {
                    std::slice::from_raw_parts(
                        &resp_header as *const MessageHeader as *const u8,
                        16,
                    )
                });
                let _ = stdout_lock.write_all(&resp_payload);
                let _ = stdout_lock.flush();
                break;
            }
            _ => {
                serde_json::json!({"Error": {"code": -2, "message": "Unknown command"}})
            }
        };

        // Send response
        let resp_payload = serde_json::to_vec(&response).unwrap();
        let resp_header = MessageHeader {
            magic: PROTOCOL_MAGIC,
            total_size: 16 + resp_payload.len() as u32,
            payload_size: resp_payload.len() as u32,
            reserved: 0,
        };
        let header_slice = unsafe {
            std::slice::from_raw_parts(&resp_header as *const MessageHeader as *const u8, 16)
        };
        if stdout_lock.write_all(header_slice).is_err() {
            break;
        }
        if stdout_lock.write_all(&resp_payload).is_err() {
            break;
        }
        if stdout_lock.flush().is_err() {
            break;
        }
    }
}

unsafe fn open_shared_memory(name: &str) -> Result<*mut u8, String> {
    let wide_name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();

    let handle = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(wide_name.as_ptr()))
        .map_err(|e| format!("OpenFileMapping failed: {e}"))?;

    let ptr = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    if ptr.Value.is_null() {
        let _ = CloseHandle(handle);
        return Err("MapViewOfFile returned null".into());
    }

    Ok(ptr.Value as *mut u8)
}

unsafe fn load_aviutl_plugin(
    path: &str,
) -> Result<(HMODULE, *mut FilterPluginDll), String> {
    let wide_path: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();

    let lib = LoadLibraryW(PCWSTR(wide_path.as_ptr()))
        .map_err(|e| format!("LoadLibrary failed for {path}: {e}"))?;

    // Try GetFilterTable first (single plugin)
    let proc_name_a = windows::core::PCSTR(b"GetFilterTable\0".as_ptr());
    if let Some(proc) = GetProcAddress(lib, proc_name_a) {
        let get_table: GetFilterTableFn = std::mem::transmute(proc);
        let table = get_table();
        if !table.is_null() {
            return Ok((lib, table));
        }
    }

    // Try GetFilterTableList (multiple plugins — take the first)
    let proc_name_b = windows::core::PCSTR(b"GetFilterTableList\0".as_ptr());
    if let Some(proc) = GetProcAddress(lib, proc_name_b) {
        let get_list: GetFilterTableListFn = std::mem::transmute(proc);
        let list = get_list();
        if !list.is_null() {
            let first = *list;
            if !first.is_null() {
                return Ok((lib, first));
            }
        }
    }

    let _ = FreeLibrary(lib);
    Err(format!(
        "No GetFilterTable or GetFilterTableList export found in {path}"
    ))
}
