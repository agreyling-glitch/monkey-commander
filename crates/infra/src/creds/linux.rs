//! Use libsecret's SecretService API directly. No helper process, password file
//! or private copy of the desktop keyring. Calls other than availability block.

use libloading::Library;
use monkey_commander_domain::tr;
use std::ffi::{CString, c_char, c_int, c_void};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::OnceLock;

pub(super) fn availability() -> Result<(), String> {
    Api::get()?;
    let bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|s| !s.is_empty())
        || std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .is_some_and(|root| root.is_absolute() && root.join("bus").exists());
    if bus {
        Ok(())
    } else {
        Err(tr!(
            "Нет сеансовой шины D-Bus. Запустите программу в сеансе рабочего стола.",
            "No session D-Bus connection. Start the app from your Linux desktop."
        )
        .into())
    }
}

fn unavailable() -> String {
    tr!(
        "Не удалось обратиться к службе Secret Service. Запустите и разблокируйте связку ключей.",
        "Could not access Secret Service. Start and unlock your desktop keyring, then try again."
    )
    .into()
}

fn invalid() -> String {
    tr!(
        "Недопустимое имя или значение учётных данных.",
        "Invalid credential name or value."
    )
    .into()
}

pub(super) fn save(target: &str, _user: &str, secret: &str) -> Result<(), String> {
    if secret.contains('\0') {
        return Err(invalid());
    }
    let key = Key::new(target)?;
    let items = key.search(false)?;
    let item = items.single()?;
    let api = key.api;
    let mut error = null_mut();
    // SAFETY: libsecret copies exactly the supplied byte count. The value and
    // matching item stay alive until the synchronous call has completed.
    let ok = unsafe {
        let raw = (api.value_new)(
            secret.as_ptr().cast(),
            secret.len() as isize,
            c"text/plain".as_ptr(),
        );
        let value = Owned::new(raw, api.value_unref)?;
        if let Some(item) = item {
            // Replace the exact match, even if the default collection changed.
            (api.set_secret)(item, value.ptr, null_mut(), &mut error)
        } else {
            (api.store)(
                null_mut(),
                null_mut(),
                key.attributes.ptr,
                null_mut(),
                key.target.as_ptr(),
                value.ptr,
                null_mut(),
                &mut error,
            )
        }
    };
    api.check(error, ok != 0)
}

pub(super) fn load_result(target: &str) -> Result<Option<String>, String> {
    let key = Key::new(target)?;
    let items = key.search(true)?;
    let Some(item) = items.single()? else {
        return Ok(None);
    };
    let api = key.api;
    // SAFETY: get_secret returns an owned reference, and the buffer returned
    // by value_get remains valid for the lifetime of that reference.
    unsafe {
        let value = Owned::new((api.get_secret)(item), api.value_unref)?;
        let mut len = 0;
        let data = (api.value_get)(value.ptr, &mut len);
        if data.is_null() || len > isize::MAX as usize {
            return Err(invalid());
        }
        let bytes = std::slice::from_raw_parts(data.cast::<u8>(), len);
        if bytes.contains(&0) {
            return Err(invalid());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
        Ok(Some(text.to_owned()))
    }
}

pub(super) fn delete(target: &str) -> Result<(), String> {
    let key = Key::new(target)?;
    // A blanket password_clear only removes unlocked items. Check all matches
    // first, including older entries in a previously active collection.
    let items = key.search(false)?;
    for item in items.iter() {
        let mut error = null_mut();
        // SAFETY: the list owns each SecretItem until the loop has exited.
        let ok = unsafe { (key.api.delete)(item, null_mut(), &mut error) };
        key.api.check(error, ok != 0)?;
    }
    Ok(())
}

struct Key {
    api: &'static Api,
    attributes: Owned,
    target: CString,
}

impl Key {
    fn new(target: &str) -> Result<Self, String> {
        let target = CString::new(target).map_err(|_| invalid())?;
        availability()?;
        let api = Api::get()?;
        // SAFETY: GLib's hash table borrows these C strings. The static strings
        // and self.target outlive the table. No keys or values are freed by it.
        let attributes = unsafe {
            let table = Owned::new((api.table_new)(api.hash, api.equal), api.table_unref)?;
            (api.insert)(
                table.ptr,
                c"application".as_ptr(),
                c"monkey-commander".as_ptr(),
            );
            (api.insert)(table.ptr, c"target".as_ptr(), target.as_ptr());
            table
        };
        Ok(Self {
            api,
            attributes,
            target,
        })
    }

    fn search(&self, load: bool) -> Result<Items, String> {
        const SEARCH_ALL: c_int = 2;
        const LOAD_SECRETS: c_int = 8;
        let flags = if load {
            SEARCH_ALL | LOAD_SECRETS
        } else {
            SEARCH_ALL
        };
        let mut error = null_mut();
        // SAFETY: NULL selects the default SecretService without any extra
        // schema. Request secrets only for reading, and never force an unlock.
        let raw = unsafe {
            (self.api.search)(
                null_mut(),
                null_mut(),
                self.attributes.ptr,
                flags,
                null_mut(),
                &mut error,
            )
        };
        let items = Items { raw, api: self.api };
        self.api.check(error, true)?;
        // SAFETY: each node is a live, referenced SecretItem.
        if items
            .iter()
            .any(|item| unsafe { (self.api.locked)(item) != 0 })
        {
            return Err(tr!(
                "Разблокируйте связку ключей и повторите попытку.",
                "Unlock your desktop keyring and try again."
            )
            .into());
        }
        Ok(items)
    }
}

// The GLib list owns a reference to every matching SecretItem.
#[repr(C)]
struct List {
    data: Ptr,
    next: *mut List,
    prev: *mut List,
}

struct Items {
    raw: *mut List,
    api: &'static Api,
}

impl Items {
    fn iter(&self) -> impl Iterator<Item = Ptr> + '_ {
        let mut node = self.raw;
        std::iter::from_fn(move || {
            // SAFETY: the search result is an immutable, NULL-terminated GList.
            let current = unsafe { node.as_ref()? };
            node = current.next;
            Some(current.data)
        })
    }

    fn single(&self) -> Result<Option<Ptr>, String> {
        let mut matches = self.iter();
        let first = matches.next();
        if matches.next().is_some() {
            return Err(tr!(
                "В связке ключей несколько записей для подключения. Удалите дубликаты.",
                "Multiple keyring entries match this connection. Remove the duplicates in your keyring."
            )
            .into());
        }
        Ok(first)
    }
}

