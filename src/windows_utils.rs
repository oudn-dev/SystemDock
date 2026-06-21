#[cfg(target_os = "windows")]
use windows::Win32::Foundation::HWND;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Ioctl::IOCTL_DISK_PERFORMANCE;
#[cfg(target_os = "windows")]
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL};
#[cfg(target_os = "windows")]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use i_slint_backend_winit::WinitWindowAccessor;

#[cfg(target_os = "windows")]
pub fn apply_taskbar_hide(window: &slint::Window) {
    window.with_winit_window(|winit_win: &winit::window::Window| {
        if let Ok(handle) = winit_win.window_handle() {
            if let RawWindowHandle::Win32(h) = handle.as_raw() {
                let hwnd = HWND(h.hwnd.get() as *mut _);
                unsafe {
                    let mut style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                    style &= !(WS_EX_APPWINDOW.0 as isize);
                    style |= WS_EX_TOOLWINDOW.0 as isize;
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
                    let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                }
            }
        }
    });
}

#[cfg(target_os = "windows")]
pub fn get_disk_io_stats(mount_point: &str) -> Option<(u64, u64)> {
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::DISK_PERFORMANCE;
    use windows::core::HSTRING;
    let drive = mount_point.trim_end_matches('\\');
    let path = HSTRING::from(format!("\\\\.\\{}", drive));
    unsafe {
        let handle = CreateFileW(&path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?;
        let mut perf = DISK_PERFORMANCE::default();
        let mut bytes_returned = 0;
        let result = DeviceIoControl(handle, IOCTL_DISK_PERFORMANCE, None, 0, Some(&mut perf as *mut _ as *mut _), std::mem::size_of::<DISK_PERFORMANCE>() as u32, Some(&mut bytes_returned), None);
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if result.is_ok() { Some((perf.BytesRead as u64, perf.BytesWritten as u64)) } else { None }
    }
}
