//! Asks Windows directly who may read a file. Starting PowerShell for the same question takes
//! about 0.2 seconds, and every task asks it for each key it needs.
use std::{ffi::c_void, fs::File, os::windows::io::AsRawHandle, ptr::null_mut};
use windows_sys::Win32::Foundation::{HANDLE, LocalFree};

#[repr(C)]
struct Acl {
    revision: u8,
    zero: u8,
    size: u16,
    count: u16,
    zero2: u16,
}

#[repr(C)]
struct Ace {
    kind: u8,
    flags: u8,
    size: u16,
    mask: u32,
    /// First part of the identity this entry is about.
    sid: u32,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetTokenInformation(token: HANDLE, class: i32, data: *mut c_void, size: u32, used: *mut u32) -> i32;
    fn GetSecurityInfo(
        handle: HANDLE,
        kind: i32,
        info: u32,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        descriptor: *mut *mut c_void,
    ) -> u32;
    fn GetSecurityDescriptorControl(descriptor: *mut c_void, control: *mut u16, revision: *mut u32) -> i32;
    fn GetAce(acl: *const Acl, index: u32, ace: *mut *mut Ace) -> i32;
    fn EqualSid(first: *mut c_void, second: *mut c_void) -> i32;
}

/// Whether the open file clearly belongs to the person at the computer and nobody else has any
/// rights to it: nothing is inherited, and every entry of its list names that person. `false` also
/// stands for everything unusual. The slower check then decides, so this one never lets anything
/// through that the other would refuse.
pub(super) fn only_ours(file: &File) -> bool {
    const TOKEN_USER: i32 = 1;
    // GetCurrentProcessToken() is an inline SDK pseudo-handle.
    const PROCESS_TOKEN: HANDLE = -4isize as HANDLE;
    const FILE_OBJECT: i32 = 1;
    const OWNER_AND_LIST: u32 = 1 | 4;
    const PROTECTED: u16 = 0x1000;
    const ALLOW: u8 = 0;
    const DENY: u8 = 1;
    // TOKEN_USER begins with the SID pointer and is followed by its SID of at most 68 bytes.
    let mut data = [0usize; 2 + 68usize.div_ceil(size_of::<usize>())];
    let mut used = 0;
    let (mut owner, mut list, mut descriptor) = (null_mut(), null_mut::<c_void>(), null_mut());
    // SAFETY: The aligned buffer covers both fields and outlives every use of the SID in it. The
    // file stays open. The owner and the list belong to the descriptor, which is released last.
    unsafe {
        let size = size_of_val(&data) as u32;
        if GetTokenInformation(PROCESS_TOKEN, TOKEN_USER, data.as_mut_ptr().cast(), size, &mut used) == 0 {
            return false;
        }
        let me = *data.as_ptr().cast::<*mut c_void>();
        let error = GetSecurityInfo(
            file.as_raw_handle(),
            FILE_OBJECT,
            OWNER_AND_LIST,
            &mut owner,
            null_mut(),
            &mut list,
            null_mut(),
            &mut descriptor,
        );
        if error != 0 || descriptor.is_null() {
            return false;
        }
        let (mut control, mut revision) = (0, 0);
        let ours = GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) != 0
            && control & PROTECTED != 0
            && !owner.is_null()
            && EqualSid(owner, me) != 0
            // No list at all means that everybody may do everything.
            && !list.is_null()
            && (0..u32::from((*list.cast::<Acl>()).count)).all(|index| {
                let mut ace = null_mut::<Ace>();
                GetAce(list.cast(), index, &mut ace) != 0
                    && !ace.is_null()
                    && [ALLOW, DENY].contains(&(*ace).kind)
                    && EqualSid((&raw mut (*ace).sid).cast(), me) != 0
            });
        LocalFree(descriptor);
        ours
    }
}

#[cfg(test)]
mod tests {
    use super::super::credentials::{self, owner_acl};
    use super::*;
    use std::process::Command;

    #[test]
    fn says_yes_only_where_the_slower_check_does() {
        let dir = tempfile::tempdir().unwrap();
        // Each row: a name, what is done to a private file, and whether it is still private.
        let rows: [(&str, &[&str], bool); 6] = [
            ("private", &[], true),
            ("everybody may read", &["/grant", "*S-1-1-0:(R)"], false),
            ("administrators may read", &["/grant", "*S-1-5-32-544:(R)"], false),
            ("somebody is shut out", &["/deny", "*S-1-5-32-546:(R)"], false),
            ("rights come from the folder", &["/inheritance:e"], false),
            ("back to the usual", &["/reset"], false),
        ];
        std::thread::scope(|scope| {
            for (name, change, private) in rows {
                let path = dir.path().join(name);
                scope.spawn(move || {
                    credentials::write_new(&path, b"x").unwrap();
                    if !change.is_empty() {
                        let done = Command::new("icacls.exe").arg(&path).args(change).output().unwrap();
                        assert!(done.status.success(), "{name}");
                    }
                    let open = File::open(&path).unwrap();
                    assert_eq!(only_ours(&open), private, "{name}");
                    assert_eq!(owner_acl(&path, false).is_ok(), private, "{name}, the slower check");
                });
            }
        });
        // An ordinary file is not private.
        let plain = dir.path().join("plain");
        std::fs::write(&plain, "x").unwrap();
        assert!(!only_ours(&File::open(&plain).unwrap()));
    }

    #[test]
    #[ignore = "measures time"]
    fn time_for_two_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keys");
        credentials::write_new(&path, b"A=1\nB=2\n").unwrap();
        let start = std::time::Instant::now();
        let store = credentials::EnvFileStore::new(&path);
        assert!(store.lookup("A").unwrap().is_some() && store.lookup("B").unwrap().is_some());
        let now = start.elapsed();
        let start = std::time::Instant::now();
        owner_acl(&path, false).and_then(|()| owner_acl(&path, false)).unwrap();
        eprintln!("two keys: now {now:?}, the slower check alone {:?}", start.elapsed());
    }
}
