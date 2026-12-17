

#[cfg(windows)]
fn badge_text(total: u32) -> String {
    if total == 0 {
        String::new()
    } else if total > 99 {
        "99+".to_string()
    } else {
        total.to_string()
    }
}

#[cfg(windows)]
fn badge_glyph(ch: char) -> Option<[&'static str; 5]> {
    Some(match ch {
        '0' => ["111", "101", "101", "101", "111"],
        '1' => ["010", "110", "010", "010", "111"],
        '2' => ["111", "001", "111", "100", "111"],
        '3' => ["111", "001", "111", "001", "111"],
        '4' => ["101", "101", "111", "001", "001"],
        '5' => ["111", "100", "111", "001", "111"],
        '6' => ["111", "100", "111", "101", "111"],
        '7' => ["111", "001", "010", "010", "010"],
        '8' => ["111", "101", "111", "101", "111"],
        '9' => ["111", "101", "111", "001", "111"],
        '+' => ["000", "010", "111", "010", "000"],
        _ => return None,
    })
}

#[cfg(windows)]
fn rounded_rect_coverage(
    pixel_x: f64,
    pixel_y: f64,
    box_x: f64,
    box_y: f64,
    box_width: f64,
    box_height: f64,
    radius: f64,
    scale: f64,
) -> f64 {
    let center_x = pixel_x.clamp(box_x + radius, box_x + box_width - radius);
    let center_y = pixel_y.clamp(box_y + radius, box_y + box_height - radius);
    let distance = ((pixel_x - center_x) * (pixel_x - center_x)
        + (pixel_y - center_y) * (pixel_y - center_y))
        .sqrt();
    ((radius - distance) * scale + 0.5).clamp(0.0, 1.0)
}

#[cfg(windows)]
fn badge_pixels(size: u32, total: u32) -> Vec<u8> {
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let text = badge_text(total);
    if text.is_empty() {
        return pixels;
    }
    let scale = size as f64 / 16.0;
    let text_width = (text.len() * 3 + text.len() - 1) as f64;
    let box_width = (text_width + 4.0).max(10.0);
    let box_x = (16.0 - box_width) / 2.0;
    let box_y = 3.0;
    let box_height = 10.0;
    let radius = 5.0;
    for y in 0..size {
        for x in 0..size {
            let coverage = rounded_rect_coverage(
                (x as f64 + 0.5) / scale,
                (y as f64 + 0.5) / scale,
                box_x,
                box_y,
                box_width,
                box_height,
                radius,
                scale,
            );
            if coverage == 0.0 {
                continue;
            }
            let offset = ((y * size + x) * 4) as usize;
            pixels[offset] = (0x4d as f64 * coverage).round() as u8;
            pixels[offset + 1] = (0x48 as f64 * coverage).round() as u8;
            pixels[offset + 2] = (0xe5 as f64 * coverage).round() as u8;
            pixels[offset + 3] = (255.0 * coverage).round() as u8;
        }
    }
    let text_x = ((16.0 - text_width) / 2.0).floor() as i64;
    let text_y: i64 = 5;
    for (char_index, ch) in text.chars().enumerate() {
        let Some(glyph) = badge_glyph(ch) else {
            continue;
        };
        for glyph_y in 0..5i64 {
            for glyph_x in 0..3i64 {
                if glyph[glyph_y as usize].as_bytes()[glyph_x as usize] != b'1' {
                    continue;
                }
                let start_x =
                    (text_x + char_index as i64 * 4 + glyph_x) as f64 * scale;
                let start_y = (text_y + glyph_y) as f64 * scale;
                let mut py = start_y;
                while py < start_y + scale {
                    let mut px = start_x;
                    while px < start_x + scale {
                        let pxu = px as usize;
                        let pyu = py as usize;
                        if pxu < size as usize && pyu < size as usize {
                            let offset = (pyu * size as usize + pxu) * 4;
                            pixels[offset] = 255;
                            pixels[offset + 1] = 255;
                            pixels[offset + 2] = 255;
                            pixels[offset + 3] = 255;
                        }
                        px += 1.0;
                    }
                    py += 1.0;
                }
            }
        }
    }
    pixels
}

