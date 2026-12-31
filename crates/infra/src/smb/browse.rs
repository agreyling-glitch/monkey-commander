//! Enumerate a single Linux SMB server. Share contents are opened separately.
use libloading::Library;
use monkey_commander_domain::{
    remote::{Protocol, Site, smb_server},
    rename, tr, trf,
};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::io;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use zeroize::Zeroizing;

/// Blocking. The result contains literal share names, not URI components.
pub fn browse_smb_shares(site: &Site, password: Option<String>) -> Result<Vec<String>, String> {
    let auth = Auth::new(site, password)?;
    let url = CString::new(format!("smb://{}/", auth.server)).map_err(|_| bad_server())?;
    // Samba has process-wide initialization and configuration even with
    // independent connection contexts. Only one listing uses it at a time.
    static BROWSE: Mutex<()> = Mutex::new(());
    let _guard = BROWSE.lock().unwrap_or_else(|e| e.into_inner());
    let api = API.get_or_init(Api::load).as_ref().map_err(|_| {
        tr!(
            "Для просмотра общих папок установите libsmbclient.so.0 или укажите папку напрямую.",
            "Install libsmbclient.so.0 to list shares or enter a share path directly."
        )
        .to_owned()
    })?;
    // SAFETY: this fresh context borrows auth until free_context returns.
    // Samba runs the callback synchronously on the listing thread.
    unsafe {
        let ctx = (api.new)();
        if ctx.is_null() {
            return Err(failure());
        }
        let _context = Context { api, ctx };
        (api.debug)(ctx, 0);
        (api.set_data)(ctx, (&raw const auth).cast_mut().cast());
        (api.set_auth)(ctx, authenticate);
        if (api.init)(ctx).is_null() {
            return Err(failure());
        }
        (api.timeout)(ctx, 15_000);
        (api.port)(ctx, 445);
        (api.kerberos)(ctx, 0);
        (api.ccache)(ctx, 0);
        (api.no_anonymous_retry)(ctx, 1);
        (api.encode_entries)(ctx, 0);
        if (api.protocols)(ctx, c"SMB2".as_ptr(), c"SMB3".as_ptr()) == 0 {
            return Err(tr!(
                "Не удалось включить SMB2/SMB3.",
                "Could not enable SMB2/SMB3."
            )
            .into());
        }
        let open = (api.opendir)(ctx).ok_or_else(failure)?;
        let read = (api.readdir)(ctx).ok_or_else(failure)?;
        let close = (api.closedir)(ctx).ok_or_else(failure)?;
        let dir = open(ctx, url.as_ptr());
        if dir.is_null() {
            return Err(failure());
        }
        let shares = read_shares(ctx, dir, read);
        let closed = close(ctx, dir);
        if auth.refused.get() || (!auth.user.is_empty() && !auth.supplied.get()) {
            return Err(tr!(
                "Не удалось подтвердить учётные данные для этого сервера SMB.",
                "Could not verify the sign-in for this SMB server."
            )
            .into());
        }
        if closed != 0 {
            return Err(failure());
        }
        shares
    }
}

fn failure() -> String {
    let err = io::Error::last_os_error();
    if err.kind() == io::ErrorKind::PermissionDenied {
        return tr!(
            "Нет доступа к списку общих папок. Проверьте имя пользователя и пароль.",
            "Access to the share list was denied. Check the user name and password."
        )
        .into();
    }
    trf!(
        "Не удалось получить список общих папок SMB: {err}",
        "Could not list SMB shares: {err}"
    )
}

fn bad_server() -> String {
    tr!(
        "Введите имя сервера SMB или его IPv4-адрес.",
        "Enter an SMB server name or IPv4 address."
    )
    .into()
}

struct Auth<'a> {
    server: &'a str,
    domain: &'a str,
    user: &'a str,
    password: Zeroizing<String>,
    supplied: Cell<bool>,
    refused: Cell<bool>,
}

