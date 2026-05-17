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
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            window_x: 100,
            window_y: 100,
            animations_enabled: true,
            main_bar_position: MainBarPosition::Bottom,
            main_bar_visible: true,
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

    export component KeeperWindow inherits Window {
        width: 1px; height: 1px; no-frame: true; background: transparent;
        always-on-top: true; x: -100px; y: -100px;
        title: "Keeper Window";
    }

    struct DiskInfo {
        name: string,
        mount: string,
        total: string,
        used: string,
        free: string,
        read_speed: string,
        write_speed: string,
        percent: float,
    }

    struct BTDeviceInfo {
        name: string,
        status: string,
        connected: bool,
    }

    struct ProcessInfo {
        name: string,
        usage: string,
    }

    struct GpuInfo {
        name: string,
        usage: float,
        mem_total: string,
        mem_used: string,
        mem_percent: float,
    }

    // グラフィカルなインジケーター用のコンポーネント
    component UsageBar inherits Rectangle {
        in property <float> progress: 0.0;
        in property <color> bar-color: #55ff55;
        
        height: 6px;
        background: rgba(255, 255, 255, 0.05);
        border-radius: 3px;
        
        // 境界線で立体感を出す
        border-width: 0.5px;
        border-color: rgba(255, 255, 255, 0.1);
        
        Rectangle {
            x: 0;
            width: parent.width * Math.min(1.0, Math.max(0.0, root.progress / 100.0));
            height: parent.height;
            background: @linear-gradient(90deg, root.bar-color.darker(20%) 0%, root.bar-color 100%);
            border-radius: 3px;
            
            animate width { duration: 400ms; easing: ease-out; }
            animate background { duration: 300ms; }
        }
    }

    export component MainBar inherits Window {
        in property <bool> is_horizontal: true;
        callback icon_clicked();
        callback show_context_menu();

        no-frame: true;
        background: transparent;
        always-on-top: true;
        width: is_horizontal ? 400px : 60px;
        height: is_horizontal ? 60px : 400px;

        Rectangle {
            width: 100%;
            height: 100%;
            background: @linear-gradient(135deg, rgba(40, 40, 50, 0.8) 0%, rgba(25, 25, 30, 0.9) 100%);
            border-radius: is_horizontal ? 15px : 15px;
            border-width: 1px;
            border-color: rgba(255, 255, 255, 0.1);

            TouchArea {
                pointer-event(event) => {
                    if (event.kind == PointerEventKind.down && event.button == PointerEventButton.right) {
                        root.show_context_menu();
                    }
                }
            }

            if is_horizontal : HorizontalLayout {
                padding: 10px;
                spacing: 15px;
                alignment: center;
                
                // アイコン（仮）
                Rectangle {
                    width: 40px; height: 40px;
                    background: touch_monitor.has-hover ? rgba(255, 255, 255, 0.2) : rgba(255, 255, 255, 0.1);
                    border-radius: 8px;
                    Text { text: "📊"; font-size: 20px; }
                    touch_monitor := TouchArea {
                        clicked => { root.icon_clicked(); }
                    }
                    animate background { duration: 150ms; }
                }
            }

            if !is_horizontal : VerticalLayout {
                padding: 10px;
                spacing: 15px;
                alignment: center;
                
                Rectangle {
                    width: 40px; height: 40px;
                    background: touch_monitor_v.has-hover ? rgba(255, 255, 255, 0.2) : rgba(255, 255, 255, 0.1);
                    border-radius: 8px;
                    Text { text: "📊"; font-size: 20px; }
                    touch_monitor_v := TouchArea {
                        clicked => { root.icon_clicked(); }
                    }
                    animate background { duration: 150ms; }
                }
            }
        }
    }

    export component AppWindow inherits Window {
        in property <float> cpu_usage: 0.0;
        in property <string> net_down: "0 KB/s";
        in property <string> net_up: "0 KB/s";
        in property <float> net_down_percent: 0.0;
        in property <float> net_up_percent: 0.0;
        in property <string> net_max_label: "Max: ---";
        in property <string> mem_total: "0 GB";
        in property <string> mem_used: "0 GB";
        in property <float> mem_percent: 0.0;
        in property <[DiskInfo]> disks: [];
        in property <[BTDeviceInfo]> bt_devices: [];
        in property <[GpuInfo]> gpus: [];
        in property <[ProcessInfo]> top_cpu_processes: [];
        in property <[ProcessInfo]> top_mem_processes: [];
        in property <bool> animations_enabled: true;
        
        in property <bool> is_visible: false;

        callback request_drag();
        callback show_context_menu();

        no-frame: true;
        background: transparent;
        always-on-top: true;
        width: main_panel.width;
        height: main_panel.height;
        title: "Resource Monitor";

        // メインパネル（背景）
        main_panel := Rectangle {
            width: 320px;
            height: layout.preferred-height + 30px;
            background: @linear-gradient(135deg, rgba(30, 30, 40, 0.9) 0%, rgba(20, 20, 25, 0.95) 100%);
            border-radius: 20px;
            border-width: 1px;
            border-color: rgba(255, 255, 255, 0.08);
            clip: false;

            opacity: root.is_visible ? 1.0 : 0.0;
            y: root.is_visible ? 0px : 20px;
            animate opacity { duration: 250ms; easing: ease-in-out; }
            animate y { duration: 250ms; easing: ease-out; }

            // ドラッグ用および右クリックメニュー用
            TouchArea {
                width: 100%;
                height: 100%;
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
                padding: 20px;
                spacing: 12px;
                alignment: start;

                Text {
                    text: "System Monitor";
                    font-size: 16px;
                    color: #ffffff;
                    font-weight: 800;
                    horizontal-alignment: center;
                }

                // CPUセクション
                HorizontalLayout {
                    alignment: center;
                    cpu_rect := Rectangle {
                        width: (cpu_touch.has-hover && root.animations_enabled) ? 290px : 260px;
                        height: (cpu_touch.has-hover && root.animations_enabled) ? 85px : 45px;
                        background: (cpu_touch.has-hover && root.animations_enabled) ? rgba(255, 255, 255, 0.12) : transparent;
                        border-radius: 8px;
                        animate width, height, background { duration: 150ms; easing: ease-out; }

                        VerticalBox {
                            alignment: center;
                            spacing: 4px;
                            HorizontalBox {
                                padding: 0;
                                Text { text: "CPU"; color: #aaaaaa; font-size: 12px; }
                                Rectangle { horizontal-stretch: 1; }
                                Text { 
                                    text: Math.round(root.cpu_usage) + "%"; 
                                    color: root.cpu_usage > 80.0 ? #ff5555 : #55ff55;
                                    font-size: 12px;
                                    font-weight: 700;
                                }
                            }
                            UsageBar { 
                                progress: root.cpu_usage;
                                bar-color: root.cpu_usage > 80.0 ? #ff5555 : #55ff55;
                            }
                            
                            // 上位プロセス表示 (ホバー時のみ)
                            if (cpu_touch.has-hover && root.animations_enabled) : VerticalLayout {
                                spacing: 2px;
                                for proc[i] in root.top_cpu_processes : HorizontalLayout {
                                    Text { text: proc.name; color: #cccccc; font-size: 9px; }
                                    Rectangle { horizontal-stretch: 1; }
                                    Text { text: proc.usage; color: #88ff88; font-size: 9px; }
                                }
                            }
                        }
                        cpu_touch := TouchArea { enabled: root.animations_enabled; }
                    }
                }

                // GPUセクション
                for gpu[i] in root.gpus : HorizontalLayout {
                    alignment: center;
                    gpu_rect := Rectangle {
                        width: (gpu_touch.has-hover && root.animations_enabled) ? 290px : 260px;
                        height: (gpu_touch.has-hover && root.animations_enabled) ? 75px : 65px;
                        background: (gpu_touch.has-hover && root.animations_enabled) ? rgba(255, 255, 255, 0.12) : transparent;
                        border-radius: 8px;
                        animate width, height, background { duration: 150ms; easing: ease-out; }

                        VerticalBox {
                            alignment: center;
                            spacing: 4px;
                            HorizontalBox {
                                padding: 0;
                                Text { text: "GPU " + gpu.name; color: #aaaaaa; font-size: 11px; }
                                Rectangle { horizontal-stretch: 1; }
                                Text { 
                                    text: Math.round(gpu.usage) + "%"; 
                                    color: gpu.usage > 80.0 ? #ff5555 : #cc88ff;
                                    font-size: 12px;
                                    font-weight: 700;
                                }
                            }
                            UsageBar { 
                                progress: gpu.usage;
                                bar-color: gpu.usage > 80.0 ? #ff5555 : #cc88ff;
                            }
                            HorizontalBox {
                                padding: 0;
                                Text { text: "VRAM"; color: #888888; font-size: 10px; }
                                Rectangle { horizontal-stretch: 1; }
                                Text { 
                                    text: gpu.mem_used + " / " + gpu.mem_total;
                                    color: #aaaaaa;
                                    font-size: 10px;
                                }
                            }
                            UsageBar { 
                                progress: gpu.mem_percent;
                                bar-color: #8844ff;
                            }
                        }
                        gpu_touch := TouchArea { enabled: root.animations_enabled; }
                    }
                }

                // メモリセクション
                HorizontalLayout {
                    alignment: center;
                    mem_rect := Rectangle {
                        width: (mem_touch.has-hover && root.animations_enabled) ? 290px : 260px;
                        height: (mem_touch.has-hover && root.animations_enabled) ? 85px : 45px;
                        background: (mem_touch.has-hover && root.animations_enabled) ? rgba(255, 255, 255, 0.12) : transparent;
                        border-radius: 8px;
                        animate width, height, background { duration: 150ms; easing: ease-out; }

                        VerticalBox {
                            alignment: center;
                            spacing: 4px;
                            HorizontalBox {
                                padding: 0;
                                Text { text: "MEM"; color: #aaaaaa; font-size: 12px; }
                                Rectangle { horizontal-stretch: 1; }
                                Text { 
                                    text: root.mem_used + " / " + root.mem_total;
                                    color: #cccccc;
                                    font-size: 11px;
                                }
                                Text { 
                                    text: " " + Math.round(root.mem_percent) + "%";
                                    color: root.mem_percent > 80.0 ? #ff5555 : #aaaaff;
                                    font-size: 12px;
                                    font-weight: 700;
                                }
                            }
                            UsageBar { 
                                progress: root.mem_percent;
                                bar-color: root.mem_percent > 80.0 ? #ff5555 : #aaaaff;
                            }

                            // 上位プロセス表示 (ホバー時のみ)
                            if (mem_touch.has-hover && root.animations_enabled) : VerticalLayout {
                                spacing: 2px;
                                for proc[i] in root.top_mem_processes : HorizontalLayout {
                                    Text { text: proc.name; color: #cccccc; font-size: 9px; }
                                    Rectangle { horizontal-stretch: 1; }
                                    Text { text: proc.usage; color: #aaaaff; font-size: 9px; }
                                }
                            }
                        }
                        mem_touch := TouchArea { enabled: root.animations_enabled; }
                    }
                }

                // ネットワークセクション
                HorizontalLayout {
                    alignment: center;
                    net_rect := Rectangle {
                        width: (net_touch.has-hover && root.animations_enabled) ? 290px : 260px;
                        height: (net_touch.has-hover && root.animations_enabled) ? 75px : 65px;
                        background: (net_touch.has-hover && root.animations_enabled) ? rgba(255, 255, 255, 0.12) : transparent;
                        border-radius: 8px;
                        animate width, height, background { duration: 150ms; easing: ease-out; }

                        VerticalBox {
                            alignment: center;
                            spacing: 4px;
                            HorizontalBox {
                                padding: 0;
                                Text { text: "NET " + root.net_max_label; color: #aaaaaa; font-size: 10px; }
                                Rectangle { horizontal-stretch: 1; }
                                Text { 
                                    text: "↓ " + root.net_down + "  ↑ " + root.net_up;
                                    color: #cccccc;
                                    font-size: 11px;
                                }
                            }
                            // ダウンロードバー（中央から広がる）
                            UsageBar { 
                                progress: root.net_down_percent;
                                bar-color: #55aaff;
                            }
                            // アップロードバー（中央から広がる）
                            UsageBar { 
                                progress: root.net_up_percent;
                                bar-color: #ffaa55;
                            }
                        }
                        net_touch := TouchArea { enabled: root.animations_enabled; }
                        }
                        }

                // ディスクセクション
                for disk[i] in root.disks : HorizontalLayout {
                    alignment: center;
                    disk_rect := Rectangle {
                        width: (disk_touch.has-hover && root.animations_enabled) ? 290px : 260px;
                        height: (disk_touch.has-hover && root.animations_enabled) ? 75px : 65px;
                        background: (disk_touch.has-hover && root.animations_enabled) ? rgba(255, 255, 255, 0.12) : transparent;
                        border-radius: 8px;
                        animate width, height, background { duration: 150ms; easing: ease-out; }

                        VerticalBox {
                            alignment: center;
                            spacing: 4px;
                            HorizontalBox {
                                padding: 0;
                                Text { text: "DISK " + disk.mount; color: #ffffff; font-size: 11px; font-weight: 700; }
                                Rectangle { horizontal-stretch: 1; }
                                Text { 
                                    text: Math.round(disk.percent) + "%";
                                    color: disk.percent > 90.0 ? #ff5555 : #55ffff;
                                    font-size: 11px;
                                    font-weight: 800;
                                }
                            }
                            HorizontalBox {
                                padding: 0;
                                spacing: 4px;
                                Text { 
                                    text: "Free: " + disk.free;
                                    color: disk.percent > 90.0 ? #ff5555 : #55ff55;
                                    font-size: 9px;
                                    font-weight: 700;
                                }
                                Text { 
                                    text: "(" + disk.used + " / " + disk.total + ")";
                                    color: #aaaaaa;
                                    font-size: 9px;
                                }
                                Rectangle { horizontal-stretch: 1; }
                                Text { 
                                    text: "↓ " + disk.read_speed;
                                    color: #55aaff;
                                    font-size: 9px;
                                }
                                Text { 
                                    text: " ↑ " + disk.write_speed;
                                    color: #ffaa55;
                                    font-size: 9px;
                                }
                            }
                            UsageBar { 
                                progress: disk.percent;
                                bar-color: disk.percent > 90.0 ? #ff5555 : #55ffff;
                            }
                        }
                        disk_touch := TouchArea { enabled: root.animations_enabled; }
                    }
                }
                    // Bluetoothセクション
                    if (root.bt-devices.length > 0) : Text {
                    text: "Bluetooth Devices";
                    font-size: 10px;
                    color: #888888;
                    horizontal-alignment: center;
                    }

                    for device[i] in root.bt-devices : HorizontalLayout {
                    alignment: center;
                    bt_rect := Rectangle {
                        width: (bt_touch.has-hover && root.animations_enabled) ? 290px : 260px;
                        height: (bt_touch.has-hover && root.animations_enabled) ? 40px : 32px;
                        background: (bt_touch.has-hover && root.animations_enabled) ? rgba(255, 255, 255, 0.12) : transparent;
                        border-radius: 8px;
                        animate width, height, background { duration: 150ms; easing: ease-out; }

                        HorizontalLayout {
                            padding-left: 10px;
                            padding-right: 10px;
                            spacing: 8px;
                            alignment: center;

                            Rectangle {
                                width: 8px;
                                height: 8px;
                                border-radius: 4px;
                                background: device.connected ? #55ff55 : #ff5555;
                                y: (parent.height - self.height) / 2;
                            }

                            Text {
                                text: device.name;
                                color: #ffffff;
                                font-size: 11px;
                                vertical-alignment: center;
                            }

                            Rectangle { horizontal-stretch: 1; }

                            Text {
                                text: device.status;
                                color: device.connected ? #aaaaaa : #666666;
                                font-size: 10px;
                                vertical-alignment: center;
                            }
                        }
                        bt_touch := TouchArea { enabled: root.animations_enabled; }
                    }
                    }
                    }
                    }
                    }
                    }

#[cfg(target_os = "windows")]
fn apply_taskbar_hide(window: &slint::Window) {
    window.with_winit_window(|winit_win: &winit::window::Window| {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = winit_win.window_handle() {
            if let RawWindowHandle::Win32(h) = handle.as_raw() {
                let hwnd = HWND(h.hwnd.get() as *mut _);
                unsafe {
                    let mut style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                    style &= !(WS_EX_APPWINDOW.0 as isize);
                    style |= WS_EX_TOOLWINDOW.0 as isize;
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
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
    
    // "C:\" -> "\\\\.\\C:"
    let drive = mount_point.trim_end_matches('\\');
    let path = HSTRING::from(format!("\\\\.\\{}", drive));
    
    unsafe {
        let handle = CreateFileW(
            &path,
            0, // Access
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        ).ok()?;
        
        let mut perf = DISK_PERFORMANCE::default();
        let mut bytes_returned = 0;
        
        let result = DeviceIoControl(
            handle,
            IOCTL_DISK_PERFORMANCE,
            None,
            0,
            Some(&mut perf as *mut _ as *mut _),
            std::mem::size_of::<DISK_PERFORMANCE>() as u32,
            Some(&mut bytes_returned),
            None,
        );
        
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        
        if result.is_ok() {
            // BytesRead, BytesWritten を返す
            Some((perf.BytesRead as u64, perf.BytesWritten as u64))
        } else {
            None
        }
    }
}

async fn get_bluetooth_devices() -> Vec<BTDeviceInfo> {
    let mut results = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();

    // 1. Classic Bluetooth デバイスのスキャン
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
                                
                                results.push(BTDeviceInfo {
                                    name: name.into(),
                                    status: (if is_connected { "Connected" } else { "Paired" }).into(),
                                    connected: is_connected,
                                });
                                seen_ids.insert(id_str);
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Bluetooth LE デバイスのスキャン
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
                                
                                results.push(BTDeviceInfo {
                                    name: name.into(),
                                    status: (if is_connected { "Connected" } else { "Paired" }).into(),
                                    connected: is_connected,
                                });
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
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let _guard = rt.enter();

    let settings = load_settings();
    let settings_arc = Arc::new(Mutex::new(settings.clone()));

    let keeper_window = KeeperWindow::new()?;
    keeper_window.show()?;

    let main_window = AppWindow::new()?;
    main_window.set_animations_enabled(settings.animations_enabled);
    main_window.set_is_visible(false);

    let main_bar = MainBar::new()?;
    main_bar.set_is_horizontal(settings.main_bar_position == MainBarPosition::Top || settings.main_bar_position == MainBarPosition::Bottom);

    let window_handle = main_window.as_weak();
    let bar_handle = main_bar.as_weak();
    let monitor_visible = Arc::new(AtomicBool::new(false));

    // MainBarのアイコンクリック
    main_bar.on_icon_clicked({
        let handle = window_handle.clone();
        let visible_clone = Arc::clone(&monitor_visible);
        move || {
            if let Some(ui) = handle.upgrade() {
                let current = ui.get_is_visible();
                let next = !current;
                ui.set_is_visible(next);
                visible_clone.store(next, Ordering::Relaxed);
            }
        }
    });

    main_window.on_request_drag({
        let handle = window_handle.clone();
        move || {
            if let Some(ui) = handle.upgrade() {
                ui.window().with_winit_window(|winit_win: &winit::window::Window| {
                    let _ = winit_win.drag_window();
                });
            }
        }
    });

    // トレイメニューの設定
    let tray_menu = Menu::new();
    let show_monitor_item = MenuItem::new("Show Monitor", true, None);
    let hide_monitor_item = MenuItem::new("Hide Monitor", true, None);
    let bar_visible_item = MenuItem::new("Main Bar Visible", true, None);
    let pos_menu = Menu::new();
    let pos_top = MenuItem::new("Top", true, None);
    let pos_bottom = MenuItem::new("Bottom", true, None);
    let pos_left = MenuItem::new("Left", true, None);
    let pos_right = MenuItem::new("Right", true, None);
    pos_menu.append(&pos_top)?;
    pos_menu.append(&pos_bottom)?;
    pos_menu.append(&pos_left)?;
    pos_menu.append(&pos_right)?;
    let pos_submenu = muda::Submenu::new("Main Bar Position", true);
    pos_submenu.append(&pos_top)?;
    pos_submenu.append(&pos_bottom)?;
    pos_submenu.append(&pos_left)?;
    pos_submenu.append(&pos_right)?;

    let anim_item = MenuItem::new("Animations", true, None);
    let quit_item = MenuItem::new("Quit", true, None);

    let show_monitor_id = show_monitor_item.id().clone();
    let hide_monitor_id = hide_monitor_item.id().clone();
    let bar_visible_id = bar_visible_item.id().clone();
    let pos_top_id = pos_top.id().clone();
    let pos_bottom_id = pos_bottom.id().clone();
    let pos_left_id = pos_left.id().clone();
    let pos_right_id = pos_right.id().clone();
    let anim_id = anim_item.id().clone();
    let quit_id = quit_item.id().clone();

    tray_menu.append(&show_monitor_item)?;
    tray_menu.append(&hide_monitor_item)?;
    tray_menu.append(&PredefinedMenuItem::separator())?;
    tray_menu.append(&bar_visible_item)?;
    tray_menu.append(&pos_submenu)?;
    tray_menu.append(&PredefinedMenuItem::separator())?;
    tray_menu.append(&anim_item)?;
    tray_menu.append(&quit_item)?;

    let context_menu = tray_menu.clone();
    let show_context = move |winit_win: &winit::window::Window| {
        #[cfg(target_os = "windows")]
        {
            if let Ok(handle) = winit_win.window_handle() {
                if let RawWindowHandle::Win32(h) = handle.as_raw() {
                    unsafe {
                        context_menu.show_context_menu_for_hwnd(h.hwnd.get(), None);
                    }
                }
            }
        }
    };

    main_window.on_show_context_menu({
        let handle = window_handle.clone();
        let show_fn = show_context.clone();
        move || {
            if let Some(ui) = handle.upgrade() {
                ui.window().with_winit_window(|winit_win| show_fn(winit_win));
            }
        }
    });

    main_bar.on_show_context_menu({
        let handle = bar_handle.clone();
        let show_fn = show_context.clone();
        move || {
            if let Some(ui) = handle.upgrade() {
                ui.window().with_winit_window(|winit_win| show_fn(winit_win));
            }
        }
    });

    // ウィンドウ配置の更新関数
    let reposition_bar = {
        let bar_weak = bar_handle.clone();
        move |pos: &MainBarPosition| {
            if let Some(bar) = bar_weak.upgrade() {
                bar.window().with_winit_window(|winit_win| {
                    if let Some(monitor) = winit_win.primary_monitor() {
                        let scale = winit_win.scale_factor();
                        let m_size = monitor.size();
                        let m_pos = monitor.position();
                        
                        // Slintの論理サイズから物理サイズを計算
                        let (l_width, l_height) = if *pos == MainBarPosition::Top || *pos == MainBarPosition::Bottom {
                            (400.0, 60.0)
                        } else {
                            (60.0, 400.0)
                        };
                        
                        let p_width = (l_width * scale) as i32;
                        let p_height = (l_height * scale) as i32;
                        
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
        main_bar.show()?;
        let pos = settings.main_bar_position.clone();
        let reposition = reposition_bar.clone();
        slint::invoke_from_event_loop(move || {
            reposition(&pos);
        })?;
    }

    // sysinfo の初期化 ... (既存の更新ロジックが続く)
    let mut sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::everything())
            .with_memory(sysinfo::MemoryRefreshKind::everything())
            .with_processes(sysinfo::ProcessRefreshKind::everything()),
    );
    let networks = Networks::new_with_refreshed_list();
    let mut disks = Disks::new_with_refreshed_list();
    let mut components = sysinfo::Components::new_with_refreshed_list();

    sys.refresh_cpu_usage();
    sys.refresh_memory();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    disks.refresh(true);
    components.refresh(true);

    rt.block_on(async { tokio::time::sleep(Duration::from_millis(500)).await });
    sys.refresh_cpu_usage();

    let sys_arc = Arc::new(Mutex::new(sys));
    let net_arc = Arc::new(Mutex::new(networks));
    let comp_arc = Arc::new(Mutex::new(components));

    let mut down_history = VecDeque::from(vec![0.0; 30]);
    let mut up_history = VecDeque::from(vec![0.0; 30]);
    let mut disk_io_history: std::collections::HashMap<String, (u64, u64)> = std::collections::HashMap::new();

    let _tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_tooltip("System Dock")
        .build()?;

    let sys_clone = Arc::clone(&sys_arc);
    let net_clone = Arc::clone(&net_arc);
    let comp_clone = Arc::clone(&comp_arc);
    let mut disks_monitor = disks;
    let handle_clone = window_handle.clone();
    let visible_for_loop = Arc::clone(&monitor_visible);
    let settings_for_loop_task = Arc::clone(&settings_arc);

    // 更新タスク (既存のループ)
    tokio::spawn(async move {
        let mut loop_counter: u64 = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            
            // 非表示時は更新をスキップしてリソース消費を抑える
            if !visible_for_loop.load(Ordering::Relaxed) {
                continue;
            }

            loop_counter += 1;

            let (cpu_usage, mem_total, mem_used, mem_percent) = {
                let mut sys = sys_clone.lock().unwrap();
                sys.refresh_cpu_usage();
                sys.refresh_memory();
                let cpus = sys.cpus();
                let cpu_avg = if cpus.is_empty() { 0.0 } else { cpus.iter().map(|c| c.cpu_usage()).sum::<f32>() / cpus.len() as f32 };
                let total = sys.total_memory();
                let used = sys.used_memory();
                let percent = (used as f32 / total as f32) * 100.0;
                (cpu_avg, format_mem(total), format_mem(used), percent)
            };

            let mut top_cpu = None;
            let mut top_mem = None;
            if loop_counter % 3 == 0 {
                let mut sys = sys_clone.lock().unwrap();
                sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
                let mut processes: Vec<_> = sys.processes().values().collect();
                processes.sort_by(|a, b| b.cpu_usage().partial_cmp(&a.cpu_usage()).unwrap_or(std::cmp::Ordering::Equal));
                top_cpu = Some(processes.iter().take(3).map(|p| ProcessInfo { name: p.name().to_string_lossy().to_string().into(), usage: format!("{:.1}%", p.cpu_usage()).into() }).collect::<Vec<_>>());
                processes.sort_by(|a, b| b.memory().cmp(&a.memory()));
                top_mem = Some(processes.iter().take(3).map(|p| ProcessInfo { name: p.name().to_string_lossy().to_string().into(), usage: format_mem(p.memory()).into() }).collect::<Vec<_>>());
            }

            let mut gpu_list = None;
            let mut disk_list = None;
            if loop_counter % 5 == 0 {
                let mut gpus = Vec::new();
                {
                    let mut components = comp_clone.lock().unwrap();
                    components.refresh(true);
                    for component in components.iter() {
                        let label = component.label();
                        let lower_label = label.to_lowercase();
                        if lower_label.contains("gpu") || lower_label.contains("nvidia") || lower_label.contains("amd") || lower_label.contains("intel") || lower_label.contains("graphics") {
                            gpus.push(GpuInfo { name: label.into(), usage: 0.0, mem_total: "---".into(), mem_used: "---".into(), mem_percent: 0.0 });
                        }
                    }
                }
                if gpus.is_empty() {
                    #[cfg(target_os = "windows")]
                    {
                        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory, IDXGIFactory};
                        if let Ok(factory) = unsafe { CreateDXGIFactory::<IDXGIFactory>() } {
                            if let Ok(adapter) = unsafe { factory.EnumAdapters(0) } {
                                if let Ok(desc) = unsafe { adapter.GetDesc() } {
                                    let name = String::from_utf16_lossy(&desc.Description).trim_matches(char::from(0)).trim().to_string();
                                    if !name.contains("Microsoft Basic Render") {
                                        gpus.push(GpuInfo { name: name.into(), usage: 0.0, mem_total: format_mem(desc.DedicatedVideoMemory as u64).into(), mem_used: "---".into(), mem_percent: 0.0 });
                                    }
                                }
                            }
                        }
                    }
                }
                gpu_list = Some(gpus);

                disks_monitor.refresh(true);
                disk_list = Some(disks_monitor.iter().map(|d| {
                    let total = d.total_space();
                    let available = d.available_space();
                    let used = total - available;
                    let mount = d.mount_point().to_string_lossy().to_string();
                    let (mut read_speed, mut write_speed) = (0, 0);
                    #[cfg(target_os = "windows")]
                    if let Some((curr_read, curr_write)) = get_disk_io_stats(&mount) {
                        if let Some(&(prev_read, prev_write)) = disk_io_history.get(&mount) {
                            read_speed = curr_read.saturating_sub(prev_read);
                            write_speed = curr_write.saturating_sub(prev_write);
                        }
                        disk_io_history.insert(mount.clone(), (curr_read, curr_write));
                    }
                    DiskInfo { name: d.name().to_string_lossy().to_string().into(), mount: mount.into(), total: format_mem(total).into(), used: format_mem(used).into(), free: format_mem(available).into(), read_speed: format_bytes(read_speed).into(), write_speed: format_bytes(write_speed).into(), percent: (used as f32 / total as f32) * 100.0 }
                }).collect::<Vec<_>>());
            }

            let mut bt_list = None;
            if loop_counter % 10 == 0 { bt_list = Some(get_bluetooth_devices().await); }

            let (down_str, up_str, current_down, current_up) = {
                let mut nets = net_clone.lock().unwrap();
                nets.refresh(true);
                let (mut total_down, mut total_up) = (0, 0);
                for (_, data) in nets.iter() { total_down += data.received(); total_up += data.transmitted(); }
                (format_bytes(total_down), format_bytes(total_up), total_down as f32, total_up as f32)
            };

            down_history.push_back(current_down); if down_history.len() > 30 { down_history.pop_front(); }
            up_history.push_back(current_up); if up_history.len() > 30 { up_history.pop_front(); }
            let max_down = down_history.iter().fold(1024.0f32, |a, &b| a.max(b));
            let max_up = up_history.iter().fold(1024.0f32, |a, &b| a.max(b));
            let overall_max = max_down.max(max_up);

            let handle = handle_clone.clone();
            let settings_for_loop = Arc::clone(&settings_for_loop_task);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = handle.upgrade() {
                    let pos = ui.window().position();
                    let mut settings = settings_for_loop.lock().unwrap();
                    if settings.window_x != pos.x || settings.window_y != pos.y {
                        settings.window_x = pos.x; settings.window_y = pos.y; save_settings(&settings);
                    }
                    ui.set_cpu_usage(cpu_usage); ui.set_mem_total(mem_total.into()); ui.set_mem_used(mem_used.into()); ui.set_mem_percent(mem_percent);
                    if let Some(top) = top_cpu { ui.set_top_cpu_processes(std::rc::Rc::new(slint::VecModel::from(top)).into()); }
                    if let Some(top) = top_mem { ui.set_top_mem_processes(std::rc::Rc::new(slint::VecModel::from(top)).into()); }
                    ui.set_net_down(down_str.into()); ui.set_net_up(up_str.into()); ui.set_net_down_percent((current_down / max_down) * 100.0); ui.set_net_up_percent((current_up / max_up) * 100.0); ui.set_net_max_label(format!("(Max: {})", format_bytes(overall_max as u64)).into());
                    if let Some(list) = gpu_list { ui.set_gpus(std::rc::Rc::new(slint::VecModel::from(list)).into()); }
                    if let Some(list) = disk_list { ui.set_disks(std::rc::Rc::new(slint::VecModel::from(list)).into()); }
                    if let Some(list) = bt_list { ui.set_bt_devices(std::rc::Rc::new(slint::VecModel::from(list)).into()); }
                }
            });
        }
    });

    // トレイイベント処理
    let menu_channel = MenuEvent::receiver();
    let anim_handle = window_handle.clone();
    let bar_handle_tray = bar_handle.clone();
    let reposition_clone = reposition_bar.clone();
    let visible_for_tray = Arc::clone(&monitor_visible);
    let settings_for_tray = Arc::clone(&settings_arc);

    tokio::spawn(async move {
        while let Ok(event) = menu_channel.recv() {
            if event.id == quit_id {
                let _ = slint::invoke_from_event_loop(|| std::process::exit(0));
            } else if event.id == show_monitor_id {
                let handle = anim_handle.clone();
                let v = Arc::clone(&visible_for_tray);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = handle.upgrade() { 
                        ui.set_is_visible(true); 
                        v.store(true, Ordering::Relaxed);
                        ui.show().unwrap(); 
                        apply_taskbar_hide(ui.window()); 
                    }
                });
            } else if event.id == hide_monitor_id {
                let handle = anim_handle.clone();
                let v = Arc::clone(&visible_for_tray);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = handle.upgrade() { 
                        ui.set_is_visible(false); 
                        v.store(false, Ordering::Relaxed);
                    }
                });
            } else if event.id == bar_visible_id {
                let handle = bar_handle_tray.clone();
                let s_clone = Arc::clone(&settings_for_tray);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = handle.upgrade() {
                        let mut s = s_clone.lock().unwrap();
                        s.main_bar_visible = !s.main_bar_visible;
                        save_settings(&s);
                        if s.main_bar_visible { ui.show().unwrap(); apply_taskbar_hide(ui.window()); } else { ui.hide().unwrap(); }
                    }
                });
            } else if event.id == pos_top_id || event.id == pos_bottom_id || event.id == pos_left_id || event.id == pos_right_id {
                let new_pos = if event.id == pos_top_id { MainBarPosition::Top }
                    else if event.id == pos_bottom_id { MainBarPosition::Bottom }
                    else if event.id == pos_left_id { MainBarPosition::Left }
                    else { MainBarPosition::Right };

                let handle = bar_handle_tray.clone();
                let reposition = reposition_clone.clone();
                let s_clone = Arc::clone(&settings_for_tray);
                let _ = slint::invoke_from_event_loop(move || {
                    let mut s = s_clone.lock().unwrap();
                    s.main_bar_position = new_pos.clone();
                    save_settings(&s);
                    if let Some(ui) = handle.upgrade() {
                        ui.set_is_horizontal(new_pos == MainBarPosition::Top || new_pos == MainBarPosition::Bottom);
                        reposition(&new_pos);
                    }
                });
            } else if event.id == anim_id {
                let handle = anim_handle.clone();
                let s_clone = Arc::clone(&settings_for_tray);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = handle.upgrade() {
                        let mut s = s_clone.lock().unwrap();
                        s.animations_enabled = !s.animations_enabled;
                        save_settings(&s);
                        ui.set_animations_enabled(s.animations_enabled);
                    }
                });
            }
        }
    });

    main_window.show()?;
    #[cfg(target_os = "windows")]
    slint::invoke_from_event_loop({
        let main_h = main_window.as_weak();
        let keeper_h = keeper_window.as_weak();
        let bar_h = main_bar.as_weak();
        move || {
            if let Some(ui) = main_h.upgrade() { apply_taskbar_hide(ui.window()); }
            if let Some(ui) = keeper_h.upgrade() { apply_taskbar_hide(ui.window()); }
            if let Some(ui) = bar_h.upgrade() { apply_taskbar_hide(ui.window()); }
        }
    }).unwrap();

    slint::run_event_loop()?;
    Ok(())
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B/s", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB/s", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB/s", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn format_mem(bytes: u64) -> String {
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 1.0 {
        format!("{:.1} GB", gb)
    } else {
        format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
