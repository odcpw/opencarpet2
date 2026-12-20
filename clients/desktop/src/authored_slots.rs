//! Client-side admission for authored named slots. The authoritative engine
//! still verifies the full payload, content identities and digest on load.
use serde::Deserialize;
use sim_core::authored_world::{AUTHORED_WORLD_SAVE_CONTRACT, AuthoredSaveKind};

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    payload: Header<'a>,
    #[serde(borrow)]
    payload_sha256: &'a str,
}
#[derive(Deserialize)]
struct Header<'a> {
    #[serde(borrow)]
    save_contract: &'a str,
    #[serde(default)]
    paused: Option<bool>,
}

pub fn validate_named_authored_save(bytes: &[u8]) -> Result<(), String> {
    let envelope: Envelope<'_> = serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid authored named save: {error}"))?;
    if envelope.payload_sha256.len() != 64
        || !envelope
            .payload_sha256
            .bytes()
            .all(|ch| ch.is_ascii_hexdigit())
    {
        return Err("invalid authored save digest shape".into());
    }
    match AuthoredSaveKind::from_contract(envelope.payload.save_contract) {
        Some(AuthoredSaveKind::Map) => Ok(()),
        Some(AuthoredSaveKind::Flight) if envelope.payload.paused == Some(true) => Ok(()),
        _ if envelope.payload.save_contract == AUTHORED_WORLD_SAVE_CONTRACT
            && envelope.payload.paused == Some(true) =>
        {
            Ok(())
        }
        _ => Err("named saves require an authored map or paused flight".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::validate_named_authored_save;

    #[test]
    fn all_supported_flight_envelopes_require_pause() {
        for version in 1..=5 {
            for paused in [false, true] {
                let data = format!(
                    r#"{{"payload":{{"save_contract":"authored-runtime-replay/v{version}","paused":{paused}}},"payload_sha256":"{}"}}"#,
                    "a".repeat(64)
                );
                assert_eq!(
                    validate_named_authored_save(data.as_bytes()).is_ok(),
                    paused
                );
            }
        }
        for paused in [false, true] {
            let data = format!(
                r#"{{"payload":{{"save_contract":"authored-runtime-world/v1","paused":{paused}}},"payload_sha256":"{}"}}"#,
                "a".repeat(64)
            );
            assert_eq!(
                validate_named_authored_save(data.as_bytes()).is_ok(),
                paused
            );
        }
    }
}
