//! Serial/USB port detection.
//!
//! - Linux: reads sysfs directly (`/sys/class/tty`), no native dependency
//!   (no libudev/pkg-config).
//! - macOS / Windows: `serialport` crate (IOKit / SetupAPI), no extra native features.

use std::cmp::Ordering;

/// Estimated compatibility of the device with ESP32 flashing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compat {
    /// Espressif VID (0x303A): native USB/JTAG of newer ESP32 boards.
    Espressif,
    /// Very common USB-to-serial bridges on development boards.
    Bridge(&'static str),
    /// Other USB device with a serial interface.
    OtherUsb,
    /// Non-USB serial port (e.g. built-in UART).
    NotUsb,
}

impl Compat {
    pub fn from_vid(vid: u16) -> Self {
        match vid {
            0x303A => Compat::Espressif,
            0x10C4 => Compat::Bridge("CP210x"),
            0x1A86 => Compat::Bridge("CH340/CH9102"),
            0x0403 => Compat::Bridge("FTDI"),
            0x067B => Compat::Bridge("PL2303"),
            _ => Compat::OtherUsb,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Compat::Espressif => "ESP32 · Native USB",
            Compat::Bridge(_) => "Compatible",
            Compat::OtherUsb => "USB serial",
            Compat::NotUsb => "Serial (non-USB)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PortInfo {
    /// Full name used for flashing, e.g. `/dev/ttyACM0` or `COM3`.
    pub name: String,
    /// Short name shown in the UI, e.g. `ttyACM0` or `COM3`.
    pub label: String,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial: Option<String>,
    pub usb: bool,
}

impl PortInfo {
    pub fn compat(&self) -> Compat {
        match (self.usb, self.vid) {
            (true, Some(vid)) => Compat::from_vid(vid),
            _ => Compat::NotUsb,
        }
    }

    pub fn is_recommended(&self) -> bool {
        matches!(self.compat(), Compat::Espressif | Compat::Bridge(_))
    }

    /// Descriptive name: USB product, or manufacturer, or a generic label.
    pub fn title(&self) -> String {
        self.product
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| self.manufacturer.clone().filter(|s| !s.trim().is_empty()))
            .unwrap_or_else(|| "Serial port".to_string())
    }

    /// Detail line: VID:PID, manufacturer, serial number.
    pub fn details(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let (Some(v), Some(p)) = (self.vid, self.pid) {
            parts.push(format!("USB {v:04X}:{p:04X}"));
        }
        if let Some(m) = self.manufacturer.as_ref().filter(|s| !s.trim().is_empty()) {
            parts.push(m.clone());
        }
        if let Some(s) = self.serial.as_ref().filter(|s| !s.trim().is_empty()) {
            parts.push(format!("S/N {s}"));
        }
        if parts.is_empty() {
            parts.push("system serial port".into());
        }
        parts.join("  ·  ")
    }
}

fn rank(p: &PortInfo) -> u8 {
    match p.compat() {
        Compat::Espressif => 0,
        Compat::Bridge(_) => 1,
        Compat::OtherUsb => 2,
        Compat::NotUsb => 3,
    }
}

fn compare(a: &PortInfo, b: &PortInfo) -> Ordering {
    rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name))
}

