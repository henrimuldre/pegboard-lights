//! Nanoleaf USB protocol (Pegboard Desk Dock, NL82K1).
//!
//! Each TLV message contains a one-byte type, a two-byte big-endian payload length and the payload.
//! Replies have type 'request | 0x80' and start with a status byte (0 for success).
//! Button events arrive unsolicited with type 0x85.

pub const VENDOR_ID: u16 = 0x37FA;
pub const PRODUCT_ID: u16 = 0x8201;

pub const SET_RGB: u8 = 0x02;
pub const GET_LENGTH: u8 = 0x03;
pub const GET_POWER: u8 = 0x06;
pub const SET_POWER: u8 = 0x07;
pub const GET_BRIGHTNESS: u8 = 0x08;
pub const SET_BRIGHTNESS: u8 = 0x09;
pub const GET_FIRMWARE: u8 = 0x0A;
pub const GET_MODEL: u8 = 0x0C;
pub const EVT_BUTTON: u8 = 0x85;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Single,
    Double,
    Long,
    Other(u8),
}

pub fn encode(msg_type: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(3 + payload.len());
    v.push(msg_type);
    v.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    v.extend_from_slice(payload);
    v
}

/// Decodes '(type, payload)' pairs up to the first zero padding byte or incomplete message.
pub fn decode(report: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 <= report.len() {
        let t = report[i];
        if t == 0 {
            break;
        }
        let len = u16::from_be_bytes([report[i + 1], report[i + 2]]) as usize;
        let Some(payload) = report.get(i + 3..i + 3 + len) else {
            break;
        };
        out.push((t, payload.to_vec()));
        i += 3 + len;
    }
    out
}

/// Extracts '(button_id, gesture)' pairs from a 0x85 payload, skipping gesture 0 (no action).
pub fn parse_buttons(payload: &[u8]) -> Vec<(u8, Gesture)> {
    payload
        .chunks_exact(2)
        .filter(|p| p[1] != 0)
        .map(|p| {
            let g = match p[1] {
                1 => Gesture::Single,
                2 => Gesture::Double,
                3 => Gesture::Long,
                n => Gesture::Other(n),
            };
            (p[0], g)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_header_matches_article() {
        let f = encode(SET_RGB, &[0; 192]);
        assert_eq!(&f[..3], &[0x02, 0x00, 0xC0]);
        assert_eq!(f.len(), 195);
    }

    #[test]
    fn decode_reply_and_padding() {
        let mut r = vec![0x82, 0, 1, 0];
        r.resize(64, 0);
        assert_eq!(decode(&r), vec![(0x82, vec![0])]);
    }

    #[test]
    fn decode_truncated_is_ignored() {
        assert_eq!(decode(&[0x8C, 0, 7, 0, b'N']), vec![]);
    }

    #[test]
    fn buttons() {
        let r = decode(&[0x85, 0, 2, 1, 2, 0, 0]);
        assert_eq!(r.len(), 1);
        assert_eq!(parse_buttons(&r[0].1), vec![(1, Gesture::Double)]);
        assert_eq!(parse_buttons(&[1, 0, 2, 3]), vec![(2, Gesture::Long)]);
    }
}
