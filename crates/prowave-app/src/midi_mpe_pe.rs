// crates/prowave-app/src/midi_mpe_pe.rs
//
// MIDI Polyphonic Expression (MPE) zone discovery helpers and a small
// Polyphonic Expression (PE) envelope builder used to answer controller
// inquiries. Zero external dependencies; no unsafe; no panicking paths.

/// A single MPE zone as reported by a controller through an MCM RPN.
///
/// The `lower` flag distinguishes the lower zone (channel index 0) from the
/// upper zone (channel index 15) as defined by the MPE specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct McmZone {
    /// True for the lower zone, false for the upper zone.
    pub lower: bool,
    /// Number of member channels in the zone, clamped to the 15 channel range.
    pub member_channels: u8,
}

/// Parses an MCM RPN (RPN 0x0006, "MPE Zone") data message.
///
/// Returns `None` when the incoming message is not the MPE Zone RPN, or when
/// the channel is neither the lower zone (0) nor the upper zone (15).
pub fn parse_mcm_rpn(channel: u8, rpn_msb: u8, rpn_lsb: u8, data_msb: u8) -> Option<McmZone> {
    if rpn_msb != 0 || rpn_lsb != 6 {
        return None;
    }

    let lower = match channel {
        0 => true,
        15 => false,
        _ => return None,
    };

    Some(McmZone {
        lower,
        member_channels: data_msb.min(15),
    })
}

/// A Polyphonic Expression envelope: a request identifier plus the JSON
/// header and body payloads that accompany the reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeEnvelope {
    /// Identifier of the inquiry this envelope answers.
    pub request_id: u8,
    /// JSON object describing the device identity.
    pub header_json: String,
    /// JSON object describing the requested resource.
    pub body_json: String,
}

/// Escapes a string for inclusion inside a JSON string literal using only
/// std types. Handles the two mandatory escapes plus the backslash, and
/// replaces every other control character with its `\u00XX` form.
fn escape_json_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len());

    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }

    out
}

/// Builds a PE envelope reply for a device inquiry.
///
/// The header carries the manufacturer and product identity, the body carries
/// the resource that was asked for. All string content is escaped so the
/// resulting JSON is always well formed.
pub fn build_pe_inquiry_reply(
    request_id: u8,
    resource: &str,
    manufacturer: &str,
    product: &str,
) -> PeEnvelope {
    let header_json = format!(
        "{{\"manufacturer\":\"{}\",\"product\":\"{}\"}}",
        escape_json_string(manufacturer),
        escape_json_string(product)
    );

    let body_json = format!("{{\"resource\":\"{}\"}}", escape_json_string(resource));

    PeEnvelope {
        request_id,
        header_json,
        body_json,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lower_zone() {
        let zone = parse_mcm_rpn(0, 0, 6, 7);
        assert_eq!(
            zone,
            Some(McmZone {
                lower: true,
                member_channels: 7
            })
        );
    }

    #[test]
    fn parse_upper_zone() {
        let zone = parse_mcm_rpn(15, 0, 6, 15);
        assert_eq!(
            zone,
            Some(McmZone {
                lower: false,
                member_channels: 15
            })
        );
    }

    #[test]
    fn parse_clamps_member_channels() {
        let zone = parse_mcm_rpn(0, 0, 6, 200);
        assert_eq!(
            zone,
            Some(McmZone {
                lower: true,
                member_channels: 15
            })
        );
    }

    #[test]
    fn parse_rejects_invalid_rpn() {
        assert_eq!(parse_mcm_rpn(0, 0, 7, 4), None);
        assert_eq!(parse_mcm_rpn(0, 1, 6, 4), None);
    }

    #[test]
    fn parse_rejects_invalid_channel() {
        assert_eq!(parse_mcm_rpn(1, 0, 6, 4), None);
        assert_eq!(parse_mcm_rpn(14, 0, 6, 4), None);
    }

    #[test]
    fn pe_envelope_formatting() {
        let envelope = build_pe_inquiry_reply(3, "sliders", "Acme", "Quadratic");
        assert_eq!(envelope.request_id, 3);
        assert_eq!(
            envelope.header_json,
            "{\"manufacturer\":\"Acme\",\"product\":\"Quadratic\"}"
        );
        assert_eq!(envelope.body_json, "{\"resource\":\"sliders\"}");
    }

    #[test]
    fn pe_envelope_escapes_quotes() {
        let envelope = build_pe_inquiry_reply(0, "a\"b", "Acme", "C");
        assert_eq!(envelope.body_json, "{\"resource\":\"a\\\"b\"}");
        assert_eq!(
            envelope.header_json,
            "{\"manufacturer\":\"Acme\",\"product\":\"C\"}"
        );
    }
}