impl Drop for Items {
    fn drop(&mut self) {
        // SAFETY: the list and its item references are owned by this search.
        unsafe { (self.api.list_free_full)(self.raw, self.api.object_unref) }
    }
}

struct Owned {
    ptr: Ptr,
    release: Release,
}

impl Owned {
    fn new(ptr: Ptr, release: Release) -> Result<Self, String> {
        if ptr.is_null() {
            Err(unavailable())
        } else {
            Ok(Self { ptr, release })
        }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: each owned non-null pointer has its matching unref function.
        unsafe { (self.release)(self.ptr) }
    }
}

type Ptr = *mut c_void;
type Str = *const c_char;
type ErrorOut = *mut Ptr;
type Release = unsafe extern "C" fn(Ptr);
type Hash = unsafe extern "C" fn(*const c_void) -> u32;
type Equal = unsafe extern "C" fn(*const c_void, *const c_void) -> c_int;

struct Api {
    _library: Library,
    search: unsafe extern "C" fn(Ptr, Ptr, Ptr, c_int, Ptr, ErrorOut) -> *mut List,
    store: unsafe extern "C" fn(Ptr, Ptr, Ptr, Str, Str, Ptr, Ptr, ErrorOut) -> c_int,
    locked: unsafe extern "C" fn(Ptr) -> c_int,
    get_secret: unsafe extern "C" fn(Ptr) -> Ptr,
    set_secret: unsafe extern "C" fn(Ptr, Ptr, Ptr, ErrorOut) -> c_int,
    delete: unsafe extern "C" fn(Ptr, Ptr, ErrorOut) -> c_int,
    value_new: unsafe extern "C" fn(Str, isize, Str) -> Ptr,
    value_get: unsafe extern "C" fn(Ptr, *mut usize) -> Str,
    value_unref: Release,
    table_new: unsafe extern "C" fn(Hash, Equal) -> Ptr,
    hash: Hash,
    equal: Equal,
    insert: unsafe extern "C" fn(Ptr, Str, Str) -> c_int,
    table_unref: Release,
    list_free_full: unsafe extern "C" fn(*mut List, Release),
    object_unref: Release,
    error_free: Release,
}

impl Api {
    fn get() -> Result<&'static Self, String> {
        // Libsecret and its GLib dependencies can retain worker threads.
        static API: OnceLock<Result<Api, libloading::Error>> = OnceLock::new();
        API.get_or_init(Self::load).as_ref().map_err(|_| {
            tr!(
                "Установите libsecret-1-0 для сохранения паролей.",
                "Install libsecret-1-0 to remember passwords and passphrases."
            )
            .to_string()
        })
    }

    fn check(&self, error: Ptr, ok: bool) -> Result<(), String> {
        if !error.is_null() {
            // Do not expose D-Bus error text or any part of the input.
            // SAFETY: a failed libsecret call transfers this GError to us.
            unsafe { (self.error_free)(error) };
            Err(unavailable())
        } else if !ok {
            Err(unavailable())
        } else {
            Ok(())
        }
    }

    fn load() -> Result<Self, libloading::Error> {
        // SAFETY: the signatures match libsecret-1 and its GLib/GObject
        // dependencies. The owning library outlives all returned pointers.
        unsafe {
            let lib = Library::new("libsecret-1.so.0")?;
            Ok(Self {
                search: *lib.get(b"secret_service_search_sync")?,
                store: *lib.get(b"secret_service_store_sync")?,
                locked: *lib.get(b"secret_item_get_locked")?,
                get_secret: *lib.get(b"secret_item_get_secret")?,
                set_secret: *lib.get(b"secret_item_set_secret_sync")?,
                delete: *lib.get(b"secret_item_delete_sync")?,
                value_new: *lib.get(b"secret_value_new")?,
                value_get: *lib.get(b"secret_value_get")?,
                value_unref: *lib.get(b"secret_value_unref")?,
                table_new: *lib.get(b"g_hash_table_new")?,
                hash: *lib.get(b"g_str_hash")?,
                equal: *lib.get(b"g_str_equal")?,
                insert: *lib.get(b"g_hash_table_insert")?,
                table_unref: *lib.get(b"g_hash_table_unref")?,
                list_free_full: *lib.get(b"g_list_free_full")?,
                object_unref: *lib.get(b"g_object_unref")?,
                error_free: *lib.get(b"g_error_free")?,
                _library: lib,
            })
        }
    }
}

#[cfg(test)]
mod tests;
