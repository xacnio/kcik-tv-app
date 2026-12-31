//! Opening KCIKTV from outside (command line, second launch, notification click); everything goes through
//! [`push`]. On Windows one instance runs at a time via a named pipe; debug builds run side by side unless
//! started with `--single-instance` (then on their own pipe).

use crate::root::Route;
use crate::player::vod::VodTarget;
use gpui::App;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Launch {
    Route(Route),
    /// A past broadcast at a time (`?t=` in its URL).
    VodAt {
        uuid: String,
        channel_slug: String,
        seconds: f64,
    },
    /// Only bring the window to the front.
    Focus,
    /// A part of the Chats page, from a notification.
    Chats(crate::chat::chat_view::notify::Goal),
}

/// The page asked for by the command line: hidden `--route` (for testing), or a channel name, kick.com URL or
/// `kciktv://` link as the first argument.
pub fn from_args(args: &[String]) -> Option<Launch> {
    if let Some(route) = args
        .iter()
        .skip_while(|a| *a != "--route")
        .nth(1)
        .and_then(|r| crate::parse_route(r))
    {
        return Some(Launch::Route(route));
    }
    args.first()
        .filter(|a| !a.starts_with("--"))
        .and_then(|a| parse(a))
}

/// `eddie`, `kick.com/eddie`, `https://kick.com/eddie/videos/<uuid>?t=90`, `kick.com/eddie/clips/<id>`,
/// `kick.com/eddie?clip=<id>`, `kick.com/category/<slug>`, `kciktv://eddie`, … Anything else is `None`.
pub fn parse(input: &str) -> Option<Launch> {
    let s = input.trim().trim_matches('"');
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = strip_prefix_ci(s, &format!("{}:", crate::system::protocol::NOTIFY_SCHEME)) {
        return notification(rest.trim_start_matches('/'));
    }
    let rest = if let Some(rest) = strip_prefix_ci(s, "kciktv:") {
        rest.trim_start_matches('/')
    } else {
        let no_scheme = strip_prefix_ci(s, "https://")
            .or_else(|| strip_prefix_ci(s, "http://"))
            .unwrap_or(s);
        let (host, path) = no_scheme
            .split_once(['/', '?', '#'])
            .map_or((no_scheme, ""), |(h, _)| (h, &no_scheme[h.len()..]));
        let host = host.to_ascii_lowercase();
        if matches!(host.as_str(), "kick.com" | "www.kick.com" | "m.kick.com") {
            path.trim_start_matches('/')
        } else if no_scheme.len() == s.len() && is_slug(s) {
            return Some(Launch::Route(Route::Watch {
                slug: s.to_ascii_lowercase(),
            }));
        } else {
            return None;
        }
    };
    let rest = rest.split('#').next().unwrap_or("");
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let segments: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let lower: Vec<String> = segments.iter().map(|p| p.to_ascii_lowercase()).collect();
    let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
    let video = |uuid: &str, channel: &str| {
        is_id(uuid).then(|| {
            let (uuid, channel_slug) = (uuid.to_string(), channel.to_ascii_lowercase());
            match param(query, "t").and_then(|t| parse_time(&t)) {
                Some(seconds) => Launch::VodAt {
                    uuid,
                    channel_slug,
                    seconds,
                },
                None => Launch::Route(Route::Vod(VodTarget::Video { uuid, channel_slug })),
            }
        })
    };
    let clip = |id: &str, channel: &str| {
        is_id(id).then(|| {
            Launch::Route(Route::Vod(VodTarget::Clip {
                id: id.to_string(),
                channel_slug: channel.to_ascii_lowercase(),
            }))
        })
    };
    let route = |r: Route| Some(Launch::Route(r));
    match lower.as_slice() {
        [] => Some(Launch::Focus),
        ["videos" | "video", _, ..] => video(segments[1], ""),
        ["clips" | "clip", _, ..] => clip(segments[1], ""),
        ["category" | "categories", slug, ..] if is_slug(slug) => route(Route::Category {
            slug: slug.to_string(),
        }),
        ["categories" | "browse"] => route(Route::Browse),
        ["following"] => route(Route::Following),
        ["drops", ..] => route(Route::Drops),
        ["rewards-hub", "inventory", ..] => route(Route::Inventory),
        ["rewards-hub", "drops", ..] => route(Route::Drops),
        ["rewards-hub", ..] => route(Route::Rewards),
        ["events", ..] => route(Route::Events),
        ["search"] => param(query, "query")
            .or_else(|| param(query, "q"))
            .filter(|q| !q.trim().is_empty())
            .map(|q| Launch::Route(Route::Search { query: q })),
        [slug, "videos" | "video", _, ..] if is_slug(slug) => video(segments[2], slug),
        [slug, "clips" | "clip", _, ..] if is_slug(slug) => clip(segments[2], slug),
        [slug, _, ..] if is_slug(slug) => route(Route::Channel {
            slug: slug.to_string(),
        }),
        [slug] if is_slug(slug) => match param(query, "clip") {
            Some(id) => clip(&id, slug),
            None => route(Route::Watch {
                slug: slug.to_string(),
            }),
        },
        _ => None,
    }
}

