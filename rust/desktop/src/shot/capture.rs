

struct ShotFrameState {
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    scale: f32,
    png_path: PathBuf,
    preview_path: PathBuf,
}

#[derive(Clone, Debug)]
struct ShotWindowCandidate {
    id: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

fn shot_candidates_for_frame(
    windows: &[(usize, i32, i32, i32, i32)],
    origin: (i32, i32),
    frame_w: u32,
    frame_h: u32,
    scale: f32,
) -> Vec<ShotWindowCandidate> {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let mut out = Vec::new();
    for (id, wx, wy, ww, wh) in windows.iter().take(2000) {
        let x = (*wx).max(origin.0);
        let y = (*wy).max(origin.1);
        let right = (*wx + ww).min(origin.0 + frame_w as i32);
        let bottom = (*wy + wh).min(origin.1 + frame_h as i32);
        if right - x < 8 || bottom - y < 8 {
            continue;
        }
        let pw = (right - x) as f32 / scale;
        let ph = (bottom - y) as f32 / scale;
        if pw < 8.0 || ph < 8.0 {
            continue;
        }
        out.push(ShotWindowCandidate {
            id: id.to_string(),
            x: (x - origin.0) as f32 / scale,
            y: (y - origin.1) as f32 / scale,
            width: pw,
            height: ph,
        });
    }
    out
}

fn shot_candidate_at_point(
    candidates: &[ShotWindowCandidate],
    point: (f32, f32),
) -> Option<ShotWindowCandidate> {
    candidates
        .iter()
        .find(|c| {
            point.0 >= c.x && point.1 >= c.y && point.0 <= c.x + c.width && point.1 <= c.y + c.height
        })
        .cloned()
}

fn shot_source_rect_pt(rect: (f32, f32, f32, f32), scale: f32) -> (f32, f32, f32, f32) {
    (
        (rect.0 * scale).round(),
        (rect.1 * scale).round(),
        (rect.2 * scale).round().max(1.0),
        (rect.3 * scale).round().max(1.0),
    )
}

#[cfg(windows)]
fn shot_list_top_windows() -> Vec<(usize, i32, i32, i32, i32)> {
    let mut out: Vec<(usize, i32, i32, i32, i32)> = Vec::new();
    unsafe {
        hk_ffi::EnumWindows(
            Some(hk_ffi::shot_enum_cb),
            &mut out as *mut Vec<(usize, i32, i32, i32, i32)> as isize,
        );
    }
    out
}

#[cfg(not(windows))]
fn shot_list_top_windows() -> Vec<(usize, i32, i32, i32, i32)> {
    Vec::new()
}

fn capture_screenshot_raw_region(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<(u32, u32, Vec<u8>), String> {
    if w < 1 || h < 1 {
        return Err("截图区域尺寸无效".to_string());
    }
    let _ = std::fs::create_dir_all(kimi_home().join("screens"));
    let dest_path = kimi_home()
        .join("screens")
        .join(format!("shotraw-{}-{}.bin", std::process::id(), random_hex16()));
    let script_path = kimi_home().join(format!(
        "shotraw-{}-{}.ps1",
        std::process::id(),
        random_hex16()
    ));
    let body = "$ErrorActionPreference = 'Stop'\nAdd-Type -AssemblyName System.Windows.Forms\nAdd-Type -AssemblyName System.Drawing\n$vs = [System.Windows.Forms.SystemInformation]::VirtualScreen\n$bmp = New-Object System.Drawing.Bitmap($vs.Width, $vs.Height)\n$g = [System.Drawing.Graphics]::FromImage($bmp)\n$g.CopyFromScreen($vs.Left, $vs.Top, 0, 0, $bmp.Size)\n$g.Dispose()\n$rx = [int]$args[1]; $ry = [int]$args[2]; $rw = [int]$args[3]; $rh = [int]$args[4]\n$crop = New-Object System.Drawing.Bitmap($rw, $rh)\n$g2 = [System.Drawing.Graphics]::FromImage($crop)\n$g2.DrawImage($bmp, (New-Object System.Drawing.Rectangle(0, 0, $rw, $rh)), (New-Object System.Drawing.Rectangle($rx, $ry, $rw, $rh)), [System.Drawing.GraphicsUnit]::Pixel)\n$g2.Dispose()\n$bmp.Dispose()\n$rect = New-Object System.Drawing.Rectangle(0, 0, $rw, $rh)\n$data = $crop.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)\ntry {\n  $stride = $data.Stride\n  $abs = [Math]::Abs($stride)\n  $raw = New-Object byte[] ($abs * $rh)\n  [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $raw, 0, $raw.Length)\n  $norm = New-Object byte[] ($rw * 4 * $rh)\n  for ($yy = 0; $yy -lt $rh; $yy++) {\n    $srcY = if ($stride -ge 0) { $rh - 1 - $yy } else { $yy }\n    [Array]::Copy($raw, $srcY * $abs, $norm, $yy * $rw * 4, $rw * 4)\n  }\n} finally {\n  $crop.UnlockBits($data)\n}\n[IO.File]::WriteAllBytes($args[0], $norm)\n$crop.Dispose()\n";
    std::fs::write(&script_path, body)
        .map_err(|e| format!("写入截图脚本失败: {e}"))?;
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &script_path.to_string_lossy(),
        &dest_path.to_string_lossy(),
        &x.to_string(),
        &y.to_string(),
        &w.to_string(),
        &h.to_string(),
    ]);
    let result = run_command_capped(cmd, Duration::from_secs(30), 1024 * 1024);
    let _ = std::fs::remove_file(&script_path);
    let (success, _, stderr) =
        result.map_err(|e| format!("启动截图失败: {e}"))?;
    if !success {
        let _ = std::fs::remove_file(&dest_path);
        return Err(format!("截图失败: {}", stderr.trim()));
    }
    let mut bytes =
        std::fs::read(&dest_path).map_err(|e| format!("读取截图帧失败: {e}"))?;
    let _ = std::fs::remove_file(&dest_path);
    let expected = w as usize * h as usize * 4;
    if bytes.len() != expected {
        return Err("截图帧尺寸不匹配".to_string());
    }
    for px in bytes.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Ok((w as u32, h as u32, bytes))
}