impl<'a> Auth<'a> {
    fn new(site: &'a Site, password: Option<String>) -> Result<Self, String> {
        let password = Zeroizing::new(password.unwrap_or_default());
        let server = smb_server(Path::new(&site.host)).ok_or_else(bad_server)?;
        // Never let a URL delimiter, escape, workgroup prefix or share path
        // change the authority that receives the credentials.
        if site.protocol != Protocol::Smb
            || site.port != 445
            || server.len() > 253
            || server.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
        {
            return Err(bad_server());
        }
        let (domain, user) = site.user.split_once('\\').unwrap_or(("", &site.user));
        if (user.is_empty() && (!site.user.is_empty() || !password.is_empty()))
            || site.user.starts_with('\\')
            || user.contains('\\')
            || site.user.contains(['/', ':', ';'])
            || site.user.chars().any(char::is_control)
            || domain.trim() != domain
            || user.trim() != user
            || password.contains('\0')
            || [domain, user, password.as_str()]
                .iter()
                .any(|v| v.len() >= 256)
        {
            return Err(tr!(
                "Проверьте имя пользователя и пароль SMB. Для гостевого входа оставьте оба поля пустыми.",
                "Check the SMB user name and password. For guest access, leave both fields blank."
            ).into());
        }
        Ok(Self {
            server,
            domain,
            user,
            password,
            supplied: Cell::new(false),
            refused: Cell::new(false),
        })
    }

    fn fill(&self, server: &[u8], share: &[u8], mut buffers: [&mut [u8]; 3]) {
        for buf in &mut buffers {
            buf.fill(0);
        }
        let values = [self.domain, self.user, self.password.as_str()];
        // Samba may request another authentication during browsing. Never
        // forward these credentials to a different server or file share.
        if self.refused.get()
            || !server.eq_ignore_ascii_case(self.server.as_bytes())
            || !(share.is_empty() || share.eq_ignore_ascii_case(b"IPC$"))
            || buffers
                .iter()
                .zip(values)
                .any(|(out, s)| out.len() <= s.len())
        {
            self.refused.set(true);
            return;
        }
        for (out, value) in buffers.into_iter().zip(values) {
            out[..value.len()].copy_from_slice(value.as_bytes());
        }
        self.supplied.set(true);
    }
}

unsafe extern "C" fn authenticate(
    ctx: Ptr,
    server: *const c_char,
    share: *const c_char,
    domain: *mut c_char,
    domain_len: c_int,
    user: *mut c_char,
    user_len: c_int,
    password: *mut c_char,
    password_len: c_int,
) {
    // SAFETY: libsmbclient supplies three distinct writable buffers, two C
    // strings and the same context registered in browse_smb_shares.
    unsafe {
        let buffers = [
            (domain, domain_len),
            (user, user_len),
            (password, password_len),
        ]
        .map(|(buf, len)| -> &mut [u8] {
            if buf.is_null() || len <= 0 {
                return &mut [];
            }
            std::slice::from_raw_parts_mut(buf.cast::<u8>(), len as usize)
        });
        let Some(Ok(api)) = API.get() else { return };
        let Some(auth) = (api.get_data)(ctx).cast::<Auth<'_>>().as_ref() else {
            return;
        };
        let server = if server.is_null() {
            &[][..]
        } else {
            CStr::from_ptr(server).to_bytes()
        };
        let share = if share.is_null() {
            &[][..]
        } else {
            CStr::from_ptr(share).to_bytes()
        };
        auth.fill(server, share, buffers);
    }
}

// The public smbc_dirent ends in a variable-length NUL-terminated name.
#[repr(C)]
struct Dirent {
    kind: c_uint,
    dirlen: c_uint,
    commentlen: c_uint,
    comment: *mut c_char,
    namelen: c_uint,
    name: [c_char; 1],
}

const FILE_SHARE: c_uint = 3;
const MAX_ENTRIES: usize = 8192;

