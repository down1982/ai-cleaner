//! Platform integrations. Never execute an application to obtain its icon.
#[cfg(windows)]
mod imp {
    use base64::Engine;
    use std::{collections::HashMap, mem::size_of, os::windows::fs::MetadataExt, path::Path};
    use windows::{
        core::{w, Result as WinResult, HSTRING},
        Win32::{
            Foundation::{HWND, SIZE},
            Graphics::Gdi::{
                CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP,
                BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
            },
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            },
            UI::{
                Shell::{
                    FileOpenDialog, IFileOpenDialog, IShellItemImageFactory,
                    SHCreateItemFromParsingName, FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM,
                    FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH, SIIGBF_ICONONLY,
                },
                WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK},
            },
        },
    };

    struct Apartment;
    impl Apartment {
        fn start() -> WinResult<Self> {
            unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            }
            Ok(Self)
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }

    pub fn startup_error(details: &str) {
        let message = format!("AI Cleaner 无法启动。\n\n{details}");
        unsafe {
            let _ = MessageBoxW(
                None,
                &HSTRING::from(message),
                w!("AI Cleaner"),
                MB_OK | MB_ICONERROR,
            );
        }
    }

    pub fn check_runtime() -> Result<(), &'static str> {
        // Use the same loader as the webview, before Tauri creates a blank window
        // or displays its English-only error dialog on release builds.
        if tauri::webview_version().is_ok_and(|v| !v.trim().is_empty() && v != "0.0.0.0") {
            return Ok(());
        }
        if std::env::var_os("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER").is_some_and(|v| !v.is_empty()) {
            return Err("指定的 Microsoft Edge WebView2 运行时不可用。\n请检查环境变量 WEBVIEW2_BROWSER_EXECUTABLE_FOLDER 指向的目录，或改用系统安装的运行时，再打开 AI Cleaner。");
        }
        Err("未检测到可用的 Microsoft Edge WebView2 运行时。\n请按便携包内《使用说明》从微软官网下载并安装 x64 运行时，再打开 AI Cleaner。离线电脑可使用独立安装程序。")
    }

    pub fn choose_directory(parent: usize, title: &'static str) -> Result<Option<String>, String> {
        std::thread::spawn(move || -> WinResult<Option<String>> {
            let _apartment = Apartment::start()?;
            unsafe {
                let dialog: IFileOpenDialog =
                    CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
                dialog.SetOptions(
                    dialog.GetOptions()?
                        | FOS_PICKFOLDERS
                        | FOS_FORCEFILESYSTEM
                        | FOS_PATHMUSTEXIST
                        | FOS_DONTADDTORECENT,
                )?;
                dialog.SetTitle(&HSTRING::from(title))?;
                if let Err(error) = dialog.Show(Some(HWND(parent as *mut _))) {
                    if error.code().0 as u32 == 0x800704C7 {
                        return Ok(None);
                    }
                    return Err(error);
                }
                let display = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = display.to_string();
                CoTaskMemFree(Some(display.0.cast()));
                Ok(path.ok())
            }
        })
        .join()
        .map_err(|_| "未能打开文件夹选择器。")?
        .map_err(|e| format!("无法选择目录。{e}"))
    }

    // Give Windows Attachment Services the true source and the final ZIP name.
    // Save may quarantine or modify the file; the caller verifies it again.
    pub fn register_download(path: &Path, url: &str) -> Result<(), String> {
        use windows::Win32::UI::Shell::{AttachmentServices, IAttachmentExecute};
        let path = path.to_owned();
        let source = url.to_string();
        std::thread::spawn(move || -> WinResult<()> {
            let _apartment = Apartment::start()?;
            unsafe {
                let service: IAttachmentExecute =
                    CoCreateInstance(&AttachmentServices, None, CLSCTX_INPROC_SERVER)?;
                service.SetLocalPath(&HSTRING::from(path.as_os_str()))?;
                service.SetSource(&HSTRING::from(source.as_str()))?;
                service.Save()
            }
        })
        .join()
        .map_err(|_| "Windows 未能核对下载文件。")?
        .map_err(|e| format!("Windows 未允许保存此下载。{e}"))
    }

    fn icon_path(spec: &str) -> Option<String> {
        if let Some(id) = spec.strip_prefix(r"shell:AppsFolder\") {
            return (id.contains('!')
                && id.len() <= 256
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-!".contains(&b)))
            .then(|| spec.to_owned());
        }
        let raw = crate::registry::expand(spec);
        let path = raw
            .rsplit_once(',')
            .filter(|(_, index)| index.trim().parse::<i32>().is_ok())
            .map_or(raw.as_str(), |(path, _)| path)
            .trim()
            .trim_matches('"');
        let file = Path::new(path);
        let bytes = path.as_bytes();
        if !file.is_absolute()
            || !bytes[0].is_ascii_alphabetic()
            || bytes.get(1) != Some(&b':')
            || path[2..].contains(':')
            || path.contains('\0')
            || !matches!(
                file.extension()?.to_str()?.to_ascii_lowercase().as_str(),
                "exe" | "ico" | "dll"
            )
        {
            return None;
        }
        let drive = [bytes[0] as u16, b':' as u16, b'\\' as u16, 0];
        if unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr()) } != 3 {
            return None;
        }
        let metadata = std::fs::symlink_metadata(file).ok()?;
        (metadata.is_file()
            && metadata.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) == 0)
            .then(|| path.to_owned())
    }

    struct Bitmap(HBITMAP);
    impl Drop for Bitmap {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0 .0));
            }
        }
    }

    fn icon(spec: &str) -> Option<String> {
        let path = icon_path(spec)?;
        let mut info = BITMAP::default();
        let (cx, cy, pixels) = unsafe {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
            let bitmap = Bitmap(
                factory
                    .GetImage(SIZE { cx: 32, cy: 32 }, SIIGBF_ICONONLY)
                    .ok()?,
            );
            if GetObjectW(
                HGDIOBJ(bitmap.0 .0),
                size_of::<BITMAP>() as i32,
                Some((&raw mut info).cast()),
            ) == 0
            {
                return None;
            }
            let (width, height) = (info.bmWidth, info.bmHeight);
            if !(1..=128).contains(&width) || !(1..=128).contains(&height) {
                return None;
            }
            let mut format = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (4 * width * height) as usize];
            let context = CreateCompatibleDC(None);
            if context.is_invalid() {
                return None;
            }
            let copied = GetDIBits(
                context,
                bitmap.0,
                0,
                height as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut format,
                DIB_RGB_COLORS,
            );
            let _ = DeleteDC(context);
            if copied != height {
                return None;
            }
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
                let alpha = u32::from(pixel[3]);
                if (1..255).contains(&alpha) {
                    for channel in &mut pixel[..3] {
                        *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
                    }
                }
            }
            if !pixels.chunks_exact(4).any(|p| p[3] != 0) {
                return None;
            }
            // Some MSIX tile graphics consist exclusively of white ink on transparency.
            // Give those icons a contrasting tile in both the white list and the details pane.
            if pixels
                .chunks_exact(4)
                .filter(|p| p[3] > 32)
                .all(|p| p[..3].iter().all(|&c| c > 218))
            {
                for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
                    let (x, y) = (i % width as usize, i / width as usize);
                    let dx = x.min(width as usize - 1 - x);
                    let dy = y.min(height as usize - 1 - y);
                    if dx + dy < 3 {
                        continue;
                    }
                    let alpha = u32::from(pixel[3]);
                    for (channel, backdrop) in pixel[..3].iter_mut().zip([39u32, 57, 77]) {
                        *channel =
                            ((u32::from(*channel) * alpha + backdrop * (255 - alpha)) / 255) as u8;
                    }
                    pixel[3] = 255;
                }
            }
            (width as u32, height as u32, pixels)
        };
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, cx, cy);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .ok()?
                .write_image_data(&pixels)
                .ok()?;
        }
        Some(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        ))
    }

    pub fn icons(batch: Vec<(String, String)>) -> HashMap<String, String> {
        if batch.is_empty() {
            return HashMap::new();
        }
        std::thread::spawn(move || {
            let Ok(_apartment) = Apartment::start() else {
                return HashMap::new();
            };
            batch
                .into_iter()
                .filter_map(|(id, path)| Some((id, icon(&path)?)))
                .collect()
        })
        .join()
        .unwrap_or_default()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn only_local_executables_icons_and_simple_application_ids_are_accepted() {
            for bad in [
                r"\\computer\files\abc.exe",
                r"D:foo.dll",
                "https://example.org/icon.ico",
                r"shell:AppsFolder\..\unsafe!App",
                r"C:\demo.exe:evil.exe",
                r"C:\file.lnk",
            ] {
                assert!(icon_path(bad).is_none());
            }
            assert!(icon_path(r"shell:AppsFolder\Example_123!App").is_some());
            let exe = crate::system::system_program("notepad.exe");
            if exe.is_file() {
                assert_eq!(
                    icon_path(&format!(r#""{}",-1"#, exe.display())),
                    exe.to_str().map(str::to_owned)
                );
            }
        }
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(not(windows))]
mod imp {
    #[cfg(target_os = "macos")]
    use base64::Engine;
    use std::collections::HashMap;
    use std::path::Path;
    use std::process::Command;

    pub fn startup_error(details: &str) {
        let message = format!("AI Cleaner 无法启动。\n\n{details}");
        eprintln!("{message}");
        #[cfg(target_os = "macos")]
        {
            let escaped = message.replace('\\', "\\\\").replace('"', "\\\"");
            let script = format!("display alert \"AI Cleaner\" message \"{escaped}\" as critical");
            let _ = Command::new("/usr/bin/osascript")
                .args(["-e", &script])
                .output();
        }
    }

    pub fn check_runtime() -> Result<(), &'static str> {
        Ok(())
    }

    pub fn choose_directory(_parent: usize, title: &'static str) -> Result<Option<String>, String> {
        #[cfg(target_os = "macos")]
        {
            let escaped = title.replace('\\', "\\\\").replace('"', "\\\"");
            let script = format!("POSIX path of (choose folder with prompt \"{escaped}\")");
            let output = crate::system::probe(
                Command::new("/usr/bin/osascript").args(["-e", &script]),
                std::time::Duration::from_secs(120),
            )?;
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
                let trimmed = raw.trim_end_matches('/');
                if trimmed.is_empty() {
                    return Ok(Some("/".to_string()));
                }
                return Ok(Some(trimmed.to_string()));
            }
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("-128") || stderr.contains("User canceled") {
                return Ok(None);
            }
            Err(format!("无法选择目录。{}", stderr.trim()))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = title;
            linux_choose_directory(title)
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn linux_choose_directory(title: &str) -> Result<Option<String>, String> {
        let attempts: [(&str, Vec<String>); 2] = [
            (
                "zenity",
                vec![
                    "--file-selection".into(),
                    "--directory".into(),
                    format!("--title={title}"),
                ],
            ),
            (
                "kdialog",
                vec![
                    "--getexistingdirectory".into(),
                    "/".into(),
                    "--title".into(),
                    title.into(),
                ],
            ),
        ];
        for (program, args) in attempts {
            match Command::new(program).args(&args).output() {
                Ok(output) => {
                    let chosen = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    if output.status.success() && !chosen.is_empty() {
                        return Ok(Some(chosen));
                    }
                    return Ok(None);
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(format!("无法选择目录。{err}")),
            }
        }
        Err("请先安装 zenity 或 kdialog 以使用目录选择器。".into())
    }

    pub fn open_directory(path: &Path) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            Command::new("/usr/bin/open")
                .arg(path)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        {
            Command::new("xdg-open")
                .arg(path)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(())
        }
    }

    #[allow(dead_code)]
    pub fn register_download(_path: &Path, _url: &str) -> Result<(), String> {
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn icon_data_url(spec: &str) -> Option<String> {
        let src = Path::new(spec);
        if !src.is_absolute() || !src.is_file() {
            return None;
        }
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let bytes = if ext == "png" {
            std::fs::read(src).ok()?
        } else if ext == "icns" {
            let tmp = std::env::temp_dir().join(format!(
                "aicleaner-icon-{}-{}.png",
                std::process::id(),
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
            ));
            let output = crate::system::probe(
                Command::new("/usr/bin/sips")
                    .args(["-s", "format", "png", "-z", "64", "64"])
                    .arg(src)
                    .arg("--out")
                    .arg(&tmp),
                std::time::Duration::from_secs(5),
            )
            .ok()?;
            let data = if output.status.success() {
                std::fs::read(&tmp).ok()
            } else {
                None
            };
            let _ = std::fs::remove_file(&tmp);
            data?
        } else {
            return None;
        };
        if bytes.is_empty() || bytes.len() > 512 * 1024 {
            return None;
        }
        Some(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    }

    pub fn icons(batch: Vec<(String, String)>) -> HashMap<String, String> {
        #[cfg(target_os = "macos")]
        {
            batch
                .into_iter()
                .filter_map(|(id, spec)| Some((id, icon_data_url(&spec)?)))
                .collect()
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = batch;
            HashMap::new()
        }
    }
}

#[cfg(not(windows))]
pub use imp::*;
