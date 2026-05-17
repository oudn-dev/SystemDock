#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use sysinfo::{CpuRefreshKind, Networks, RefreshKind, System, Disks};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use std::collections::VecDeque;
use serde::{Serialize, Deserialize};
use directories::ProjectDirs;
use std::fs;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
enum MainBarPosition {
    Bottom,
    Top,
    Left,
    Right,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct AppSettings {
    window_x: i32,
    window_y: i32,
    animations_enabled: bool,
    main_bar_position: MainBarPosition,
    main_bar_visible: bool,
    main_bar_auto_hide: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            window_x: 100,
            window_y: 100,
            animations_enabled: true,
            main_bar_position: MainBarPosition::Bottom,
            main_bar_visible: true,
            main_bar_auto_hide: false,
        }
    }
}

fn get_config_path() -> Option<PathBuf> {
    ProjectDirs::from("com", "resource-monitor", "SystemDock")
        .map(|proj| {
            let config_dir = proj.config_dir();
            let _ = fs::create_dir_all(config_dir);
            config_dir.join("config.toml")
        })
}

fn load_settings() -> AppSettings {
    get_config_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|content| toml::from_str(&content).ok())
        .unwrap_or_default()
}

fn save_settings(settings: &AppSettings) {
    if let Some(path) = get_config_path() {
        if let Ok(content) = toml::to_string(settings) {
            let _ = fs::write(path, content);
        }
    }
}

use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    TrayIconBuilder,
};
use muda::ContextMenu;
use i_slint_backend_winit::WinitWindowAccessor;
#[cfg(target_os = "windows")]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::HWND;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};

#[cfg(target_os = "windows")]
use windows::Win32::System::Ioctl::IOCTL_DISK_PERFORMANCE;
#[cfg(target_os = "windows")]
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL};