fn capture_screenshot_region(x: i32, y: i32, w: i32, h: i32) -> Result<PathBuf, String> {
    if w < 1 || h < 1 {
        return Err("截图区域尺寸无效".to_string());
    }
    let _ = std::fs::create_dir_all(kimi_home().join("screens"));
    let dest_path = kimi_home()
        .join("screens")
        .join(format!("screen-{}-{}.png", std::process::id(), random_hex16()));
    let body = "Add-Type -AssemblyName System.Windows.Forms\nAdd-Type -AssemblyName System.Drawing\n$bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen\n$bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)\n$g = [System.Drawing.Graphics]::FromImage($bmp)\n$g.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bmp.Size)\n$g.Dispose()\n$rx = [int]$args[1]; $ry = [int]$args[2]; $rw = [int]$args[3]; $rh = [int]$args[4]\n$src = New-Object System.Drawing.Rectangle($rx, $ry, $rw, $rh)\n$crop = New-Object System.Drawing.Bitmap($rw, $rh)\n$g2 = [System.Drawing.Graphics]::FromImage($crop)\n$g2.DrawImage($bmp, (New-Object System.Drawing.Rectangle(0, 0, $rw, $rh)), $src, [System.Drawing.GraphicsUnit]::Pixel)\n$g2.Dispose()\n$crop.Save($args[0], [System.Drawing.Imaging.ImageFormat]::Png)\n$crop.Dispose()\n$bmp.Dispose()\n";
    let body = format!("$ErrorActionPreference = 'Stop'\n{body}");
    run_screenshot_capture(
        &body,
        &dest_path,
        &[
            x.to_string(),
            y.to_string(),
            w.to_string(),
            h.to_string(),
        ],
    )
}

fn capture_screenshot_full() -> Result<PathBuf, String> {
    let _ = std::fs::create_dir_all(kimi_home().join("screens"));
    let dest_path = kimi_home()
        .join("screens")
        .join(format!("screen-{}-{}.png", std::process::id(), random_hex16()));
    let body = "$ErrorActionPreference = 'Stop'\nAdd-Type -AssemblyName System.Windows.Forms\nAdd-Type -AssemblyName System.Drawing\n$bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen\n$bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)\n$g = [System.Drawing.Graphics]::FromImage($bmp)\n$g.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bmp.Size)\n$g.Dispose()\n$bmp.Save($args[0], [System.Drawing.Imaging.ImageFormat]::Png)\n$bmp.Dispose()\n";
    run_screenshot_capture(body, &dest_path, &[])
}