#[cfg(windows)]
fn create_badge_icon(total: u32) -> Option<hk_ffi::Hwnd> {
    unsafe {
        let size: i32 = 32;
        let pixels = badge_pixels(32, total);
        let screen = taskbar_ffi::GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return None;
        }
        let dc = taskbar_ffi::CreateCompatibleDC(screen);
        taskbar_ffi::ReleaseDC(std::ptr::null_mut(), screen);
        if dc.is_null() {
            return None;
        }
        let mut make_section = |src: Option<&[u8]>| -> hk_ffi::Hwnd {
            let info = taskbar_ffi::BitmapInfo {
                header: taskbar_ffi::BitmapInfoHeader {
                    size: std::mem::size_of::<taskbar_ffi::BitmapInfoHeader>() as u32,
                    width: size,
                    height: -size,
                    planes: 1,
                    bit_count: 32,
                    compression: 0,
                    size_image: 0,
                    x_pels_per_meter: 0,
                    y_pels_per_meter: 0,
                    clr_used: 0,
                    clr_important: 0,
                },
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = taskbar_ffi::CreateDIBSection(
                dc,
                &info,
                0,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if !bmp.is_null() && !bits.is_null() {
                if let Some(bytes) = src {
                    std::ptr::copy_nonoverlapping(
                        bytes.as_ptr(),
                        bits as *mut u8,
                        bytes.len(),
                    );
                }
            }
            bmp
        };
        let color = make_section(Some(&pixels));
        let mask = make_section(None);
        if color.is_null() || mask.is_null() {
            if !color.is_null() {
                taskbar_ffi::DeleteObject(color);
            }
            if !mask.is_null() {
                taskbar_ffi::DeleteObject(mask);
            }
            taskbar_ffi::DeleteDC(dc);
            return None;
        }
        let info = taskbar_ffi::IconInfo {
            icon: 1,
            hotspot_x: 0,
            hotspot_y: 0,
            mask,
            color,
        };
        let icon = taskbar_ffi::CreateIconIndirect(&info);
        taskbar_ffi::DeleteObject(color);
        taskbar_ffi::DeleteObject(mask);
        taskbar_ffi::DeleteDC(dc);
        if icon.is_null() {
            None
        } else {
            Some(icon)
        }
    }
}

#[cfg(windows)]
fn badge_for_total(total: u32) -> Option<hk_ffi::Hwnd> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, Option<usize>>>,
    > = std::sync::OnceLock::new();
    static WARNED: AtomicBool = AtomicBool::new(false);
    let cache_cell = CACHE.get_or_init(|| {
        std::sync::Mutex::new(std::collections::HashMap::new())
    });
    let key = badge_text(total);
    let mut cache = tray_lock(cache_cell);
    if let Some(cached) = cache.get(&key) {
        return cached.map(|value| value as hk_ffi::Hwnd);
    }
    let icon = create_badge_icon(total);
    cache.insert(key, icon.map(|value| value as usize));
    drop(cache);
    if icon.is_none() && !WARNED.swap(true, Ordering::Relaxed) {
        eprintln!("[taskbar] badge image creation failed, overlay icon disabled");
    }
    icon
}

#[cfg(windows)]
fn taskbar_set_overlay(hwnd: hk_ffi::Hwnd, total: u32, description: &str) -> bool {
    unsafe {
        let init_hr = taskbar_ffi::CoInitializeEx(std::ptr::null_mut(), 2);
        let owned = init_hr == 0 || init_hr == 1;
        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let create_hr = taskbar_ffi::CoCreateInstance(
            &taskbar_ffi::CLSID_TASKBARLIST,
            std::ptr::null_mut(),
            1,
            &taskbar_ffi::IID_ITASKBARLIST3,
            &mut ptr,
        );
        if create_hr < 0 || ptr.is_null() {
            if owned {
                taskbar_ffi::CoUninitialize();
            }
            return false;
        }
        let vtbl = &*(*(ptr as *const *const taskbar_ffi::TaskbarList3Vtbl));
        let mut ok = (vtbl.hr_init)(ptr) >= 0;
        if ok {
            let wide: Vec<u16> = description
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let (icon, desc_ptr) = if total > 0 {
                match badge_for_total(total) {
                    Some(icon) => (icon, wide.as_ptr()),
                    None => (std::ptr::null_mut(), std::ptr::null()),
                }
            } else {
                (std::ptr::null_mut(), std::ptr::null())
            };
            ok = (vtbl.set_overlay_icon)(ptr, hwnd, icon, desc_ptr) >= 0;
        }
        (vtbl.release)(ptr);
        if owned {
            taskbar_ffi::CoUninitialize();
        }
        ok
    }
}

#[cfg(windows)]
fn taskbar_flash(hwnd: hk_ffi::Hwnd, on: bool) {
    unsafe {
        let info = taskbar_ffi::FlashWInfo {
            cb_size: std::mem::size_of::<taskbar_ffi::FlashWInfo>() as u32,
            hwnd,
            flags: if on { 12 } else { 0 },
            count: if on { 3 } else { 0 },
            timeout: 0,
        };
        taskbar_ffi::FlashWindowEx(&info);
    }
}

#[cfg(windows)]
#[derive(Default)]
struct TaskbarAttentionState {
    hwnd: usize,
    last_total: Option<u32>,
    sig_text: String,
    sig_desc: String,
    sig_ok: bool,
    last_attempt: Option<std::time::Instant>,
    flashing: bool,
}

#[cfg(windows)]
fn taskbar_attention_cell() -> &'static std::sync::Mutex<TaskbarAttentionState> {
    static CELL: OnceLock<std::sync::Mutex<TaskbarAttentionState>> = OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(TaskbarAttentionState::default()))
}