/// A `kciktv-notify://…` link: a part of the Chats page, the window, or anything a `kciktv://` link opens.
fn notification(rest: &str) -> Option<Launch> {
    use crate::chat::chat_view::notify::Goal;
    let rest = rest.trim_end_matches('/');
    let goal = match rest.to_ascii_lowercase().as_str() {
        "front" => return Some(Launch::Focus),
        "chats/mentions" => Goal::Mentions,
        "chats/requests" => Goal::Requests,
        "chats/secure" => Goal::SecureHome,
        lower => match lower.strip_prefix("chats/secure/") {
            // An identity: 64 hex digits.
            Some(peer) if peer.len() == 64 && peer.bytes().all(|b| b.is_ascii_hexdigit()) => {
                Goal::Secure(peer.to_string())
            }
            Some(_) => Goal::SecureHome,
            None => return parse(&format!("kciktv://{rest}")),
        },
    };
    Some(Launch::Chats(goal))
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    (s.len() >= prefix.len()
        && s.is_char_boundary(prefix.len())
        && s[..prefix.len()].eq_ignore_ascii_case(prefix))
    .then(|| &s[prefix.len()..])
}

/// A channel or category slug: letters, digits, `_` and `-`.
pub(crate) fn is_slug(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A video uuid or clip id.
fn is_id(s: &str) -> bool {
    (1..=80).contains(&s.len())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A query parameter, percent-decoded.
fn param(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| decode(v))
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                match std::str::from_utf8(&bytes[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                {
                    Some(b) => {
                        out.push(b);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `90`, `90s`, `1h2m3s`, `2m` → seconds.
fn parse_time(s: &str) -> Option<f64> {
    if let Ok(n) = s.parse::<f64>() {
        return (n.is_finite() && n >= 0.).then_some(n);
    }
    let mut total = 0.;
    let mut number = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let n: f64 = number.parse().ok()?;
        number.clear();
        total += n * match c {
            'h' | 'H' => 3600.,
            'm' | 'M' => 60.,
            's' | 'S' => 1.,
            _ => return None,
        };
    }
    if !number.is_empty() {
        total += number.parse::<f64>().ok()?;
    }
    Some(total)
}

static INBOX: Mutex<Vec<Launch>> = Mutex::new(Vec::new());

/// Opens `launch` in the window and brings it to the front (from any thread).
pub fn push(launch: Launch) {
    INBOX.lock().unwrap_or_else(|e| e.into_inner()).push(launch);
}

/// Opens what [`push`] collected; polled a few times a second, plenty for a click or a launch.
pub fn start(cx: &mut App) {
    cx.spawn(async move |cx| {
        // Launches waiting behind the lock screen (the window came forward for them already).
        let mut held = 0;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let pending: Vec<Launch> =
                std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()));
            if pending.is_empty() {
                continue;
            }
            let alive = cx.update(|cx| {
                let Some(handle) = cx.windows().into_iter().next() else {
                    return false;
                };
                let _ = handle.update(cx, |_, window, cx| {
                    if pending.len() > held {
                        crate::system::tray::show(window, cx);
                    }
                    // Behind the lock screen: opened once it's passed.
                    let root = crate::root::current().filter(|_| !crate::account::lock::is_locked());
                    let Some(root) = root else {
                        held = pending.len();
                        INBOX
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .splice(0..0, pending);
                        return;
                    };
                    held = 0;
                    for launch in pending {
                        root.update(cx, |root, cx| root.open(launch, window, cx));
                    }
                });
                true
            });
            if !matches!(alive, Ok(true)) {
                return;
            }
        }
    })
    .detach();
}

/// Called first: if another instance runs, hands it `args` and returns `true` (this one exits); else listens.
pub fn forward_or_listen(args: &[String]) -> bool {
    if cfg!(debug_assertions) && !args.iter().any(|a| a == "--single-instance") {
        // Side by side, but the first one still takes what a notification's link starts later (that instance
        // comes with `--single-instance` and hands it over).
        #[cfg(windows)]
        let _ = pipe::listen();
        #[cfg(unix)]
        let _ = socket::listen();
        return false;
    }
    #[cfg(windows)]
    {
        if pipe::listen() {
            return false;
        }
        return pipe::forward(args);
    }
    #[cfg(unix)]
    {
        if socket::listen() {
            return false;
        }
        return socket::forward(args);
    }
    #[allow(unreachable_code)]
    false
}

/// Linux and macOS: a Unix socket in a folder only this user can enter, carrying the same JSON as the pipe.
#[cfg(unix)]
mod socket {
    use super::{Launch, push};
    use std::io::{Read, Write};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};

    /// A message is a JSON list of the arguments; anything longer isn't ours.
    const MAX: usize = 64 * 1024;

    /// A folder of this user's that nobody else can enter.
    fn private(dir: &Path) -> bool {
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        std::fs::symlink_metadata(dir)
            .is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0)
    }

    /// `$XDG_RUNTIME_DIR` (the user's own, 0700), else a 0700 folder of ours in the temp folder (per user on
    /// macOS). Per user, so another account can't hold it or read what's sent.
    fn path() -> Option<PathBuf> {
        let dev = if cfg!(debug_assertions) { "-dev" } else { "" };
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|d| d.is_absolute() && private(d));
        let dir = match runtime {
            Some(dir) => dir,
            None => {
                // SAFETY: getuid has no preconditions.
                let uid = unsafe { libc::getuid() };
                let dir = std::env::temp_dir().join(format!("kciktv-{uid}"));
                let _ = std::fs::DirBuilder::new().mode(0o700).create(&dir);
                if !private(&dir) {
                    log::warn!("launch socket: {} isn't private; starting on our own", dir.display());
                    return None;
                }
                dir
            }
        };
        Some(dir.join(format!("kciktv{dev}.sock")))
    }

    /// Binds the socket and serves it on a thread; `false` when another instance answers on it. A socket file
    /// nobody answers on is left from a crash and replaced.
    pub fn listen() -> bool {
        let Some(path) = path() else {
            return false;
        };
        let listener = match UnixListener::bind(&path) {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                if UnixStream::connect(&path).is_ok() {
                    return false;
                }
                let _ = std::fs::remove_file(&path);
                match UnixListener::bind(&path) {
                    Ok(l) => l,
                    Err(e) => {
                        log::warn!("launch socket: {e}");
                        return false;
                    }
                }
            }
            Err(e) => {
                log::warn!("launch socket: {e}");
                return false;
            }
        };
        std::thread::Builder::new()
            .name("kciktv-launch".into())
            .spawn(move || serve(listener))
            .is_ok()
    }

    fn serve(listener: UnixListener) {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
            let mut message = Vec::new();
            // One more than allowed, to tell a too-long message from one exactly at the limit.
            if stream.take(MAX as u64 + 1).read_to_end(&mut message).is_err() || message.len() > MAX {
                continue;
            }
            // An empty message is another instance checking whether this one is alive.
            if let Ok(args) = serde_json::from_slice::<Vec<String>>(&message) {
                log::info!("launched again with {args:?}");
                push(super::from_args(&args).unwrap_or(Launch::Focus));
            }
        }
    }

    /// Sends `args` to the listening instance; `false` when none answers (then this one starts on its own).
    pub fn forward(args: &[String]) -> bool {
        let (Ok(message), Some(path)) = (serde_json::to_vec(args), path()) else {
            return false;
        };
        for _ in 0..5 {
            if let Ok(mut stream) = UnixStream::connect(&path) {
                return stream.write_all(&message).is_ok();
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        false
    }
}

#[cfg(windows)]
mod pipe {
    use super::{Launch, push};
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_WRITE, GetLastError, HANDLE,
        HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
    };
    use windows::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use windows::Win32::Security::{
        EqualSid, GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
        TOKEN_USER, TokenSessionId, TokenUser,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE,
        OPEN_EXISTING, PIPE_ACCESS_INBOUND, ReadFile, WriteFile,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, WaitNamedPipeW,
    };
    use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    use windows::core::{HSTRING, PWSTR};

    /// A message is a JSON list of the arguments; anything longer isn't ours.
    const MAX: usize = 64 * 1024;

    /// A token's `TOKEN_USER` (its SID points into the buffer).
    struct UserSid(Vec<u64>);

    impl UserSid {
        /// The user `process` runs as.
        fn of(process: HANDLE) -> Option<UserSid> {
            // SAFETY: the token is opened and closed here; the buffer is sized by the first call and
            // 8-byte aligned for TOKEN_USER.
            unsafe {
                let mut token = HANDLE::default();
                OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
                let mut len = 0u32;
                let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
                let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
                let got = GetTokenInformation(
                    token,
                    TokenUser,
                    Some(buf.as_mut_ptr().cast()),
                    len,
                    &mut len,
                );
                let _ = CloseHandle(token);
                got.ok()?;
                Some(UserSid(buf))
            }
        }

        fn sid(&self) -> windows::Win32::Security::PSID {
            // SAFETY: filled by GetTokenInformation(TokenUser) in `of`.
            unsafe { (*(self.0.as_ptr() as *const TOKEN_USER)).User.Sid }
        }

        fn same(&self, other: &UserSid) -> bool {
            // SAFETY: both SIDs are valid while their buffers live.
            unsafe { EqualSid(self.sid(), other.sid()).is_ok() }
        }

        /// `S-1-5-21-…`
        fn text(&self) -> Option<String> {
            // SAFETY: the string is allocated by the call and freed here.
            unsafe {
                let mut s = PWSTR::null();
                ConvertSidToStringSidW(self.sid(), &mut s).ok()?;
                let text = s.to_string().ok();
                let _ = LocalFree(Some(HLOCAL(s.0.cast())));
                text
            }
        }
    }

    /// This process's user and Windows session.
    fn me() -> Option<(UserSid, String, u32)> {
        // SAFETY: the pseudo handle needs no closing; the token is closed here.
        unsafe {
            let user = UserSid::of(GetCurrentProcess())?;
            let text = user.text()?;
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
            let mut session = 0u32;
            let mut len = 0u32;
            let got = GetTokenInformation(
                token,
                TokenSessionId,
                Some((&mut session as *mut u32).cast()),
                std::mem::size_of::<u32>() as u32,
                &mut len,
            );
            let _ = CloseHandle(token);
            got.ok()?;
            Some((user, text, session))
        }
    }

    /// Per user (SID, not the spoofable USERNAME) and per session, so another account or session can't hold it.
    fn name() -> Option<HSTRING> {
        let (_, sid, session) = me()?;
        let dev = if cfg!(debug_assertions) { "-dev" } else { "" };
        Some(HSTRING::from(format!(r"\\.\pipe\KCIKTV-{session}-{sid}{dev}")))
    }

    /// Creates the pipe as its only instance (fails when another instance has it) and serves it on a thread.
    /// Its DACL lets only this user open it.
    pub fn listen() -> bool {
        let (Some(name), Some((_, sid, _))) = (name(), me()) else {
            return false;
        };
        // SAFETY: the descriptor is allocated by the conversion and freed after the pipe is made; the handle
        // is this function's.
        let handle = unsafe {
            let mut sd = PSECURITY_DESCRIPTOR::default();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(format!("D:P(A;;GA;;;{sid})")),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
            .is_err()
            {
                return false;
            }
            let attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            };
            let handle = CreateNamedPipeW(
                &name,
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                MAX as u32,
                0,
                Some(&attributes),
            );
            let _ = LocalFree(Some(HLOCAL(sd.0)));
            handle
        };
        if handle.is_invalid() || handle == INVALID_HANDLE_VALUE {
            return false;
        }
        let raw = handle.0 as isize;
        std::thread::Builder::new()
            .name("kciktv-launch".into())
            .spawn(move || serve(HANDLE(raw as *mut _)))
            .is_ok()
    }

    fn serve(handle: HANDLE) {
        loop {
            // SAFETY: our pipe; blocking calls on this thread only.
            unsafe {
                if let Err(e) = ConnectNamedPipe(handle, None) {
                    if GetLastError() != ERROR_PIPE_CONNECTED {
                        log::warn!("launch pipe: {e}");
                        std::thread::sleep(std::time::Duration::from_millis(500));
                        continue;
                    }
                }
                let mut message = Vec::new();
                let mut buffer = [0u8; 4096];
                loop {
                    let mut read = 0u32;
                    if ReadFile(handle, Some(&mut buffer), Some(&mut read), None).is_err()
                        || read == 0
                    {
                        break;
                    }
                    message.extend_from_slice(&buffer[..read as usize]);
                    if message.len() > MAX {
                        message.clear();
                        break;
                    }
                }
                let _ = DisconnectNamedPipe(handle);
                if let Ok(args) = serde_json::from_slice::<Vec<String>>(&message) {
                    log::info!("launched again with {args:?}");
                    push(super::from_args(&args).unwrap_or(Launch::Focus));
                }
            }
        }
    }

    /// Whether process `pid` runs as `me`.
    fn runs_as(pid: u32, me: &UserSid) -> bool {
        // SAFETY: the process handle is opened and closed here.
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let theirs = UserSid::of(process);
            let _ = CloseHandle(process);
            theirs.is_some_and(|t| t.same(me))
        }
    }

    /// Sends `args` to the listening instance, letting it take the foreground; `false` when none answers or the
    /// pipe's server isn't this user's (then this one starts on its own).
    pub fn forward(args: &[String]) -> bool {
        let Ok(message) = serde_json::to_vec(args) else {
            return false;
        };
        let (Some(name), Some((me, _, _))) = (name(), me()) else {
            return false;
        };
        for _ in 0..5 {
            // SAFETY: a handle this function opens and closes.
            unsafe {
                match CreateFileW(
                    &name,
                    GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAGS_AND_ATTRIBUTES(0),
                    None,
                ) {
                    Ok(handle) => {
                        let mut pid = 0u32;
                        if GetNamedPipeServerProcessId(handle, &mut pid).is_err()
                            || !runs_as(pid, &me)
                        {
                            log::warn!("launch pipe: held by another user's process; starting on our own");
                            let _ = CloseHandle(handle);
                            return false;
                        }
                        let _ = AllowSetForegroundWindow(pid);
                        let sent = WriteFile(handle, Some(&message), None, None).is_ok();
                        let _ = CloseHandle(handle);
                        return sent;
                    }
                    Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() => {
                        let _ = WaitNamedPipeW(&name, 1000);
                    }
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(slug: &str) -> Option<Launch> {
        Some(Launch::Route(Route::Watch { slug: slug.into() }))
    }

    #[test]
    fn notification_links() {
        use crate::chat::chat_view::notify::Goal;
        let peer = "ab".repeat(32);
        for goal in [Goal::Front, Goal::Mentions, Goal::Requests, Goal::SecureHome, Goal::Secure(peer.clone())] {
            assert_eq!(parse(&goal.link()), Some(goal.launch()), "{goal:?}");
        }
        assert_eq!(
            parse("kciktv-notify://chats/secure/not-an-id"),
            Some(Launch::Chats(Goal::SecureHome))
        );
        assert_eq!(parse("kciktv-notify://eddie"), watch("eddie"));
        let args: Vec<String> = vec![Goal::Mentions.link(), "--single-instance".into()];
        assert_eq!(from_args(&args), Some(Launch::Chats(Goal::Mentions)));
    }

    #[test]
    fn channels() {
        assert_eq!(parse("eddie"), watch("eddie"));
        assert_eq!(parse("EDDIE"), watch("eddie"));
        assert_eq!(parse("https://kick.com/eddie"), watch("eddie"));
        assert_eq!(parse("https://www.kick.com/eddie/"), watch("eddie"));
        assert_eq!(parse("kick.com/eddie?ref=share"), watch("eddie"));
        assert_eq!(parse("kciktv://eddie"), watch("eddie"));
        assert_eq!(parse("kciktv://eddie/"), watch("eddie"));
        assert_eq!(
            parse("https://kick.com/eddie/about"),
            Some(Launch::Route(Route::Channel { slug: "eddie".into() }))
        );
        assert_eq!(parse("https://example.com/eddie"), None);
        assert_eq!(parse("not a channel"), None);
        assert_eq!(parse("https://kick.com"), Some(Launch::Focus));
        assert_eq!(parse("kciktv://"), Some(Launch::Focus));
    }

    #[test]
    fn videos_and_clips() {
        let uuid = "3f6c2a50-1d2e-4b8f-9d61-6f0d3c7b1a22";
        let video = |channel: &str| {
            Some(Launch::Route(Route::Vod(VodTarget::Video {
                uuid: uuid.into(),
                channel_slug: channel.into(),
            })))
        };
        assert_eq!(
            parse(&format!("https://kick.com/eddie/videos/{uuid}")),
            video("eddie")
        );
        assert_eq!(parse(&format!("https://kick.com/videos/{uuid}")), video(""));
        assert_eq!(
            parse(&format!("https://kick.com/eddie/videos/{uuid}?t=1h2m3s")),
            Some(Launch::VodAt {
                uuid: uuid.into(),
                channel_slug: "eddie".into(),
                seconds: 3723.
            })
        );
        let clip = |channel: &str| {
            Some(Launch::Route(Route::Vod(VodTarget::Clip {
                id: "clip_01ABC".into(),
                channel_slug: channel.into(),
            })))
        };
        assert_eq!(parse("https://kick.com/eddie/clips/clip_01ABC"), clip("eddie"));
        assert_eq!(parse("https://kick.com/clips/clip_01ABC"), clip(""));
        assert_eq!(parse("https://kick.com/eddie?clip=clip_01ABC"), clip("eddie"));
        assert_eq!(parse("kciktv://eddie?clip=clip_01ABC"), clip("eddie"));
    }

    #[test]
    fn other_pages() {
        assert_eq!(
            parse("https://kick.com/category/just-chatting"),
            Some(Launch::Route(Route::Category {
                slug: "just-chatting".into()
            }))
        );
        assert_eq!(
            parse("https://kick.com/browse"),
            Some(Launch::Route(Route::Browse))
        );
        assert_eq!(
            parse("https://kick.com/search?query=hello%20world"),
            Some(Launch::Route(Route::Search {
                query: "hello world".into()
            }))
        );
    }

    #[test]
    fn command_lines() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(from_args(&args(&["eddie"])), watch("eddie"));
        assert_eq!(from_args(&args(&["--lang", "tr"])), None);
        assert_eq!(
            from_args(&args(&["--route", "drops"])),
            Some(Launch::Route(Route::Drops))
        );
    }
}