fn run_screenshot_capture(body: &str, dest_path: &Path, args: &[String]) -> Result<PathBuf, String> {
    let script_path = kimi_home().join(format!(
        "screenshot-{}-{}.ps1",
        std::process::id(),
        random_hex16()
    ));
    std::fs::write(&script_path, body).map_err(|e| tr_fmt_named(initial_locale(), "写入截图脚本失败: {e}", &[("e", (e).to_string())]))?;
    let started_at = SystemTime::now();
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &script_path.to_string_lossy(),
        &dest_path.to_string_lossy(),
    ]);
    cmd.args(args);
    let result = run_command_capped(cmd, Duration::from_secs(30), 1024 * 1024);
    let _ = std::fs::remove_file(&script_path);
    let (success, _, stderr) = result.map_err(|e| tr_fmt_named(initial_locale(), "启动截图失败: {e}", &[("e", (e).to_string())]))?;
    if !success {
        return Err(tr_fmt(initial_locale(), "截图失败: {}", &[(stderr.trim()).to_string()]));
    }
    let meta = std::fs::metadata(dest_path).map_err(|e| {
        tr_fmt_named(initial_locale(), "截图未生成（{}）: {e}", &[("e", (e).to_string()), ("", (dest_path.display()).to_string())])
    })?;
    let fresh_since = started_at - Duration::from_secs(2);
    match meta.modified() {
        Ok(modified) if modified >= fresh_since => {}
        _ => return Err("截图文件不是本次生成的，已拒绝上传".to_string()),
    }
    let mut header = [0u8; 8];
    {
        use std::io::Read as _;
        let mut f = std::fs::File::open(dest_path)
            .map_err(|e| tr_fmt_named(initial_locale(), "打开截图失败: {e}", &[("e", (e).to_string())]))?;
        f.read_exact(&mut header)
            .map_err(|e| tr_fmt_named(initial_locale(), "读取截图头失败: {e}", &[("e", (e).to_string())]))?;
    }
    if header != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        return Err("截图文件不是有效的 PNG，已拒绝上传".to_string());
    }
    Ok(dest_path.to_path_buf())
}
struct ShotFrameState {
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    scale: f32,
    png_path: PathBuf,
    preview_path: PathBuf,
}

