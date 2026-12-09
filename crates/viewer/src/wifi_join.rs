//! Join the current network first; OS Wi-Fi changes are an explicit fallback only.
use crate::qr_pairing::Pairing;
#[cfg(not(target_os = "android"))]
use crate::qr_pairing::Wifi;
#[cfg(not(target_os = "android"))]
use anyhow::{Result, ensure};
#[cfg(not(target_family = "wasm"))]
pub fn reachable(pairing: &Pairing) -> bool {
    use std::net::ToSocketAddrs;
    let Some(address) = pairing
        .native
        .as_deref()
        .and_then(|v| v.strip_prefix("tcp/"))
    else {
        return false;
    };
    address
        .to_socket_addrs()
        .ok()
        .into_iter()
        .flatten()
        .take(4)
        .any(|address| {
            std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_secs(2))
                .is_ok()
        })
}
#[cfg(windows)]
pub fn connect(wifi: &Wifi) -> Result<()> {
    use windows::{
        Win32::{Foundation::HANDLE, NetworkManagement::WiFi::*},
        core::PCWSTR,
    };
    wifi.validate()?;
    struct Client(HANDLE);
    impl Drop for Client {
        fn drop(&mut self) {
            unsafe {
                WlanCloseHandle(self.0, None);
            }
        }
    }
    fn check(code: u32) -> Result<()> {
        ensure!(
            code == 0,
            "Windows could not join this hotspot (error {code}). Check Wi-Fi permissions and settings."
        );
        Ok(())
    }
    unsafe {
        let mut handle = HANDLE::default();
        let mut version = 0;
        check(WlanOpenHandle(2, None, &mut version, &mut handle))?;
        let client = Client(handle);
        let mut list = std::ptr::null_mut();
        check(WlanEnumInterfaces(client.0, None, &mut list))?;
        ensure!(!list.is_null(), "No Wi-Fi adapter found");
        let count = (*list).dwNumberOfItems as usize;
        let interface = if count > 0 && count < 64 {
            Some((*list).InterfaceInfo[0].InterfaceGuid)
        } else {
            None
        };
        WlanFreeMemory(list.cast());
        let interface = interface.ok_or_else(|| anyhow::anyhow!("No Wi-Fi adapter found"))?;
        let xml = profile_xml(wifi)?;
        let wide = xml.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let parameters = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_temporary_profile,
            strProfile: PCWSTR(wide.as_ptr()),
            dot11BssType: dot11_BSS_type_infrastructure,
            ..Default::default()
        };
        check(WlanConnect(client.0, &interface, &parameters, None))?;
    }
    Ok(())
}
#[cfg(any(windows, test))]
fn profile_xml(wifi: &Wifi) -> Result<String> {
    wifi.validate()?;
    let hex = wifi
        .ssid
        .as_bytes()
        .iter()
        .map(|v| format!("{v:02X}"))
        .collect::<String>();
    let escape = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('\"', "&quot;")
            .replace('\'', "&apos;")
    };
    let (auth, encryption) = match wifi.security.as_str() {
        "open" => ("open", "none"),
        "wpa3" => ("WPA3SAE", "AES"),
        _ => ("WPA2PSK", "AES"),
    };
    let key = if wifi.security == "open" {
        String::new()
    } else {
        format!(
            "<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            escape(&wifi.password)
        )
    };
    Ok(format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>Visible Dave temporary hotspot</name><SSIDConfig><SSID><hex>{hex}</hex></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>manual</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{encryption}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"
    ))
}
#[cfg(target_os = "macos")]
pub fn connect(wifi: &Wifi) -> Result<()> {
    wifi.validate()?;
    let output = std::process::Command::new("/usr/sbin/networksetup")
        .arg("-listallhardwareports")
        .output()?;
    let ports = String::from_utf8_lossy(&output.stdout);
    let mut wifi_port = false;
    let mut device = None;
    for line in ports.lines() {
        if line.starts_with("Hardware Port:") {
            wifi_port = line.contains("Wi-Fi") || line.contains("AirPort");
        } else if wifi_port {
            if let Some(value) = line.strip_prefix("Device: ") {
                device = Some(value.trim().to_owned());
                break;
            }
        }
    }
    let device = device.ok_or_else(|| anyhow::anyhow!("No Wi-Fi adapter found"))?;
    let mut command = std::process::Command::new("/usr/sbin/networksetup");
    command.args(["-setairportnetwork", &device, &wifi.ssid]);
    if wifi.security != "open" {
        command.arg(&wifi.password);
    }
    let result = command.output()?;
    ensure!(
        result.status.success() && !String::from_utf8_lossy(&result.stdout).contains("Could not"),
        "macOS could not join the hotspot. Check Wi-Fi settings."
    );
    Ok(())
}
#[cfg(target_os = "linux")]
pub fn connect(wifi: &Wifi) -> Result<()> {
    wifi.validate()?;
    let mut command = std::process::Command::new("nmcli");
    command.args(["device", "wifi", "connect", &wifi.ssid]);
    if wifi.security != "open" {
        command.args(["password", &wifi.password]);
    }
    ensure!(
        command.output()?.status.success(),
        "Could not join the hotspot. Check your Wi-Fi settings."
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_escapes_keys_and_uses_temporary_network_configuration() {
        let wifi = Wifi {
            ssid: "test & phones".into(),
            security: "wpa2".into(),
            password: "test<&pass123".into(),
        };
        let xml = profile_xml(&wifi).unwrap();
        assert!(xml.contains("test&lt;&amp;pass123"));
        assert!(!xml.contains("test<&pass123"));
        assert!(xml.contains("<connectionMode>manual"));
    }
    #[test]
    fn existing_network_reachability_needs_no_wifi_credentials() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = Pairing::parse(&format!("tcp/{}", listener.local_addr().unwrap())).unwrap();
        assert!(reachable(&p));
        assert!(p.wifi.is_none());
    }
}

#[cfg(target_os = "android")]
pub fn release_android() {
    use jni::objects::JValue;
    let _ = gpui_mobile::android::jni::with_env(|env| {
        let class =
            gpui_mobile::android::jni::find_app_class(env, "org.visibledave.brain.MainActivity")?;
        let activity = gpui_mobile::android::jni::activity(env)?;
        env.call_static_method(
            &class,
            jni::jni_str!("releaseMusicWifi"),
            jni::jni_sig!("(Landroid/app/Activity;)V"),
            &[JValue::Object(&activity)],
        )
        .map_err(|e| {
            env.exception_clear();
            e.to_string()
        })?;
        Ok(())
    });
}
