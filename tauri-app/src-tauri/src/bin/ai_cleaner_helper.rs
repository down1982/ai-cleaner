#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("ai-cleaner-helper is only supported on macOS.");
}

#[cfg(target_os = "macos")]
mod mac_daemon {
    use ai_cleaner_lib::macos::helper::{
        validate_app_bundle, validate_cli_symlink, validate_launch_plist, Request, Response,
        HELPER_SOCK, HELPER_VERSION,
    };
    use std::ffi::{CStr, CString};
    use std::fs;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::AsRawFd;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;

    fn admin_gid() -> Result<libc::gid_t, String> {
        let name = CString::new("admin").unwrap();
        let grp = unsafe { libc::getgrnam(name.as_ptr()) };
        if grp.is_null() {
            return Err("无法查询 macOS admin 用户组。".into());
        }
        Ok(unsafe { (*grp).gr_gid })
    }

    fn peer_is_authorized_admin(stream: &UnixStream, expected_admin_gid: libc::gid_t) -> bool {
        let mut euid: libc::uid_t = u32::MAX;
        let mut egid: libc::gid_t = u32::MAX;
        if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut euid, &mut egid) } != 0 {
            return false;
        }
        if euid == 0 || egid == expected_admin_gid {
            return true;
        }
        let pw = unsafe { libc::getpwuid(euid) };
        if pw.is_null() {
            return false;
        }
        let pw_gid = unsafe { (*pw).pw_gid };
        if pw_gid == expected_admin_gid {
            return true;
        }
        let pw_name_ptr = unsafe { (*pw).pw_name };
        if pw_name_ptr.is_null() {
            return false;
        }
        let username = unsafe { CStr::from_ptr(pw_name_ptr) }.to_bytes();
        let grp_name = CString::new("admin").unwrap();
        let grp = unsafe { libc::getgrnam(grp_name.as_ptr()) };
        if grp.is_null() {
            return false;
        }
        let mut mem = unsafe { (*grp).gr_mem };
        while !mem.is_null() {
            let entry = unsafe { *mem };
            if entry.is_null() {
                break;
            }
            if unsafe { CStr::from_ptr(entry) }.to_bytes() == username {
                return true;
            }
            mem = unsafe { mem.add(1) };
        }
        false
    }

    fn handle_request(req: Request) -> Response {
        match req {
            Request::Ping => Response {
                ok: true,
                version: Some(HELPER_VERSION.into()),
                message: None,
            },
            Request::UnlinkCliSymlink {
                path,
                expected_target,
            } => {
                let link_path = Path::new(&path);
                let target_path = Path::new(&expected_target);
                if let Err(err) = validate_cli_symlink(link_path, target_path) {
                    return Response {
                        ok: false,
                        version: None,
                        message: Some(err),
                    };
                }
                let Ok(meta) = fs::symlink_metadata(link_path) else {
                    return Response {
                        ok: false,
                        version: None,
                        message: Some("目标软链不存在。".into()),
                    };
                };
                if !meta.file_type().is_symlink() {
                    return Response {
                        ok: false,
                        version: None,
                        message: Some("目标路径不是符号链接。".into()),
                    };
                }
                match fs::read_link(link_path) {
                    Ok(actual) if actual == target_path => match fs::remove_file(link_path) {
                        Ok(()) => Response {
                            ok: true,
                            version: Some(HELPER_VERSION.into()),
                            message: None,
                        },
                        Err(e) => Response {
                            ok: false,
                            version: None,
                            message: Some(format!("删除软链失败：{e}")),
                        },
                    },
                    Ok(_) => Response {
                        ok: false,
                        version: None,
                        message: Some("软链指向目标与校验值不一致。".into()),
                    },
                    Err(e) => Response {
                        ok: false,
                        version: None,
                        message: Some(format!("读取软链失败：{e}")),
                    },
                }
            }
            Request::RemoveAppBundle { app_path } => {
                let path = Path::new(&app_path);
                if let Err(err) = validate_app_bundle(path) {
                    return Response {
                        ok: false,
                        version: None,
                        message: Some(err),
                    };
                }
                let Ok(meta) = fs::symlink_metadata(path) else {
                    return Response {
                        ok: false,
                        version: None,
                        message: Some("目标应用包不存在。".into()),
                    };
                };
                if !meta.is_dir() || meta.file_type().is_symlink() {
                    return Response {
                        ok: false,
                        version: None,
                        message: Some("目标不是有效的 .app 目录。".into()),
                    };
                }
                match fs::remove_dir_all(path) {
                    Ok(()) => Response {
                        ok: true,
                        version: Some(HELPER_VERSION.into()),
                        message: None,
                    },
                    Err(e) => Response {
                        ok: false,
                        version: None,
                        message: Some(format!("移除应用包失败：{e}")),
                    },
                }
            }
            Request::RemoveLaunchPlist { path, bundle_id } => {
                let plist_path = Path::new(&path);
                if let Err(err) = validate_launch_plist(plist_path, &bundle_id) {
                    return Response {
                        ok: false,
                        version: None,
                        message: Some(err),
                    };
                }
                let Ok(meta) = fs::symlink_metadata(plist_path) else {
                    return Response {
                        ok: false,
                        version: None,
                        message: Some("目标 plist 不存在。".into()),
                    };
                };
                if !meta.is_file() || meta.file_type().is_symlink() {
                    return Response {
                        ok: false,
                        version: None,
                        message: Some("目标不是常规 plist 文件。".into()),
                    };
                }
                match fs::remove_file(plist_path) {
                    Ok(()) => Response {
                        ok: true,
                        version: Some(HELPER_VERSION.into()),
                        message: None,
                    },
                    Err(e) => Response {
                        ok: false,
                        version: None,
                        message: Some(format!("移除 plist 失败：{e}")),
                    },
                }
            }
        }
    }

    fn handle_client(stream: UnixStream, admin_gid: libc::gid_t) {
        if !peer_is_authorized_admin(&stream, admin_gid) {
            let mut s = stream;
            let resp = serde_json::to_string(&Response {
                ok: false,
                version: None,
                message: Some("拒绝未授权的调用方。".into()),
            })
            .unwrap_or_default();
            let _ = writeln!(s, "{resp}");
            return;
        }
        let mut reader = BufReader::new(stream.try_clone().unwrap_or_else(|_| return_panic()));
        let mut line = String::new();
        if reader
            .by_ref()
            .take(16 * 1024)
            .read_line(&mut line)
            .is_err()
        {
            return;
        }
        let response = match serde_json::from_str::<Request>(line.trim()) {
            Ok(req) => handle_request(req),
            Err(e) => Response {
                ok: false,
                version: None,
                message: Some(format!("无效请求：{e}")),
            },
        };
        if let Ok(json) = serde_json::to_string(&response) {
            let mut writer = stream;
            let _ = writeln!(writer, "{json}");
        }
    }

    fn return_panic() -> UnixStream {
        panic!("failed to clone unix stream")
    }

    pub fn run() {
        let sock_path = Path::new(HELPER_SOCK);
        let _ = fs::remove_file(sock_path);
        let listener = UnixListener::bind(sock_path).expect("bind helper socket");
        let admin = admin_gid().expect("resolve admin group");
        let c_sock = CString::new(sock_path.as_os_str().as_bytes()).unwrap();
        unsafe {
            libc::chown(c_sock.as_ptr(), 0, admin);
            libc::chmod(c_sock.as_ptr(), 0o660);
        }
        for conn in listener.incoming() {
            if let Ok(stream) = conn {
                handle_client(stream, admin);
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    mac_daemon::run();
}