#[derive(Clone, Debug)]
struct ShotWindowCandidate {
    id: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

fn shot_candidates_for_frame(
    windows: &[(usize, i32, i32, i32, i32)],
    origin: (i32, i32),
    frame_w: u32,
    frame_h: u32,
    scale: f32,
) -> Vec<ShotWindowCandidate> {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let mut out = Vec::new();
    for (id, wx, wy, ww, wh) in windows.iter().take(2000) {
        let x = (*wx).max(origin.0);
        let y = (*wy).max(origin.1);
        let right = (*wx + ww).min(origin.0 + frame_w as i32);
        let bottom = (*wy + wh).min(origin.1 + frame_h as i32);
        if right - x < 8 || bottom - y < 8 {
            continue;
        }
        let pw = (right - x) as f32 / scale;
        let ph = (bottom - y) as f32 / scale;
        if pw < 8.0 || ph < 8.0 {
            continue;
        }
        out.push(ShotWindowCandidate {
            id: id.to_string(),
            x: (x - origin.0) as f32 / scale,
            y: (y - origin.1) as f32 / scale,
            width: pw,
            height: ph,
        });
    }
    out
}

fn shot_candidate_at_point(
    candidates: &[ShotWindowCandidate],
    point: (f32, f32),
) -> Option<ShotWindowCandidate> {
    candidates
        .iter()
        .find(|c| {
            point.0 >= c.x && point.1 >= c.y && point.0 <= c.x + c.width && point.1 <= c.y + c.height
        })
        .cloned()
}

fn shot_source_rect_pt(rect: (f32, f32, f32, f32), scale: f32) -> (f32, f32, f32, f32) {
    (
        (rect.0 * scale).round(),
        (rect.1 * scale).round(),
        (rect.2 * scale).round().max(1.0),
        (rect.3 * scale).round().max(1.0),
    )
}

#[cfg(windows)]
fn shot_list_top_windows() -> Vec<(usize, i32, i32, i32, i32)> {
    let mut out: Vec<(usize, i32, i32, i32, i32)> = Vec::new();
    unsafe {
        hk_ffi::EnumWindows(
            Some(hk_ffi::shot_enum_cb),
            &mut out as *mut Vec<(usize, i32, i32, i32, i32)> as isize,
        );
    }
    out
}

#[cfg(not(windows))]
fn shot_list_top_windows() -> Vec<(usize, i32, i32, i32, i32)> {
    Vec::new()
}

fn capture_screenshot_raw_region(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<(u32, u32, Vec<u8>), String> {
    if w < 1 || h < 1 {
        return Err("截图区域尺寸无效".to_string());
    }
    let _ = std::fs::create_dir_all(kimi_home().join("screens"));
    let dest_path = kimi_home()
        .join("screens")
        .join(format!("shotraw-{}-{}.bin", std::process::id(), random_hex16()));
    let script_path = kimi_home().join(format!(
        "shotraw-{}-{}.ps1",
        std::process::id(),
        random_hex16()
    ));
    let body = "$ErrorActionPreference = 'Stop'\nAdd-Type -AssemblyName System.Windows.Forms\nAdd-Type -AssemblyName System.Drawing\n$vs = [System.Windows.Forms.SystemInformation]::VirtualScreen\n$bmp = New-Object System.Drawing.Bitmap($vs.Width, $vs.Height)\n$g = [System.Drawing.Graphics]::FromImage($bmp)\n$g.CopyFromScreen($vs.Left, $vs.Top, 0, 0, $bmp.Size)\n$g.Dispose()\n$rx = [int]$args[1]; $ry = [int]$args[2]; $rw = [int]$args[3]; $rh = [int]$args[4]\n$crop = New-Object System.Drawing.Bitmap($rw, $rh)\n$g2 = [System.Drawing.Graphics]::FromImage($crop)\n$g2.DrawImage($bmp, (New-Object System.Drawing.Rectangle(0, 0, $rw, $rh)), (New-Object System.Drawing.Rectangle($rx, $ry, $rw, $rh)), [System.Drawing.GraphicsUnit]::Pixel)\n$g2.Dispose()\n$bmp.Dispose()\n$rect = New-Object System.Drawing.Rectangle(0, 0, $rw, $rh)\n$data = $crop.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)\ntry {\n  $stride = $data.Stride\n  $abs = [Math]::Abs($stride)\n  $raw = New-Object byte[] ($abs * $rh)\n  [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $raw, 0, $raw.Length)\n  $norm = New-Object byte[] ($rw * 4 * $rh)\n  for ($yy = 0; $yy -lt $rh; $yy++) {\n    $srcY = if ($stride -ge 0) { $rh - 1 - $yy } else { $yy }\n    [Array]::Copy($raw, $srcY * $abs, $norm, $yy * $rw * 4, $rw * 4)\n  }\n} finally {\n  $crop.UnlockBits($data)\n}\n[IO.File]::WriteAllBytes($args[0], $norm)\n$crop.Dispose()\n";
    std::fs::write(&script_path, body)
        .map_err(|e| format!("写入截图脚本失败: {e}"))?;
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &script_path.to_string_lossy(),
        &dest_path.to_string_lossy(),
        &x.to_string(),
        &y.to_string(),
        &w.to_string(),
        &h.to_string(),
    ]);
    let result = run_command_capped(cmd, Duration::from_secs(30), 1024 * 1024);
    let _ = std::fs::remove_file(&script_path);
    let (success, _, stderr) =
        result.map_err(|e| format!("启动截图失败: {e}"))?;
    if !success {
        let _ = std::fs::remove_file(&dest_path);
        return Err(format!("截图失败: {}", stderr.trim()));
    }
    let mut bytes =
        std::fs::read(&dest_path).map_err(|e| format!("读取截图帧失败: {e}"))?;
    let _ = std::fs::remove_file(&dest_path);
    let expected = w as usize * h as usize * 4;
    if bytes.len() != expected {
        return Err("截图帧尺寸不匹配".to_string());
    }
    for px in bytes.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Ok((w as u32, h as u32, bytes))
}