slint::slint! {
    import { VerticalBox, HorizontalBox } from "std-widgets.slint";

    export struct DiskInfo {
        name: string, mount: string, total: string, used: string, free: string, 
        read-speed: string, write-speed: string, percent: float,
    }
    export struct BTDeviceInfo {
        name: string, status: string, connected: bool,
    }
    export struct ProcessInfo {
        name: string, usage: string,
    }
    export struct GpuInfo {
        name: string, usage: float, mem-total: string, mem-used: string, mem-percent: float,
    }

    export component KeeperWindow inherits Window {
        width: 1px; height: 1px; no-frame: true; background: transparent;
        always-on-top: true; x: -100px; y: -100px;
        title: "Keeper Window";
    }

    component UsageBar inherits Rectangle {
        in property <float> progress: 0.0;
        in property <color> bar-color: #55ff55;
        height: 6px; background: rgba(255, 255, 255, 0.05); border-radius: 3px; border-width: 0.5px; border-color: rgba(255, 255, 255, 0.1);
        Rectangle {
            x: 0; width: parent.width * Math.min(1.0, Math.max(0.0, root.progress / 100.0)); height: parent.height;
            background: @linear-gradient(90deg, root.bar-color.darker(20%) 0%, root.bar-color 100%); border-radius: 3px;
            animate width { duration: 400ms; easing: ease-out; }
            animate background { duration: 300ms; }
        }
    }

    export component MainBar inherits Window {
        in property <bool> is-horizontal: true;
        in property <bool> auto-hide: false;
        in property <string> side: "bottom";
        callback icon-clicked();
        callback show-context-menu();
        no-frame: true; background: transparent; always-on-top: true;
        width: { if (is-horizontal) { return 400px; } return 60px; }
        height: { if (is-horizontal) { return 60px; } return 400px; }
        property <bool> expanded: { if (!auto-hide || ta.has-hover) { return true; } return false; }
        ta := TouchArea {
            width: 100%; height: 100%;
            pointer-event(event) => { 
                if (event.kind == PointerEventKind.down && event.button == PointerEventButton.right) { 
                    root.show-context-menu(); 
                } 
            }
            Rectangle {
                width: 100%; height: 100%;
                background: @linear-gradient(135deg, rgba(40, 40, 50, 0.8) 0%, rgba(25, 25, 30, 0.9) 100%);
                border-radius: 15px; border-width: 1px; border-color: rgba(255, 255, 255, 0.1);
                x: {
                    if (side == "left" && !expanded) { return -parent.width + 6px; }
                    if (side == "right" && !expanded) { return parent.width - 6px; }
                    return 0;
                }
                y: {
                    if (side == "top" && !expanded) { return -parent.height + 6px; }
                    if (side == "bottom" && !expanded) { return parent.height - 6px; }
                    return 0;
                }
                animate x, y { duration: 200ms; easing: ease-out; }
                if (is-horizontal) : HorizontalLayout {
                    padding: 10px; spacing: 15px; alignment: center;
                    Rectangle {
                        width: 40px; height: 40px; 
                        background: { if (touch-monitor.has-hover) { return rgba(255, 255, 255, 0.2); } return rgba(255, 255, 255, 0.1); }
                        border-radius: 8px;
                        Text { text: "📊"; font-size: 20px; }
                        touch-monitor := TouchArea { clicked => { root.icon-clicked(); } }
                        animate background { duration: 150ms; }
                    }
                }
                if (!is-horizontal) : VerticalLayout {
                    padding: 10px; spacing: 15px; alignment: center;
                    Rectangle {
                        width: 40px; height: 40px; 
                        background: { if (touch-monitor-v.has-hover) { return rgba(255, 255, 255, 0.2); } return rgba(255, 255, 255, 0.1); }
                        border-radius: 8px;
                        Text { text: "📊"; font-size: 20px; }
                        touch-monitor-v := TouchArea { clicked => { root.icon-clicked(); } }
                        animate background { duration: 150ms; }
                    }
                }
            }
        }
    }

    export component AppWindow inherits Window {
        in property <float> cpu-usage: 0.0;
        in property <string> net-down: "0 KB/s"; in property <string> net-up: "0 KB/s";
        in property <float> net-down-percent: 0.0; in property <float> net-up-percent: 0.0;
        in property <string> net-max-label: "Max: ---";
        in property <string> mem-total: "0 GB"; in property <string> mem-used: "0 GB"; in property <float> mem-percent: 0.0;
        in property <[DiskInfo]> disks: []; in property <[BTDeviceInfo]> bt-devices: []; in property <[GpuInfo]> gpus: [];
        in property <[ProcessInfo]> top-cpu-processes: []; in property <[ProcessInfo]> top-mem-processes: [];
        in property <bool> animations-enabled: true; in property <bool> is-visible: false;
        callback request-drag(); callback show-context-menu();
        no-frame: true; background: transparent; always-on-top: true;
        width: main-panel.width; height: main-panel.height; title: "Resource Monitor";
        main-panel := Rectangle {
            width: 320px; height: layout.preferred-height + 30px;
            background: @linear-gradient(135deg, rgba(30, 30, 40, 0.9) 0%, rgba(20, 20, 25, 0.95) 100%);
            border-radius: 20px; border-width: 1px; border-color: rgba(255, 255, 255, 0.08);
            opacity: { if (root.is-visible) { return 1.0; } return 0.0; }
            y: { if (root.is-visible) { return 0px; } return 20px; }
            animate opacity { duration: 250ms; easing: ease-in-out; } animate y { duration: 250ms; easing: ease-out; }
            TouchArea {
                width: 100%; height: 100%;
                pointer-event(event) => { 
                    if (event.kind == PointerEventKind.down) { 
                        if (event.button == PointerEventButton.left) { 
                            root.request-drag(); 
                        } else if (event.button == PointerEventButton.right) { 
                            root.show-context-menu(); 
                        } 
                    } 
                }
            }
            layout := VerticalLayout {
                padding: 20px; spacing: 12px; alignment: start;
                Text { text: "System Monitor"; font-size: 16px; color: #ffffff; font-weight: 800; horizontal-alignment: center; }
                HorizontalLayout {
                    alignment: center;
                    cpu-rect := Rectangle {
                        width: { if (cpu-touch.has-hover && root.animations-enabled) { return 290px; } return 260px; }
                        height: { if (cpu-touch.has-hover && root.animations-enabled) { return 85px; } return 45px; }
                        background: { if (cpu-touch.has-hover && root.animations-enabled) { return rgba(255, 255, 255, 0.12); } return transparent; }
                        border-radius: 8px; animate width, height, background { duration: 150ms; easing: ease-out; }
                        VerticalBox {
                            alignment: center; spacing: 4px;
                            HorizontalBox { 
                                padding: 0; 
                                Text { text: "CPU"; color: #aaaaaa; font-size: 12px; } 
                                Rectangle { horizontal-stretch: 1; } 
                                Text { 
                                    text: Math.round(root.cpu-usage) + "%"; 
                                    color: { if (root.cpu-usage > 80.0) { return #ff5555; } return #55ff55; }
                                    font-size: 12px; font-weight: 700; 
                                } 
                            }
                            UsageBar { 
                                progress: root.cpu-usage; 
                                bar-color: { if (root.cpu-usage > 80.0) { return #ff5555; } return #55ff55; }
                            }
                            if (cpu-touch.has-hover && root.animations-enabled) : VerticalLayout {
                                spacing: 2px;
                                for proc[i] in root.top-cpu-processes : HorizontalLayout { Text { text: proc.name; color: #cccccc; font-size: 9px; } Rectangle { horizontal-stretch: 1; } Text { text: proc.usage; color: #88ff88; font-size: 9px; } }
                            }
                        }
                        cpu-touch := TouchArea { enabled: root.animations-enabled; }
                    }
                }
                for gpu[i] in root.gpus : HorizontalLayout {
                    alignment: center;
                    gpu-rect := Rectangle {
                        width: { if (gpu-touch.has-hover && root.animations-enabled) { return 290px; } return 260px; }
                        height: { if (gpu-touch.has-hover && root.animations-enabled) { return 75px; } return 65px; }
                        background: { if (gpu-touch.has-hover && root.animations-enabled) { return rgba(255, 255, 255, 0.12); } return transparent; }
                        border-radius: 8px; animate width, height, background { duration: 150ms; easing: ease-out; }
                        VerticalBox {
                            alignment: center; spacing: 4px;
                            HorizontalBox { 
                                padding: 0; 
                                Text { text: "GPU " + gpu.name; color: #aaaaaa; font-size: 11px; } 
                                Rectangle { horizontal-stretch: 1; } 
                                Text { 
                                    text: Math.round(gpu.usage) + "%"; 
                                    color: { if (gpu.usage > 80.0) { return #ff5555; } return #cc88ff; }
                                    font-size: 12px; font-weight: 700; 
                                } 
                            }
                            UsageBar { 
                                progress: gpu.usage; 
                                bar-color: { if (gpu.usage > 80.0) { return #ff5555; } return #cc88ff; }
                            }
                            HorizontalBox { 
                                padding: 0; 
                                Text { text: "VRAM"; color: #888888; font-size: 10px; } 
                                Rectangle { horizontal-stretch: 1; } 
                                Text { text: gpu.mem-used + " / " + gpu.mem-total; color: #aaaaaa; font-size: 10px; } 
                            }
                            UsageBar { progress: gpu.mem-percent; bar-color: #8844ff; }
                        }
                        gpu-touch := TouchArea { enabled: root.animations-enabled; }
                    }
                }
                HorizontalLayout {
                    alignment: center;
                    mem-rect := Rectangle {
                        width: { if (mem-touch.has-hover && root.animations-enabled) { return 290px; } return 260px; }
                        height: { if (mem-touch.has-hover && root.animations-enabled) { return 85px; } return 45px; }
                        background: { if (mem-touch.has-hover && root.animations-enabled) { return rgba(255, 255, 255, 0.12); } return transparent; }
                        border-radius: 8px; animate width, height, background { duration: 150ms; easing: ease-out; }
                        VerticalBox {
                            alignment: center; spacing: 4px;
                            HorizontalBox { 
                                padding: 0; 
                                Text { text: "MEM"; color: #aaaaaa; font-size: 12px; } 
                                Rectangle { horizontal-stretch: 1; } 
                                Text { text: root.mem-used + " / " + root.mem-total; color: #cccccc; font-size: 11px; } 
                                Text { 
                                    text: " " + Math.round(root.mem-percent) + "%"; 
                                    color: { if (root.mem-percent > 80.0) { return #ff5555; } return #aaaaff; }
                                    font-size: 12px; font-weight: 700; 
                                } 
                            }
                            UsageBar { 
                                progress: root.mem-percent; 
                                bar-color: { if (root.mem-percent > 80.0) { return #ff5555; } return #aaaaff; }
                            }
                            if (mem-touch.has-hover && root.animations-enabled) : VerticalLayout {
                                spacing: 2px;
                                for proc[i] in root.top-mem-processes : HorizontalLayout { Text { text: proc.name; color: #cccccc; font-size: 9px; } Rectangle { horizontal-stretch: 1; } Text { text: proc.usage; color: #aaaaff; font-size: 9px; } }
                            }
                        }
                        mem-touch := TouchArea { enabled: root.animations-enabled; }
                    }
                }
                HorizontalLayout {
                    alignment: center;
                    net-rect := Rectangle {
                        width: { if (net-touch.has-hover && root.animations-enabled) { return 290px; } return 260px; }
                        height: { if (net-touch.has-hover && root.animations-enabled) { return 75px; } return 65px; }
                        background: { if (net-touch.has-hover && root.animations-enabled) { return rgba(255, 255, 255, 0.12); } return transparent; }
                        border-radius: 8px; animate width, height, background { duration: 150ms; easing: ease-out; }
                        VerticalBox {
                            alignment: center; spacing: 4px;
                            HorizontalBox { padding: 0; Text { text: "NET " + root.net-max-label; color: #aaaaaa; font-size: 10px; } Rectangle { horizontal-stretch: 1; } Text { text: "↓ " + root.net-down + "  ↑ " + root.net-up; color: #cccccc; font-size: 11px; } }
                            UsageBar { progress: root.net-down-percent; bar-color: #55aaff; }
                            UsageBar { progress: root.net-up-percent; bar-color: #ffaa55; }
                        }
                        net-touch := TouchArea { enabled: root.animations-enabled; }
                    }
                }
                for disk[i] in root.disks : HorizontalLayout {
                    alignment: center;
                    disk-rect := Rectangle {
                        width: { if (disk-touch.has-hover && root.animations-enabled) { return 290px; } return 260px; }
                        height: { if (disk-touch.has-hover && root.animations-enabled) { return 75px; } return 65px; }
                        background: { if (disk-touch.has-hover && root.animations-enabled) { return rgba(255, 255, 255, 0.12); } return transparent; }
                        border-radius: 8px; animate width, height, background { duration: 150ms; easing: ease-out; }
                        VerticalBox {
                            alignment: center; spacing: 4px;
                            HorizontalBox { 
                                padding: 0; 
                                Text { text: "DISK " + disk.mount; color: #ffffff; font-size: 11px; font-weight: 700; } 
                                Rectangle { horizontal-stretch: 1; } 
                                Text { 
                                    text: Math.round(disk.percent) + "%"; 
                                    color: { if (disk.percent > 90.0) { return #ff5555; } return #55ffff; }
                                    font-size: 11px; font-weight: 800; 
                                } 
                            }
                            HorizontalBox { 
                                padding: 0; spacing: 4px; 
                                Text { 
                                    text: "Free: " + disk.free; 
                                    color: { if (disk.percent > 90.0) { return #ff5555; } return #55ff55; }
                                    font-size: 9px; font-weight: 700; 
                                } 
                                Text { text: "(" + disk.used + " / " + disk.total + ")"; color: #aaaaaa; font-size: 9px; } 
                                Rectangle { horizontal-stretch: 1; } 
                                Text { text: "↓ " + disk.read-speed; color: #55aaff; font-size: 9px; } 
                                Text { text: " ↑ " + disk.write-speed; color: #ffaa55; font-size: 9px; } 
                            }
                            UsageBar { 
                                progress: disk.percent; 
                                bar-color: { if (disk.percent > 90.0) { return #ff5555; } return #55ffff; }
                            }
                        }
                        disk-touch := TouchArea { enabled: root.animations-enabled; }
                    }
                }
                if (root.bt-devices.length > 0) : Text { text: "Bluetooth Devices"; font-size: 10px; color: #888888; horizontal-alignment: center; }
                for device[i] in root.bt-devices : HorizontalLayout {
                    alignment: center;
                    bt-rect := Rectangle {
                        width: { if (bt-touch.has-hover && root.animations-enabled) { return 290px; } return 260px; }
                        height: { if (bt-touch.has-hover && root.animations-enabled) { return 40px; } return 32px; }
                        background: { if (bt-touch.has-hover && root.animations-enabled) { return rgba(255, 255, 255, 0.12); } return transparent; }
                        border-radius: 8px; animate width, height, background { duration: 150ms; easing: ease-out; }
                        HorizontalLayout {
                            padding-left: 10px; padding-right: 10px; spacing: 8px; alignment: center;
                            Rectangle { 
                                width: 8px; height: 8px; border-radius: 4px; 
                                background: { if (device.connected) { return #55ff55; } return #ff5555; }
                                y: (parent.height - self.height) / 2; 
                            }
                            Text { text: device.name; color: #ffffff; font-size: 11px; vertical-alignment: center; }
                            Rectangle { horizontal-stretch: 1; }
                            Text { 
                                text: device.status; 
                                color: { if (device.connected) { return #aaaaaa; } return #666666; }
                                font-size: 10px; vertical-alignment: center; 
                            }
                        }
                        bt-touch := TouchArea { enabled: root.animations-enabled; }
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn apply_taskbar_hide(window: &slint::Window) {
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
fn get_disk_io_stats(mount_point: &str) -> Option<(u64, u64)> {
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

async fn get_bluetooth_devices() -> Vec<BTDeviceInfo> {
    let mut results = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();
    if let Ok(selector) = BluetoothDevice::GetDeviceSelector() {
        if let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&selector) {
            if let Ok(collection) = op.get() {
                for device_info in collection {
                    if let Ok(id) = device_info.Id() {
                        let id_str = id.to_string();
                        if seen_ids.contains(&id_str) { continue; }
                        if let Ok(op) = BluetoothDevice::FromIdAsync(&id) {
                            if let Ok(device) = op.get() {
                                let name = device.Name().map(|s| s.to_string()).unwrap_or_else(|_| "Unknown Classic".to_string());
                                let is_connected = device.ConnectionStatus().map(|s| s.0 == 1).unwrap_or(false);
                                results.push(BTDeviceInfo { name: name.into(), status: (if is_connected { "Connected" } else { "Paired" }).into(), connected: is_connected });
                                seen_ids.insert(id_str);
                            }
                        }
                    }
                }
            }
        }
    }
    if let Ok(selector) = BluetoothLEDevice::GetDeviceSelector() {
        if let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&selector) {
            if let Ok(collection) = op.get() {
                for device_info in collection {
                    if let Ok(id) = device_info.Id() {
                        let id_str = id.to_string();
                        if seen_ids.contains(&id_str) { continue; }
                        if let Ok(op) = BluetoothLEDevice::FromIdAsync(&id) {
                            if let Ok(device) = op.get() {
                                let name = device.Name().map(|s| s.to_string()).unwrap_or_else(|_| "Unknown LE".to_string());
                                let is_connected = device.ConnectionStatus().map(|s| s.0 == 1).unwrap_or(false);
                                results.push(BTDeviceInfo { name: name.into(), status: (if is_connected { "Connected" } else { "Paired" }).into(), connected: is_connected });
                                seen_ids.insert(id_str);
                            }
                        }
                    }
                }
            }
        }
    }
    results.sort_by(|a, b| b.connected.cmp(&a.connected));
    results
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "windows")]
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE); }

    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let _guard = rt.enter();

    let settings = load_settings();
    let settings_arc = Arc::new(Mutex::new(settings.clone()));

    let keeper_window = KeeperWindow::new()?; keeper_window.show()?;
    let main_window = AppWindow::new()?; main_window.set_animations_enabled(settings.animations_enabled); main_window.set_is_visible(false);
    let main_bar = MainBar::new()?;
    main_bar.set_is_horizontal(settings.main_bar_position == MainBarPosition::Top || settings.main_bar_position == MainBarPosition::Bottom);
    main_bar.set_auto_hide(settings.main_bar_auto_hide);
    main_bar.set_side(match settings.main_bar_position {
        MainBarPosition::Top => "top", MainBarPosition::Bottom => "bottom", MainBarPosition::Left => "left", MainBarPosition::Right => "right",
    }.into());

    let sys = System::new_with_specifics(RefreshKind::nothing().with_cpu(CpuRefreshKind::everything()).with_memory(sysinfo::MemoryRefreshKind::everything()));
    let networks = Networks::new();
    let disks = Disks::new();
    let components = sysinfo::Components::new();

    let sys_arc = Arc::new(Mutex::new(sys));
    let net_arc = Arc::new(Mutex::new(networks));
    let comp_arc = Arc::new(Mutex::new(components));
    let disks_arc = Arc::new(Mutex::new(disks));

    let down_history = Arc::new(Mutex::new(VecDeque::<f32>::from(vec![0.0; 30])));
    let up_history = Arc::new(Mutex::new(VecDeque::<f32>::from(vec![0.0; 30])));
    let disk_io_history = Arc::new(Mutex::new(std::collections::HashMap::<String, (u64, u64)>::new()));

    let window_handle = main_window.as_weak();
    let bar_handle = main_bar.as_weak();
    let monitor_visible = Arc::new(AtomicBool::new(false));
    let notify_update = Arc::new(tokio::sync::Notify::new());

    let clear_resources = {
        let s = Arc::clone(&sys_arc); let n = Arc::clone(&net_arc); let c = Arc::clone(&comp_arc); let d = Arc::clone(&disks_arc);
        let dh = Arc::clone(&down_history); let uh = Arc::clone(&up_history); let dio = Arc::clone(&disk_io_history);
        let h = window_handle.clone();
        move || {
            {
                let mut sys_locked = s.lock().unwrap(); *sys_locked = System::new();
                let mut net_locked = n.lock().unwrap(); *net_locked = Networks::new();
                let mut comp_locked = c.lock().unwrap(); *comp_locked = sysinfo::Components::new();
                let mut disks_locked = d.lock().unwrap(); *disks_locked = Disks::new();
                dh.lock().unwrap().clear(); uh.lock().unwrap().clear(); dio.lock().unwrap().clear();
            }
            let _ = slint::invoke_from_event_loop({
                let h_weak = h.clone();
                move || {
                    if let Some(ui) = h_weak.upgrade() {
                        ui.set_top_cpu_processes(std::rc::Rc::new(slint::VecModel::default()).into());
                        ui.set_top_mem_processes(std::rc::Rc::new(slint::VecModel::default()).into());
                        ui.set_disks(std::rc::Rc::new(slint::VecModel::default()).into());
                        ui.set_gpus(std::rc::Rc::new(slint::VecModel::default()).into());
                        ui.set_bt_devices(std::rc::Rc::new(slint::VecModel::default()).into());
                        ui.set_cpu_usage(0.0); ui.set_mem_total("0 GB".into()); ui.set_mem_used("0 GB".into()); ui.set_mem_percent(0.0);
                        ui.set_net_down("0 B/s".into()); ui.set_net_up("0 B/s".into()); ui.set_net_down_percent(0.0); ui.set_net_up_percent(0.0); ui.set_net_max_label("Max: ---".into());
                    }
                }
            });
        }
    };

    clear_resources();

    main_bar.on_icon_clicked({
        let handle = window_handle.clone(); let visible_clone = Arc::clone(&monitor_visible); let notify = Arc::clone(&notify_update); let clear = clear_resources.clone();
        move || {
            if let Some(ui) = handle.upgrade() {
                let current = ui.get_is_visible(); let next = !current;
                ui.set_is_visible(next); visible_clone.store(next, Ordering::Relaxed);
                if next { notify.notify_one(); } else { clear(); }
            }
        }
    });

    main_window.on_request_drag({ let handle = window_handle.clone(); move || { if let Some(ui) = handle.upgrade() { ui.window().with_winit_window(|w| { let _ = w.drag_window(); }); } } });

    let tray_menu = Menu::new();
    let show_monitor_item = MenuItem::new("Show Monitor", true, None);
    let hide_monitor_item = MenuItem::new("Hide Monitor", true, None);
    let bar_visible_item = MenuItem::new("Main Bar Visible", true, None);
    let auto_hide_item = MenuItem::new("Auto Hide Main Bar", true, None);
    let pos_top = MenuItem::new("Top", true, None); let pos_bottom = MenuItem::new("Bottom", true, None); let pos_left = MenuItem::new("Left", true, None); let pos_right = MenuItem::new("Right", true, None);
    let pos_submenu = muda::Submenu::new("Main Bar Position", true);
    pos_submenu.append(&pos_top)?; pos_submenu.append(&pos_bottom)?; pos_submenu.append(&pos_left)?; pos_submenu.append(&pos_right)?;
    let anim_item = MenuItem::new("Animations", true, None); let quit_item = MenuItem::new("Quit", true, None);

    let show_monitor_id = show_monitor_item.id().clone(); let hide_monitor_id = hide_monitor_item.id().clone();
    let bar_visible_id = bar_visible_item.id().clone(); let auto_hide_id = auto_hide_item.id().clone();
    let pos_top_id = pos_top.id().clone(); let pos_bottom_id = pos_bottom.id().clone(); let pos_left_id = pos_left.id().clone(); let pos_right_id = pos_right.id().clone();
    let anim_id = anim_item.id().clone(); let quit_id = quit_item.id().clone();

    tray_menu.append(&show_monitor_item)?; tray_menu.append(&hide_monitor_item)?; tray_menu.append(&PredefinedMenuItem::separator())?;
    tray_menu.append(&bar_visible_item)?; tray_menu.append(&auto_hide_item)?; tray_menu.append(&pos_submenu)?;
    tray_menu.append(&PredefinedMenuItem::separator())?; tray_menu.append(&anim_item)?; tray_menu.append(&quit_item)?;

    let context_menu = tray_menu.clone();
    let show_context = move |winit_win: &winit::window::Window| {
        #[cfg(target_os = "windows")]
        if let Ok(handle) = winit_win.window_handle() { if let RawWindowHandle::Win32(h) = handle.as_raw() { unsafe { context_menu.show_context_menu_for_hwnd(h.hwnd.get(), None); } } }
    };

    main_window.on_show_context_menu({ let handle = window_handle.clone(); let show_fn = show_context.clone(); move || { if let Some(ui) = handle.upgrade() { ui.window().with_winit_window(|w| show_fn(w)); } } });
    main_bar.on_show_context_menu({ let handle = bar_handle.clone(); let show_fn = show_context.clone(); move || { if let Some(ui) = handle.upgrade() { ui.window().with_winit_window(|w| show_fn(w)); } } });

    let reposition_bar = {
        let bar_weak = bar_handle.clone();
        move |pos: &MainBarPosition| {
            if let Some(bar) = bar_weak.upgrade() {
                bar.set_side(match pos { MainBarPosition::Top => "top", MainBarPosition::Bottom => "bottom", MainBarPosition::Left => "left", MainBarPosition::Right => "right" }.into());
                bar.window().with_winit_window(|winit_win| {
                    if let Some(monitor) = winit_win.primary_monitor() {
                        let scale = winit_win.scale_factor();
                        let (l_width, l_height) = if *pos == MainBarPosition::Top || *pos == MainBarPosition::Bottom { (400.0, 60.0) } else { (60.0, 400.0) };
                        let p_width = (l_width * scale) as i32; let p_height = (l_height * scale) as i32;
                        let m_size = monitor.size(); let m_pos = monitor.position();
                        let (new_x, new_y) = match pos {
                            MainBarPosition::Top => (m_pos.x + (m_size.width as i32 - p_width) / 2, m_pos.y),
                            MainBarPosition::Bottom => (m_pos.x + (m_size.width as i32 - p_width) / 2, m_pos.y + m_size.height as i32 - p_height),
                            MainBarPosition::Left => (m_pos.x, m_pos.y + (m_size.height as i32 - p_height) / 2),
                            MainBarPosition::Right => (m_pos.x + m_size.width as i32 - p_width, m_pos.y + (m_size.height as i32 - p_height) / 2),
                        };
                        winit_win.set_outer_position(winit::dpi::PhysicalPosition::new(new_x, new_y));
                    }
                });
            }
        }
    };

    if settings.main_bar_visible {
        main_bar.show()?; let pos = settings.main_bar_position.clone(); let repo = reposition_bar.clone();
        slint::invoke_from_event_loop(move || { repo(&pos); })?;
    }

    let _tray_icon = TrayIconBuilder::new().with_menu(Box::new(tray_menu)).with_tooltip("System Dock").build()?;

    let sys_clone = Arc::clone(&sys_arc); let net_clone = Arc::clone(&net_arc); let comp_clone = Arc::clone(&comp_arc); let disks_clone = Arc::clone(&disks_arc);
    let down_h_clone = Arc::clone(&down_history); let up_h_clone = Arc::clone(&up_history); let disk_io_h_clone = Arc::clone(&disk_io_history);
    let handle_clone = window_handle.clone(); let visible_for_loop = Arc::clone(&monitor_visible); let settings_for_loop_task = Arc::clone(&settings_arc);
    let notify_clone = Arc::clone(&notify_update);

    tokio::spawn(async move {
        let mut loop_counter: u64 = 0;
        loop {
            if !visible_for_loop.load(Ordering::Relaxed) {
                tokio::select! {
                    _ = notify_clone.notified() => { loop_counter = 0; },
                    _ = tokio::time::sleep(Duration::from_secs(1)) => { continue; }
                }
            } else { tokio::time::sleep(Duration::from_secs(1)).await; }
            loop_counter += 1;

            let (cpu_usage_avg, mem_total_str, mem_used_str, mem_percent_val) = {
                let mut s_locked = sys_clone.lock().unwrap();
                s_locked.refresh_cpu_usage(); s_locked.refresh_memory();
                let cpus = s_locked.cpus(); let avg = if cpus.is_empty() { 0.0 } else { cpus.iter().map(|c| c.cpu_usage()).sum::<f32>() / cpus.len() as f32 };
                let total = s_locked.total_memory(); let used = s_locked.used_memory();
                (avg, format_mem(total), format_mem(used), (used as f32 / total as f32) * 100.0)
            };

            let mut top_cpu = None; let mut top_mem = None;
            if loop_counter % 3 == 0 || loop_counter == 1 {
                let mut s_locked = sys_clone.lock().unwrap();
                s_locked.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
                let mut procs: Vec<_> = s_locked.processes().values().collect();
                procs.sort_by(|a, b| b.cpu_usage().partial_cmp(&a.cpu_usage()).unwrap_or(std::cmp::Ordering::Equal));
                top_cpu = Some(procs.iter().take(3).map(|p| ProcessInfo { name: p.name().to_string_lossy().to_string().into(), usage: format!("{:.1}%", p.cpu_usage()).into() }).collect::<Vec<_>>());
                procs.sort_by(|a, b| b.memory().cmp(&a.memory()));
                top_mem = Some(procs.iter().take(3).map(|p| ProcessInfo { name: p.name().to_string_lossy().to_string().into(), usage: format_mem(p.memory()).into() }).collect::<Vec<_>>());
            }

            let mut g_list = None; let mut d_list = None;
            if loop_counter % 5 == 0 || loop_counter == 1 {
                let mut gpus = Vec::new();
                {
                    let mut comps = comp_clone.lock().unwrap(); if comps.is_empty() { *comps = sysinfo::Components::new_with_refreshed_list(); } else { comps.refresh(true); }
                    for c in comps.iter() {
                        let l = c.label().to_lowercase();
                        if l.contains("gpu") || l.contains("nvidia") || l.contains("amd") || l.contains("intel") || l.contains("graphics") {
                            gpus.push(GpuInfo { name: c.label().into(), usage: 0.0, mem_total: "---".into(), mem_used: "---".into(), mem_percent: 0.0 });
                        }
                    }
                }
                if gpus.is_empty() {
                    #[cfg(target_os = "windows")]
                    {
                        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory, IDXGIFactory};
                        if let Ok(f) = unsafe { CreateDXGIFactory::<IDXGIFactory>() } {
                            if let Ok(a) = unsafe { f.EnumAdapters(0) } {
                                if let Ok(d) = unsafe { a.GetDesc() } {
                                    let n = String::from_utf16_lossy(&d.Description).trim_matches(char::from(0)).trim().to_string();
                                    if !n.contains("Microsoft Basic Render") { gpus.push(GpuInfo { name: n.into(), usage: 0.0, mem_total: format_mem(d.DedicatedVideoMemory as u64).into(), mem_used: "---".into(), mem_percent: 0.0 }); }
                                }
                            }
                        }
                    }
                }
                g_list = Some(gpus);
                {
                    let mut disks_locked = disks_clone.lock().unwrap(); if disks_locked.is_empty() { *disks_locked = Disks::new_with_refreshed_list(); } else { disks_locked.refresh(true); }
                    let mut dio_locked = disk_io_h_clone.lock().unwrap();
                    d_list = Some(disks_locked.iter().map(|d| {
                        let t = d.total_space(); let a = d.available_space(); let u = t - a; let m = d.mount_point().to_string_lossy().to_string();
                        let (mut rs, mut ws) = (0, 0);
                        #[cfg(target_os = "windows")]
                        if let Some((cr, cw)) = get_disk_io_stats(&m) {
                            if let Some(&(pr, pw)) = dio_locked.get(&m) { rs = cr.saturating_sub(pr); ws = cw.saturating_sub(pw); }
                            dio_locked.insert(m.clone(), (cr, cw));
                        }
                        DiskInfo { name: d.name().to_string_lossy().to_string().into(), mount: m.into(), total: format_mem(t).into(), used: format_mem(u).into(), free: format_mem(a).into(), read_speed: format_bytes(rs).into(), write_speed: format_bytes(ws).into(), percent: (u as f32 / t as f32) * 100.0 }
                    }).collect::<Vec<_>>());
                }
            }

            let mut bt_list = None; if loop_counter % 10 == 0 || loop_counter == 1 { bt_list = Some(get_bluetooth_devices().await); }

            let (net_down_str, net_up_str, net_curr_down, net_curr_up, net_max_down, net_max_up, net_overall_max) = {
                let mut n_locked = net_clone.lock().unwrap(); if n_locked.is_empty() { *n_locked = Networks::new_with_refreshed_list(); } else { n_locked.refresh(true); }
                let (mut t_d, mut t_u) = (0, 0); for (_, d) in n_locked.iter() { t_d += d.received(); t_u += d.transmitted(); }
                let cur_d = t_d as f32; let cur_u = t_u as f32;
                let mut dh_locked = down_h_clone.lock().unwrap(); let mut uh_locked = up_h_clone.lock().unwrap();
                dh_locked.push_back(cur_d); if dh_locked.len() > 30 { dh_locked.pop_front(); }
                uh_locked.push_back(cur_u); if uh_locked.len() > 30 { uh_locked.pop_front(); }
                let m_d = dh_locked.iter().fold(1024.0f32, |a, &b| a.max(b));
                let m_u = uh_locked.iter().fold(1024.0f32, |a, &b| a.max(b));
                (format_bytes(t_d), format_bytes(t_u), cur_d, cur_u, m_d, m_u, m_d.max(m_u))
            };

            let h_weak = handle_clone.clone(); let s_loop = Arc::clone(&settings_for_loop_task);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = h_weak.upgrade() {
                    let pos = ui.window().position(); let mut s_locked = s_loop.lock().unwrap();
                    if s_locked.window_x != pos.x || s_locked.window_y != pos.y { s_locked.window_x = pos.x; s_locked.window_y = pos.y; save_settings(&s_locked); }
                    ui.set_cpu_usage(cpu_usage_avg); ui.set_mem_total(mem_total_str.into()); ui.set_mem_used(mem_used_str.into()); ui.set_mem_percent(mem_percent_val);
                    if let Some(t) = top_cpu { ui.set_top_cpu_processes(std::rc::Rc::new(slint::VecModel::from(t)).into()); }
                    if let Some(t) = top_mem { ui.set_top_mem_processes(std::rc::Rc::new(slint::VecModel::from(t)).into()); }
                    ui.set_net_down(net_down_str.into()); ui.set_net_up(net_up_str.into()); ui.set_net_down_percent((net_curr_down / net_max_down) * 100.0); ui.set_net_up_percent((net_curr_up / net_max_up) * 100.0); ui.set_net_max_label(format!("(Max: {})", format_bytes(net_overall_max as u64)).into());
                    if let Some(l) = g_list { ui.set_gpus(std::rc::Rc::new(slint::VecModel::from(l)).into()); }
                    if let Some(l) = d_list { ui.set_disks(std::rc::Rc::new(slint::VecModel::from(l)).into()); }
                    if let Some(l) = bt_list { ui.set_bt_devices(std::rc::Rc::new(slint::VecModel::from(l)).into()); }
                }
            });
        }
    });

    let menu_ch = MenuEvent::receiver(); let anim_h = window_handle.clone(); let bar_h_tray = bar_handle.clone(); let repo_c = reposition_bar.clone();
    let vis_tray = Arc::clone(&monitor_visible); let s_tray = Arc::clone(&settings_arc); let not_tray = Arc::clone(&notify_update); let clr_tray = clear_resources.clone();

    tokio::spawn(async move {
        while let Ok(ev) = menu_ch.recv() {
            if ev.id == quit_id { let _ = slint::invoke_from_event_loop(|| std::process::exit(0)); }
            else if ev.id == show_monitor_id {
                let h_weak = anim_h.clone(); let v_arc = Arc::clone(&vis_tray); let n_notify = Arc::clone(&not_tray);
                let _ = slint::invoke_from_event_loop(move || { if let Some(ui) = h_weak.upgrade() { ui.set_is_visible(true); v_arc.store(true, Ordering::Relaxed); n_notify.notify_one(); ui.show().unwrap(); apply_taskbar_hide(ui.window()); } });
            }
            else if ev.id == hide_monitor_id {
                let h_weak = anim_h.clone(); let v_arc = Arc::clone(&vis_tray); let clr_fn = clr_tray.clone();
                let _ = slint::invoke_from_event_loop(move || { if let Some(ui) = h_weak.upgrade() { ui.set_is_visible(false); v_arc.store(false, Ordering::Relaxed); clr_fn(); } });
            }
            else if ev.id == bar_visible_id {
                let h_weak = bar_h_tray.clone(); let sc_arc = Arc::clone(&s_tray);
                let _ = slint::invoke_from_event_loop(move || { if let Some(ui) = h_weak.upgrade() { let mut s_locked = sc_arc.lock().unwrap(); s_locked.main_bar_visible = !s_locked.main_bar_visible; save_settings(&s_locked); if s_locked.main_bar_visible { ui.show().unwrap(); apply_taskbar_hide(ui.window()); } else { ui.hide().unwrap(); } } });
            }
            else if ev.id == auto_hide_id {
                let h_weak = bar_h_tray.clone(); let sc_arc = Arc::clone(&s_tray);
                let _ = slint::invoke_from_event_loop(move || { if let Some(ui) = h_weak.upgrade() { let mut s_locked = sc_arc.lock().unwrap(); s_locked.main_bar_auto_hide = !s_locked.main_bar_auto_hide; save_settings(&s_locked); ui.set_auto_hide(s_locked.main_bar_auto_hide); } });
            }
            else if ev.id == pos_top_id || ev.id == pos_bottom_id || ev.id == pos_left_id || ev.id == pos_right_id {
                let np = if ev.id == pos_top_id { MainBarPosition::Top } else if ev.id == pos_bottom_id { MainBarPosition::Bottom } else if ev.id == pos_left_id { MainBarPosition::Left } else { MainBarPosition::Right };
                let h_weak = bar_h_tray.clone(); let rc_fn = repo_c.clone(); let sc_arc = Arc::clone(&s_tray);
                let _ = slint::invoke_from_event_loop(move || { let mut s_locked = sc_arc.lock().unwrap(); s_locked.main_bar_position = np.clone(); save_settings(&s_locked); if let Some(ui) = h_weak.upgrade() { ui.set_is_horizontal(np == MainBarPosition::Top || np == MainBarPosition::Bottom); rc_fn(&np); } });
            }
            else if ev.id == anim_id {
                let h_weak = anim_h.clone(); let sc_arc = Arc::clone(&s_tray);
                let _ = slint::invoke_from_event_loop(move || { if let Some(ui) = h_weak.upgrade() { let mut s_locked = sc_arc.lock().unwrap(); s_locked.animations_enabled = !s_locked.animations_enabled; save_settings(&s_locked); ui.set_animations_enabled(s_locked.animations_enabled); } });
            }
        }
    });

    main_window.show()?;
    #[cfg(target_os = "windows")]
    slint::invoke_from_event_loop({
        let mh_weak = main_window.as_weak(); let kh_weak = keeper_window.as_weak(); let bh_weak = main_bar.as_weak();
        move || { if let Some(ui) = mh_weak.upgrade() { apply_taskbar_hide(ui.window()); } if let Some(ui) = kh_weak.upgrade() { apply_taskbar_hide(ui.window()); } if let Some(ui) = bh_weak.upgrade() { apply_taskbar_hide(ui.window()); } }
    }).unwrap();

    slint::run_event_loop()?;
    Ok(())
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 { format!("{} B/s", bytes) } else if bytes < 1024 * 1024 { format!("{:.1} KB/s", bytes as f64 / 1024.0) } else { format!("{:.1} MB/s", bytes as f64 / (1024.0 * 1024.0)) }
}

fn format_mem(bytes: u64) -> String {
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 1.0 { format!("{:.1} GB", gb) } else { format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0)) }
}
