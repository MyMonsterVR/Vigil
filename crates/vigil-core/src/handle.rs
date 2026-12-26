use windows::Win32::Foundation::{CloseHandle, HANDLE};

pub struct Handle(pub HANDLE);

unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { _ = CloseHandle(self.0) };
    }
}
