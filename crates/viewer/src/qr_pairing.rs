//! Local-only QR generation/decoding and transport-aware music pairing links.
use anyhow::{Result, ensure};
use url::Url;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub native: Option<String>,
    pub browser: Option<String>,
    pub wifi: Option<Wifi>,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Wifi {
    pub ssid: String,
    pub security: String,
    pub password: String,
}
impl std::fmt::Debug for Wifi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wifi")
            .field("ssid", &self.ssid)
            .field("security", &self.security)
            .field("password", &"<redacted>")
            .finish()
    }
}
impl Wifi {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.ssid.is_empty() && self.ssid.len() <= 32 && !self.ssid.contains('\0'),
            "Network name must contain 1 to 32 UTF-8 bytes"
        );
        ensure!(
            matches!(self.security.as_str(), "open" | "wpa2" | "wpa3"),
            "Unsupported hotspot security type"
        );
        if self.security == "open" {
            ensure!(
                self.password.is_empty(),
                "Open networks must not include a password"
            );
        } else {
            ensure!(
                (8..=63).contains(&self.password.len())
                    && self.password.is_ascii()
                    && !self.password.contains('\0'),
                "Hotspot password must contain 8 to 63 ASCII characters"
            );
        }
        Ok(())
    }
}
impl Pairing {
    pub fn parse(text: &str) -> Result<Self> {
        ensure!(text.len() <= 4096, "Pairing code is too long");
        let text = text.trim();
        let mut p = Self {
            native: None,
            browser: None,
            wifi: None,
        };
        if text.starts_with("tcp/") {
            p.native = Some(text.into());
        } else {
            let url = Url::parse(text)?;
            if matches!(url.scheme(), "ws" | "wss") {
                p.browser = Some(text.into());
            } else {
                ensure!(
                    matches!(url.scheme(), "http" | "https"),
                    "Not a music pairing code"
                );
                let mut fields = std::collections::BTreeMap::new();
                for (key, value) in
                    url::form_urlencoded::parse(url.fragment().unwrap_or("").as_bytes())
                {
                    ensure!(
                        fields
                            .insert(key.into_owned(), value.into_owned())
                            .is_none(),
                        "Duplicate pairing fields"
                    );
                }
                p.browser = fields.remove("music");
                p.native = fields.remove("native");
                if fields.contains_key("wifi_ssid")
                    || fields.contains_key("wifi_password")
                    || fields.contains_key("wifi_security")
                {
                    let wifi = Wifi {
                        ssid: fields.remove("wifi_ssid").unwrap_or_default(),
                        security: fields
                            .remove("wifi_security")
                            .unwrap_or_else(|| "wpa2".into()),
                        password: fields.remove("wifi_password").unwrap_or_default(),
                    };
                    wifi.validate()?;
                    p.wifi = Some(wifi);
                }
            }
        }
        if let Some(address) = &p.native {
            let address = address
                .strip_prefix("tcp/")
                .ok_or_else(|| anyhow::anyhow!("Invalid native music address"))?;
            let u = Url::parse(&format!("tcp://{address}"))?;
            ensure!(
                u.host_str().is_some()
                    && u.port().is_some_and(|p| p > 0)
                    && u.path().is_empty()
                    && u.query().is_none()
                    && u.fragment().is_none()
                    && u.username().is_empty()
                    && u.password().is_none(),
                "Invalid native music address"
            );
        }
        if let Some(address) = &p.browser {
            let u = Url::parse(address)?;
            ensure!(
                matches!(u.scheme(), "ws" | "wss")
                    && u.host_str().is_some()
                    && u.username().is_empty()
                    && u.password().is_none()
                    && u.fragment().is_none(),
                "Invalid browser music address"
            );
        }
        ensure!(
            p.native.is_some() || p.browser.is_some(),
            "This QR code does not contain music pairing details"
        );
        Ok(p)
    }
    pub fn link(&self) -> Result<String> {
        let mut url = Url::parse("https://dave.thehorners.com/1-visible-dave/")?;
        let mut fragment = url::form_urlencoded::Serializer::new(String::new());
        if let Some(v) = &self.browser {
            fragment.append_pair("music", v);
        }
        if let Some(v) = &self.native {
            fragment.append_pair("native", v);
        }
        if let Some(wifi) = &self.wifi {
            wifi.validate()?;
            fragment
                .append_pair("wifi_ssid", &wifi.ssid)
                .append_pair("wifi_security", &wifi.security)
                .append_pair("wifi_password", &wifi.password);
        }
        url.set_fragment(Some(&fragment.finish()));
        Ok(url.into())
    }
    pub fn label(&self) -> String {
        if let Some(v) = &self.native {
            return v.clone();
        }
        self.browser
            .as_ref()
            .and_then(|v| Url::parse(v).ok())
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| "Music host".into())
    }
}
#[cfg(not(target_family = "wasm"))]
pub fn host_link(endpoint: &str) -> Result<String> {
    ensure!(
        !endpoint.is_empty(),
        "Start Host LAN first, then wait for its connection address"
    );
    let mut ws = Url::parse(endpoint)?;
    if ws
        .host_str()
        .is_some_and(|v| matches!(v, "127.0.0.1" | "localhost" | "::1" | "[::1]"))
    {
        // UDP connect selects an interface without sending any packets.
        let socket = std::net::UdpSocket::bind("0.0.0.0:0")?;
        socket.connect("192.0.2.1:9")?;
        let route = socket.local_addr()?.ip();
        let candidates = if_addrs::get_if_addrs()?
            .into_iter()
            .filter(|v| match v.ip() {
                std::net::IpAddr::V4(ip) => ip.is_private(),
                _ => false,
            })
            .collect::<Vec<_>>();
        let hotspot = candidates.iter().find(|v| {
            v.name.starts_with("ap") || v.name.contains("softap") || v.name.contains("swlan")
        });
        let address = match route {
            std::net::IpAddr::V4(ip) if ip.is_private() => Some(route),
            _ => None,
        }
        .or_else(|| hotspot.map(|v| v.ip()))
        .or_else(|| candidates.first().map(|v| v.ip()))
        .ok_or_else(|| {
            anyhow::anyhow!("Connect to Wi-Fi or enable a hotspot before sharing this music host")
        })?;
        ensure!(
            !address.is_loopback() && !address.is_unspecified(),
            "No LAN interface is available"
        );
        ws.set_host(Some(&address.to_string()))?;
    }
    let host = ws
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("Missing host"))?;
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.into()
    };
    Pairing {
        native: Some(format!("tcp/{host}:7447")),
        browser: Some(ws.into()),
        wifi: None,
    }
    .link()
}
pub fn encode(text: &str) -> Result<image::RgbaImage> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)?;
    let n = code.width();
    let scale = 6;
    let side = (n + 8) * scale;
    let mut image =
        image::RgbaImage::from_pixel(side as u32, side as u32, image::Rgba([255, 255, 255, 255]));
    for y in 0..n {
        for x in 0..n {
            if code[(x, y)] == qrcode::Color::Dark {
                for dy in 0..scale {
                    for dx in 0..scale {
                        image.put_pixel(
                            ((x + 4) * scale + dx) as u32,
                            ((y + 4) * scale + dy) as u32,
                            image::Rgba([0, 0, 0, 255]),
                        );
                    }
                }
            }
        }
    }
    Ok(image)
}
pub fn decode(image: image::GrayImage) -> Result<Option<String>> {
    ensure!(
        image.width() <= 4096 && image.height() <= 4096,
        "QR image is too large"
    );
    // Keep adaptive thresholding for camera frames, then retry a fixed threshold
    // for small, resampled QR screenshots surrounded by a dark application UI.
    for threshold in [None, Some(140u8), Some(180u8)] {
        let mut candidate = image.clone();
        if let Some(threshold) = threshold {
            for pixel in candidate.pixels_mut() {
                pixel[0] = if pixel[0] > threshold { 255 } else { 0 };
            }
        }
        let mut prepared = rqrr::PreparedImage::prepare(candidate);
        for grid in prepared.detect_grids() {
            if let Ok((_, text)) = grid.decode() {
                if Pairing::parse(&text).is_ok() {
                    return Ok(Some(text));
                }
            }
        }
    }
    Ok(None)
}
#[cfg(not(target_family = "wasm"))]
pub fn decode_file(path: &std::path::Path) -> Result<String> {
    let reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    let mut reader = reader;
    reader.limits(limits);
    let image = reader.decode()?.to_luma8();
    match decode(image)? {
        Some(v) => Ok(v),
        None => anyhow::bail!("No music pairing QR code found in this image"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compressed_qr_in_dark_application_screenshot() {
        let link = Pairing {
            native: Some("tcp/192.168.1.10:7447".into()),
            browser: Some("ws://192.168.1.10:7448/?token=0123456789abcdef0123456789abcdef".into()),
            wifi: None,
        }
        .link()
        .unwrap();
        let qr = image::imageops::resize(
            &encode(&link).unwrap(),
            225,
            225,
            image::imageops::FilterType::Triangle,
        );
        let mut screen = image::RgbaImage::from_pixel(1200, 800, image::Rgba([18, 28, 42, 255]));
        image::imageops::replace(&mut screen, &qr, 480, 300);
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 70)
            .encode_image(&image::DynamicImage::ImageRgba8(screen).to_rgb8())
            .unwrap();
        assert_eq!(
            decode(image::load_from_memory(&jpeg).unwrap().to_luma8()).unwrap(),
            Some(link)
        );
    }
    #[test]
    fn transport_links_and_images_round_trip() {
        let p = Pairing {
            native: Some("tcp/192.168.1.10:7447".into()),
            browser: Some("ws://192.168.1.10:7448/?token=abc123".into()),
            wifi: None,
        };
        let link = p.link().unwrap();
        assert_eq!(Pairing::parse(&link).unwrap(), p);
        assert_eq!(
            decode(image::DynamicImage::ImageRgba8(encode(&link).unwrap()).to_luma8()).unwrap(),
            Some(link)
        );
    }
    #[test]
    fn hotspot_is_optional_and_round_trips_without_exposing_password_in_debug() {
        let mut p = Pairing::parse("tcp/192.168.43.1:7447").unwrap();
        assert!(p.wifi.is_none());
        p.wifi = Some(Wifi {
            ssid: "Nearby ; & phones".into(),
            security: "wpa2".into(),
            password: "test-pass-123".into(),
        });
        assert_eq!(Pairing::parse(&p.link().unwrap()).unwrap(), p);
        assert!(!format!("{p:?}").contains("test-pass-123"));
        let image = encode(&p.link().unwrap()).unwrap();
        assert_eq!(
            decode(image::DynamicImage::ImageRgba8(image).to_luma8()).unwrap(),
            Some(p.link().unwrap())
        );
    }
    #[test]
    fn rejects_non_pairing_and_unsafe_addresses() {
        for value in [
            "https://example.com",
            "javascript:alert(1)",
            "tcp/host:0",
            "tcp/user:pass@host:7447",
            "tcp/host:7447/path",
            "https://example.com/#native=file%3A%2F%2Fx",
            "https://example.com/#music=https%3A%2F%2Fx",
        ] {
            assert!(Pairing::parse(value).is_err(), "{value}");
        }
    }
}
