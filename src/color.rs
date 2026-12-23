//! Hexadecimal color conversion, blending, brightness limits and channel order.

use serde::{Deserialize, Serialize};

pub type Rgb = [u8; 3];

/// Channel order within each LED's pixel data.
/// The tested dock uses GRB, although the official protocol specifies RGB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorOrder {
    #[default]
    Grb,
    Rgb,
}

pub fn parse_hex(s: &str) -> Option<Rgb> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub fn to_hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

pub fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

/// Scales the frame if the average R+G+B per LED exceeds 'cap'.
/// Excessively bright frames can cause a hard reset. A cap of 0 disables the limit.
pub fn limit_power(frame: &mut [Rgb], cap: u32) {
    if cap == 0 || frame.is_empty() {
        return;
    }
    let total: u32 = frame.iter().flatten().map(|&v| v as u32).sum();
    let budget = cap * frame.len() as u32;
    if total <= budget {
        return;
    }
    let k = budget as f32 / total as f32;
    for v in frame.iter_mut().flatten() {
        *v = (*v as f32 * k) as u8;
    }
}

/// Applies brightness in software to frames sent by the host.
/// The dock's brightness setting affects only its built-in scenes.
pub fn scale_brightness(frame: &mut [Rgb], brightness: u8) {
    if brightness == 255 {
        return;
    }
    let k = brightness as u32;
    for v in frame.iter_mut().flatten() {
        *v = ((*v as u32 * k + 127) / 255) as u8;
    }
}

pub fn pack(frame: &[Rgb], order: ColorOrder) -> Vec<u8> {
    frame
        .iter()
        .flat_map(|c| match order {
            ColorOrder::Grb => [c[1], c[0], c[2]],
            ColorOrder::Rgb => *c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        assert_eq!(parse_hex("#0505AF"), Some([5, 5, 0xAF]));
        assert_eq!(parse_hex("fe3fff"), Some([0xFE, 0x3F, 0xFF]));
        assert_eq!(to_hex([0x3F, 0xFF, 0xB5]), "#3FFFB5");
        assert_eq!(parse_hex("#abc"), None);
        assert_eq!(parse_hex("#gg0000"), None);
    }

    #[test]
    fn grb_order_matches_hardware() {
        // The solid red frame in crescentrose's article uses 0f ff 0f per LED.
        assert_eq!(pack(&[[255, 15, 15]], ColorOrder::Grb), vec![15, 255, 15]);
        assert_eq!(pack(&[[1, 2, 3]], ColorOrder::Rgb), vec![1, 2, 3]);
    }

    #[test]
    fn power_cap() {
        let mut white = vec![[255u8; 3]; 64];
        limit_power(&mut white, 300);
        let sum: u32 = white.iter().flatten().map(|&v| v as u32).sum();
        assert!(sum <= 300 * 64);

        let mut red = vec![[255u8, 15, 15]; 64];
        limit_power(&mut red, 300);
        assert_eq!(red[0], [255, 15, 15]);

        let mut off = vec![[255u8; 3]; 4];
        limit_power(&mut off, 0);
        assert_eq!(off[0], [255, 255, 255]);
    }

    #[test]
    fn brightness_scaling() {
        let mut f = vec![[255u8, 128, 0]; 2];
        scale_brightness(&mut f, 255);
        assert_eq!(f[0], [255, 128, 0]);
        scale_brightness(&mut f, 128);
        assert_eq!(f[0], [128, 64, 0]);
        scale_brightness(&mut f, 1);
        assert_eq!(f[0], [1, 0, 0]);
    }

    #[test]
    fn lerp_ends() {
        assert_eq!(lerp([0, 0, 0], [200, 100, 50], 0.0), [0, 0, 0]);
        assert_eq!(lerp([0, 0, 0], [200, 100, 50], 1.0), [200, 100, 50]);
        assert_eq!(lerp([0, 0, 0], [200, 100, 50], 0.5), [100, 50, 25]);
    }
}