fn capture_screenshot_region(x: i32, y: i32, w: i32, h: i32) -> Result<PathBuf, String> {
    if w < 1 || h < 1 {
        return Err("截图区域尺寸无效".to_string());
    }
    let _ = std::fs::create_dir_all(kimi_home().join("screens"));
    let dest_path = kimi_home()
        .join("screens")
        .join(format!("screen-{}-{}.png", std::process::id(), random_hex16()));
    let body = "Add-Type -AssemblyName System.Windows.Forms\nAdd-Type -AssemblyName System.Drawing\n$bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen\n$bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)\n$g = [System.Drawing.Graphics]::FromImage($bmp)\n$g.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bmp.Size)\n$g.Dispose()\n$rx = [int]$args[1]; $ry = [int]$args[2]; $rw = [int]$args[3]; $rh = [int]$args[4]\n$src = New-Object System.Drawing.Rectangle($rx, $ry, $rw, $rh)\n$crop = New-Object System.Drawing.Bitmap($rw, $rh)\n$g2 = [System.Drawing.Graphics]::FromImage($crop)\n$g2.DrawImage($bmp, (New-Object System.Drawing.Rectangle(0, 0, $rw, $rh)), $src, [System.Drawing.GraphicsUnit]::Pixel)\n$g2.Dispose()\n$crop.Save($args[0], [System.Drawing.Imaging.ImageFormat]::Png)\n$crop.Dispose()\n$bmp.Dispose()\n";
    let body = format!("$ErrorActionPreference = 'Stop'\n{body}");
    run_screenshot_capture(
        &body,
        &dest_path,
        &[
            x.to_string(),
            y.to_string(),
            w.to_string(),
            h.to_string(),
        ],
    )
}

fn capture_screenshot_full() -> Result<PathBuf, String> {
    let _ = std::fs::create_dir_all(kimi_home().join("screens"));
    let dest_path = kimi_home()
        .join("screens")
        .join(format!("screen-{}-{}.png", std::process::id(), random_hex16()));
    let body = "$ErrorActionPreference = 'Stop'\nAdd-Type -AssemblyName System.Windows.Forms\nAdd-Type -AssemblyName System.Drawing\n$bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen\n$bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)\n$g = [System.Drawing.Graphics]::FromImage($bmp)\n$g.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bmp.Size)\n$g.Dispose()\n$bmp.Save($args[0], [System.Drawing.Imaging.ImageFormat]::Png)\n$bmp.Dispose()\n";
    run_screenshot_capture(body, &dest_path, &[])
}

fn run_screenshot_capture(body: &str, dest_path: &Path, args: &[String]) -> Result<PathBuf, String> {
    let script_path = kimi_home().join(format!(
        "screenshot-{}-{}.ps1",
        std::process::id(),
        random_hex16()
    ));
    std::fs::write(&script_path, body).map_err(|e| tr_fmt_named(initial_locale(), "写入截图脚本失败: {e}", &[("e", (e).to_string())]))?;
    let started_at = SystemTime::now();
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &script_path.to_string_lossy(),
        &dest_path.to_string_lossy(),
    ]);
    cmd.args(args);
    let result = run_command_capped(cmd, Duration::from_secs(30), 1024 * 1024);
    let _ = std::fs::remove_file(&script_path);
    let (success, _, stderr) = result.map_err(|e| tr_fmt_named(initial_locale(), "启动截图失败: {e}", &[("e", (e).to_string())]))?;
    if !success {
        return Err(tr_fmt(initial_locale(), "截图失败: {}", &[(stderr.trim()).to_string()]));
    }
    let meta = std::fs::metadata(dest_path).map_err(|e| {
        tr_fmt_named(initial_locale(), "截图未生成（{}）: {e}", &[("e", (e).to_string()), ("", (dest_path.display()).to_string())])
    })?;
    let fresh_since = started_at - Duration::from_secs(2);
    match meta.modified() {
        Ok(modified) if modified >= fresh_since => {}
        _ => return Err("截图文件不是本次生成的，已拒绝上传".to_string()),
    }
    let mut header = [0u8; 8];
    {
        use std::io::Read as _;
        let mut f = std::fs::File::open(dest_path)
            .map_err(|e| tr_fmt_named(initial_locale(), "打开截图失败: {e}", &[("e", (e).to_string())]))?;
        f.read_exact(&mut header)
            .map_err(|e| tr_fmt_named(initial_locale(), "读取截图头失败: {e}", &[("e", (e).to_string())]))?;
    }
    if header != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        return Err("截图文件不是有效的 PNG，已拒绝上传".to_string());
    }
    Ok(dest_path.to_path_buf())
}
