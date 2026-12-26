use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::ptr;
use std::slice;

pub struct MmapFile {
    ptr: *mut u8,
    len: usize,
}

impl MmapFile {
    pub fn open(file: &File) -> io::Result<Option<Self>> {
        let len = usize::try_from(file.metadata()?.len()).unwrap_or(0);
        if len == 0 {
            return Ok(None);
        }
        unsafe {
            let ptr = libc_mmap(ptr::null_mut(), len, 0x01, 0x02, file.as_raw_fd(), 0);
            if ptr == usize::MAX as *mut u8 {
                return Err(io::Error::last_os_error());
            }
            Ok(Some(Self { ptr, len }))
        }
    }

    pub fn as_slice(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for MmapFile {
    fn drop(&mut self) {
        if self.len > 0 {
            unsafe {
                libc_munmap(self.ptr, self.len);
            }
        }
    }
}

unsafe extern "C" {
    #[link_name = "mmap"]
    fn libc_mmap(
        addr: *mut u8,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        off: i64,
    ) -> *mut u8;

    #[link_name = "munmap"]
    fn libc_munmap(addr: *mut u8, len: usize) -> i32;
}