#[cfg(target_os = "linux")]
pub fn scan() -> Result<Vec<PortInfo>, String> {
    use std::fs;
    use std::path::Path;

    let mut out = Vec::new();
    let tty_dir = Path::new("/sys/class/tty");
    let entries = fs::read_dir(tty_dir)
        .map_err(|e| format!("Could not read {}: {e}", tty_dir.display()))?;

    for entry in entries.flatten() {
        let sys_name = entry.file_name().to_string_lossy().to_string();
        let interesting = sys_name.starts_with("ttyACM")
            || sys_name.starts_with("ttyUSB")
            || sys_name.starts_with("ttyAMA")
            || sys_name.starts_with("ttyCH343")
            || sys_name.starts_with("ttyXRUSB");
        let maybe_legacy = sys_name.starts_with("ttyS") && !sys_name.starts_with("ttySAC");
        if !interesting && !maybe_legacy {
            continue;
        }

        // Only ttys backed by a physical device (excludes console, ptmx, tty0...).
        let Ok(dev_path) = fs::canonicalize(entry.path().join("device")) else {
            continue;
        };
        let usb = read_usb_info(&dev_path);
        // ttyS* without USB are almost always fictitious motherboard UARTs.
        if maybe_legacy && usb.is_none() {
            continue;
        }

        let name = format!("/dev/{sys_name}");
        if !Path::new(&name).exists() {
            continue;
        }
        let info = PortInfo {
            name,
            label: sys_name,
            vid: usb.as_ref().map(|u| u.vid),
            pid: usb.as_ref().map(|u| u.pid),
            manufacturer: usb.as_ref().and_then(|u| u.manufacturer.clone()),
            product: usb.as_ref().and_then(|u| u.product.clone()),
            serial: usb.as_ref().and_then(|u| u.serial.clone()),
            usb: usb.is_some(),
        };
        out.push(info);
    }
    out.sort_by(compare);
    Ok(out)
}

#[cfg(target_os = "linux")]
struct UsbInfo {
    vid: u16,
    pid: u16,
    manufacturer: Option<String>,
    product: Option<String>,
    serial: Option<String>,
}

/// Walks up from `/sys/class/tty/<tty>/device` to the USB device folder
/// (the one containing `idVendor`/`idProduct`) and reads its attributes.
#[cfg(target_os = "linux")]
fn read_usb_info(dev_path: &std::path::Path) -> Option<UsbInfo> {
    use std::fs;
    let read_attr = |dir: &std::path::Path, name: &str| -> Option<String> {
        let s = fs::read_to_string(dir.join(name)).ok()?;
        let s = s.trim().to_string();
        (!s.is_empty()).then_some(s)
    };
    // ttyACM: device -> USB interface; ttyUSB: device -> interface port.
    for dir in dev_path.ancestors().take(7) {
        let Some(vid_s) = read_attr(dir, "idVendor") else {
            continue;
        };
        let Ok(vid) = u16::from_str_radix(&vid_s, 16) else {
            continue;
        };
        let pid = read_attr(dir, "idProduct")
            .and_then(|s| u16::from_str_radix(&s, 16).ok())
            .unwrap_or(0);
        return Some(UsbInfo {
            vid,
            pid,
            manufacturer: read_attr(dir, "manufacturer"),
            product: read_attr(dir, "product"),
            serial: read_attr(dir, "serial"),
        });
    }
    None
}

#[cfg(not(target_os = "linux"))]
pub fn scan() -> Result<Vec<PortInfo>, String> {
    use serialport::{SerialPortType, UsbPortInfo};

    let ports = serialport::available_ports()
        .map_err(|e| format!("Port scan failed: {e}"))?;
    let mut out = Vec::new();
    for p in ports {
        let mut info = PortInfo {
            name: p.port_name.clone(),
            label: p
                .port_name
                .rsplit(|c| c == '/' || c == '\\')
                .next()
                .unwrap_or(&p.port_name)
                .to_string(),
            vid: None,
            pid: None,
            manufacturer: None,
            product: None,
            serial: None,
            usb: false,
        };
        if let SerialPortType::UsbPort(UsbPortInfo {
            vid,
            pid,
            serial_number,
            manufacturer,
            product,
        }) = p.port_type
        {
            info.vid = Some(vid);
            info.pid = Some(pid);
            info.serial = serial_number;
            info.manufacturer = manufacturer;
            info.product = product;
            info.usb = true;
        }
        out.push(info);
    }
    out.sort_by(compare);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_espressif_before_bridges() {
        let mk = |name: &str, vid: u16| PortInfo {
            name: name.into(),
            label: name.into(),
            vid: Some(vid),
            pid: Some(1),
            manufacturer: None,
            product: None,
            serial: None,
            usb: true,
        };
        let mut v = vec![mk("/dev/ttyUSB1", 0x10C4), mk("/dev/ttyACM0", 0x303A)];
        v.sort_by(compare);
        assert_eq!(v[0].name, "/dev/ttyACM0");
        assert_eq!(v[0].compat(), Compat::Espressif);
        assert_eq!(v[1].compat(), Compat::Bridge("CP210x"));
    }
}