unsafe fn read_shares(ctx: Ptr, dir: Ptr, read: ReadDir) -> Result<Vec<String>, String> {
    let mut shares = BTreeMap::new();
    for i in 0..=MAX_ENTRIES {
        // SAFETY: the open context owns dir. The returned record is borrowed
        // until the next read. Check the inline field length before copying.
        unsafe {
            *libc::__errno_location() = 0;
            let entry = read(ctx, dir);
            if entry.is_null() {
                return if *libc::__errno_location() == 0 {
                    Ok(shares.into_values().collect())
                } else {
                    Err(failure())
                };
            }
            if i == MAX_ENTRIES {
                return Err(tr!(
                    "Слишком много общих папок SMB.",
                    "Too many SMB shares to list."
                )
                .into());
            }
            let len = (*entry).namelen as usize;
            if (*entry).kind != FILE_SHARE
                || !(1..=1020).contains(&len)
                || std::mem::offset_of!(Dirent, name) + len + 1 > (*entry).dirlen as usize
            {
                continue;
            }
            let start = entry.cast::<u8>().add(std::mem::offset_of!(Dirent, name));
            let bytes = std::slice::from_raw_parts(start, len + 1);
            if let Ok(cstr) = CStr::from_bytes_with_nul(bytes)
                && let Ok(name) = cstr.to_str()
                && rename::validate_name(name).is_none()
                && !name.eq_ignore_ascii_case("IPC$")
                && !name.chars().any(char::is_control)
            {
                shares
                    .entry(name.to_lowercase())
                    .or_insert_with(|| name.to_owned());
            }
        }
    }
    unreachable!()
}

type Ptr = *mut c_void;
type AuthFn = unsafe extern "C" fn(
    Ptr,
    *const c_char,
    *const c_char,
    *mut c_char,
    c_int,
    *mut c_char,
    c_int,
    *mut c_char,
    c_int,
);
type OpenDir = unsafe extern "C" fn(Ptr, *const c_char) -> Ptr;
type ReadDir = unsafe extern "C" fn(Ptr, Ptr) -> *mut Dirent;
type CloseDir = unsafe extern "C" fn(Ptr, Ptr) -> c_int;
type SetInt = unsafe extern "C" fn(Ptr, c_int);

struct Context {
    api: &'static Api,
    ctx: Ptr,
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: sole owner. A nonzero shutdown flag also closes any open dirs.
        unsafe { (self.api.free)(self.ctx, 1) };
    }
}

static API: OnceLock<Result<Api, libloading::Error>> = OnceLock::new();

struct Api {
    _library: Library,
    new: unsafe extern "C" fn() -> Ptr,
    init: unsafe extern "C" fn(Ptr) -> Ptr,
    free: unsafe extern "C" fn(Ptr, c_int) -> c_int,
    debug: SetInt,
    timeout: SetInt,
    port: unsafe extern "C" fn(Ptr, u16),
    kerberos: SetInt,
    ccache: SetInt,
    no_anonymous_retry: SetInt,
    encode_entries: SetInt,
    protocols: unsafe extern "C" fn(Ptr, *const c_char, *const c_char) -> c_int,
    set_data: unsafe extern "C" fn(Ptr, Ptr),
    get_data: unsafe extern "C" fn(Ptr) -> Ptr,
    set_auth: unsafe extern "C" fn(Ptr, AuthFn),
    opendir: unsafe extern "C" fn(Ptr) -> Option<OpenDir>,
    readdir: unsafe extern "C" fn(Ptr) -> Option<ReadDir>,
    closedir: unsafe extern "C" fn(Ptr) -> Option<CloseDir>,
}

