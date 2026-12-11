//! Local-only QR generation/decoding and transport-aware music pairing links.
use anyhow::{Result, ensure};
use url::Url;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub native: Option<String>,
    pub browser: Option<String>,
}
#[cfg(not(target_family="wasm"))]
static CURRENT_PAIRING:std::sync::Mutex<Option<Pairing>>=std::sync::Mutex::new(None);
#[cfg(not(target_family="wasm"))]
pub fn remember(pairing:Pairing){*CURRENT_PAIRING.lock().unwrap()=Some(pairing);}
#[cfg(not(target_family="wasm"))]
pub fn joined_pairing(endpoint:&str)->Option<Pairing>{
    if endpoint.is_empty(){return None;}
    CURRENT_PAIRING.lock().unwrap().as_ref().filter(|p|p.native.as_deref()==Some(endpoint)).cloned()
        .or_else(||Pairing::parse(endpoint).ok())
}
impl Pairing {
    pub fn parse(text: &str) -> Result<Self> {
        ensure!(text.len() <= 4096, "Pairing code is too long");
        let text = text.trim();
        let mut p = Self {
            native: None,
            browser: None,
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
        let mut url = Url::parse("https://dave.thehorners.com/1-visible-dave/?music")?;
        let mut fragment = url::form_urlencoded::Serializer::new(String::new());
        if let Some(v) = &self.browser {
            fragment.append_pair("music", v);
        }
        if let Some(v) = &self.native {
            fragment.append_pair("native", v);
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
pub fn host_link(endpoint: &str,native_port:u16) -> Result<String> {
    ensure!(
        !endpoint.is_empty(),
        "Waiting for the music host's connection address"
    );
    ensure!(native_port>0,"Wait for the music host's listening port");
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
        let address = match route {
            std::net::IpAddr::V4(ip) if ip.is_private() => Some(route),
            _ => None,
        }
        .or_else(|| candidates.first().map(|v| v.ip()))
        .ok_or_else(|| {
            anyhow::anyhow!("Connect to a local network before sharing this music host")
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
        native: Some(format!("tcp/{host}:{native_port}")),
        browser: Some(ws.into()),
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
    if let Some(text) = decode_at_size(image.clone())? {
        return Ok(Some(text));
    }
    // Resampling can restore finder detection on small QR screenshots without
    // increasing memory use for large photos or normal camera frames.
    if image.width() <= 800 && image.height() <= 800 {
        return decode_at_size(image::imageops::resize(
            &image,
            image.width() * 2,
            image.height() * 2,
            image::imageops::FilterType::Triangle,
        ));
    }
    Ok(None)
}
fn decode_at_size(image: image::GrayImage) -> Result<Option<String>> {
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
    fn host_qr_preserves_independent_random_transport_ports(){
        let link=host_link("ws://192.168.1.10:45679/?token=test",42123).unwrap();
        let pairing=Pairing::parse(&link).unwrap();
        assert_eq!(pairing.native.as_deref(),Some("tcp/192.168.1.10:42123"));
        assert_eq!(pairing.browser.as_deref(),Some("ws://192.168.1.10:45679/?token=test"));
    }
    #[test]
    fn joined_guests_relay_the_original_host_pairing(){
        let original=Pairing{native:Some("tcp/192.168.1.10:42123".into()),browser:Some("ws://192.168.1.10:45679/?token=test".into())};
        remember(original.clone());
        assert_eq!(joined_pairing("tcp/192.168.1.10:42123"),Some(original));
        let changed=joined_pairing("tcp/192.168.1.20:34567").unwrap();
        assert_eq!(changed.native.as_deref(),Some("tcp/192.168.1.20:34567"));
        assert!(changed.browser.is_none(),"A different connection must never reuse the previous host's browser token");
    }
    #[test]
    fn compressed_qr_in_dark_application_screenshot() {
        let link = Pairing {
            native: Some("tcp/192.168.1.10:7447".into()),
            browser: Some("ws://192.168.1.10:7448/?token=0123456789abcdef0123456789abcdef".into()),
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
    fn small_compressed_phone_screenshot() {
        let link = Pairing {
            native: Some("tcp/192.168.254.136:7447".into()),
            browser: Some(
                "ws://192.168.254.136:7448/?token=0123456789abcdef0123456789abcdef".into(),
            ),
        }
        .link()
        .unwrap();
        let qr = image::imageops::resize(
            &encode(&link).unwrap(),
            175,
            175,
            image::imageops::FilterType::Triangle,
        );
        let mut screen = image::RgbaImage::from_pixel(271, 649, image::Rgba([18, 28, 42, 255]));
        image::imageops::replace(&mut screen, &qr, 50, 268);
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
        };
        let link = p.link().unwrap();
        assert_eq!(Pairing::parse(&link).unwrap(), p);
        assert_eq!(
            decode(image::DynamicImage::ImageRgba8(encode(&link).unwrap()).to_luma8()).unwrap(),
            Some(link)
        );
    }
    #[test]
    fn old_wifi_fields_are_discarded_when_pairing_is_shared() {
        let p = Pairing::parse("https://example.com/#native=tcp%2F192.168.1.10%3A7447&wifi_ssid=old&wifi_password=secret&wifi_security=wpa2").unwrap();
        let link = p.link().unwrap();
        assert!(!link.contains("wifi"));
        assert!(!link.contains("secret"));
        assert_eq!(Pairing::parse(&link).unwrap(), p);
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