impl Api {
    fn load() -> Result<Self, libloading::Error> {
        // SAFETY: signatures follow libsmbclient.h (smbc_bool is an int).
        // The process keeps the handle for the lifetime of the function pointers.
        unsafe {
            let lib = Library::new("libsmbclient.so.0")?;
            Ok(Self {
                new: *lib.get(b"smbc_new_context")?,
                init: *lib.get(b"smbc_init_context")?,
                free: *lib.get(b"smbc_free_context")?,
                debug: *lib.get(b"smbc_setDebug")?,
                timeout: *lib.get(b"smbc_setTimeout")?,
                port: *lib.get(b"smbc_setPort")?,
                kerberos: *lib.get(b"smbc_setOptionUseKerberos")?,
                ccache: *lib.get(b"smbc_setOptionUseCCache")?,
                no_anonymous_retry: *lib.get(b"smbc_setOptionNoAutoAnonymousLogin")?,
                encode_entries: *lib.get(b"smbc_setOptionUrlEncodeReaddirEntries")?,
                protocols: *lib.get(b"smbc_setOptionProtocols")?,
                set_data: *lib.get(b"smbc_setOptionUserData")?,
                get_data: *lib.get(b"smbc_getOptionUserData")?,
                set_auth: *lib.get(b"smbc_setFunctionAuthDataWithContext")?,
                opendir: *lib.get(b"smbc_getFunctionOpendir")?,
                readdir: *lib.get(b"smbc_getFunctionReaddir")?,
                closedir: *lib.get(b"smbc_getFunctionClosedir")?,
                _library: lib,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_stay_scoped_to_the_selected_server_and_ipc() {
        let site = Site::smb("smb://nas-1.local", r"HOME\pat").unwrap();
        let auth = Auth::new(&site, Some("p %:@".into())).unwrap();
        let mut fields = [[0xf0u8; 16]; 3];
        auth.fill(
            b"NAS-1.local",
            b"IPC$",
            fields.each_mut().map(|x| &mut x[..]),
        );
        assert!(auth.supplied.get() && !auth.refused.get());
        for (buf, expected) in fields.iter().zip(["HOME", "pat", "p %:@"]) {
            assert_eq!(
                CStr::from_bytes_until_nul(buf).unwrap().to_bytes(),
                expected.as_bytes()
            );
        }
        for (server, share) in [("nas-1.local.other", "IPC$"), ("nas-1.local", "files")] {
            let auth = Auth::new(&site, Some("p %:@".into())).unwrap();
            fields.fill([1; 16]);
            auth.fill(
                server.as_bytes(),
                share.as_bytes(),
                fields.each_mut().map(|x| &mut x[..]),
            );
            assert!(auth.refused.get() && !auth.supplied.get());
            assert_eq!(fields, [[0; 16]; 3]);
        }
        let auth = Auth::new(&site, Some("word".into())).unwrap();
        let mut short = [1; 4];
        auth.fill(b"nas-1.local", b"", [&mut [1; 8], &mut [1; 8], &mut short]);
        assert!(auth.refused.get());
        assert_eq!(short, [0; 4]);
    }

    #[test]
    fn only_bare_servers_and_unambiguous_accounts_are_accepted() {
        let mut site = Site::smb(r"\\192.0.2.1", "").unwrap();
        let guest = Auth::new(&site, None).unwrap();
        let mut fields = [[1u8; 8]; 3];
        guest.fill(b"192.0.2.1", b"", fields.each_mut().map(|x| &mut x[..]));
        assert_eq!(fields, [[0; 8]; 3]);
        assert!(guest.supplied.get());
        assert!(Auth::new(&site, Some("unexpected".into())).is_err());
        for user in [r"DOMAIN\", r"\pat", r"A\B\C", "dom;name", "a\0b"] {
            site.user = user.into();
            assert!(Auth::new(&site, None).is_err());
        }
        site.user = "pat@example.org".into();
        assert_eq!(Auth::new(&site, None).unwrap().user, site.user);
        assert!(Auth::new(&site, Some("x".repeat(256))).is_err());
        assert!(Auth::new(&site, Some("p\0q".into())).is_err());
        for host in [
            r"\\nas\files",
            r"\\user@nas",
            r"\\nas%2Ffiles",
            r"\\nas?x",
            r"\\nas#other",
            r"\\a..b",
            r"\\nas:1445",
        ] {
            site.host = host.into();
            assert!(Auth::new(&site, None).is_err());
        }
    }

    #[test]
    fn disk_shares_are_filtered_sorted_and_not_url_decoded() {
        struct Listing {
            entries: std::vec::IntoIter<(u32, &'static [u8])>,
            record: [u64; 256],
        }
        unsafe extern "C" fn next(_: Ptr, dir: Ptr) -> *mut Dirent {
            // SAFETY: the test passes its exclusive Listing, and each fixture
            // string plus header fits in the aligned 2 KiB record.
            unsafe {
                let listing = &mut *dir.cast::<Listing>();
                let Some((kind, bytes)) = listing.entries.next() else {
                    return std::ptr::null_mut();
                };
                let raw = listing.record.as_mut_ptr().cast::<u8>();
                let entry = raw.cast::<Dirent>();
                let offset = std::mem::offset_of!(Dirent, name);
                (*entry).kind = kind;
                (*entry).namelen = (bytes.len() - 1) as u32;
                (*entry).dirlen = (offset + bytes.len()) as u32;
                raw.add(offset)
                    .copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
                entry
            }
        }
        let entries: Vec<(u32, &[u8])> = vec![
            (3, b"Team %20\0"),
            (3, b"TEAM %20\0"),
            (3, b"Backups$\0"),
            (3, "Фото\0".as_bytes()),
            (4, b"Printer\0"),
            (6, b"IPC$\0"),
            (3, b"Ipc$\0"),
            (3, b"..\0"),
            (3, b"bad/path\0"),
            (3, b"a\\b\0"),
            (3, b"a\0b\0"),
            (3, b"\xff\0"),
            (3, b"no nul"),
            (3, b"bad\x7f\0"),
        ];
        let mut listing = Listing {
            entries: entries.into_iter(),
            record: [0; 256],
        };
        let dir = (&raw mut listing).cast();
        // SAFETY: next uses only the listing above and ignores the context.
        let shares = unsafe { read_shares(std::ptr::null_mut(), dir, next) }.unwrap();
        assert_eq!(shares, ["Backups$", "Team %20", "Фото"]);
    }

    #[test]
    #[ignore = "requires a test SMB account and test password on stdin"]
    fn lists_a_known_authenticated_share() {
        let path = std::env::var("MONKEY_COMMANDER_SMB_TEST_WRITABLE").unwrap();
        let user = std::env::var("MONKEY_COMMANDER_SMB_TEST_USER").unwrap();
        let mut password = Zeroizing::new(String::new());
        std::io::stdin().read_line(&mut password).unwrap();
        let password = password.trim_end_matches(['\n', '\r']);
        assert!(!password.is_empty());
        let root = Site::smb(&path, "").unwrap().smb_share_root().unwrap();
        let (server, share) = root.rsplit_once('\\').unwrap();
        let listed = browse_smb_shares(
            &Site::smb(server, &user).unwrap(),
            Some(password.to_owned()),
        )
        .unwrap();
        assert!(listed.iter().any(|s| s.eq_ignore_ascii_case(share)));
    }

    #[test]
    #[ignore = "set MONKEY_COMMANDER_SMB_TEST_PATH to a guest-readable UNC share"]
    fn lists_a_known_guest_share() {
        let path = std::env::var("MONKEY_COMMANDER_SMB_TEST_PATH").unwrap();
        let root = Site::smb(&path, "").unwrap().smb_share_root().unwrap();
        let (server, share) = root.rsplit_once('\\').unwrap();
        let listed = browse_smb_shares(&Site::smb(server, "").unwrap(), None).unwrap();
        assert!(listed.iter().any(|s| s.eq_ignore_ascii_case(share)));
    }
}
