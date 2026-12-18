//! RFC 9449 DPoP proofs using ES256 (P-256) keys.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{HubError, HubResult};

/// A P-256 key stored in the credential payload (inside the keychain only).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DpopKey {
    pub secret_b64: String,
    pub jwk: Value,
}

impl DpopKey {
    pub fn generate() -> HubResult<Self> {
        let mut bytes = [0u8; 32];
        loop {
            getrandom::fill(&mut bytes).map_err(|err| HubError::internal(err.to_string()))?;
            if let Ok(signing_key) = SigningKey::from_slice(&bytes) {
                let point = signing_key.verifying_key().to_encoded_point(false);
                let x = point
                    .x()
                    .ok_or_else(|| HubError::internal("missing EC x"))?;
                let y = point
                    .y()
                    .ok_or_else(|| HubError::internal("missing EC y"))?;
                let jwk = json!({
                    "kty": "EC",
                    "crv": "P-256",
                    "x": URL_SAFE_NO_PAD.encode(x),
                    "y": URL_SAFE_NO_PAD.encode(y),
                });
                return Ok(Self {
                    secret_b64: URL_SAFE_NO_PAD.encode(bytes),
                    jwk,
                });
            }
        }
    }

    pub fn from_secret(secret_b64: &str, jwk: Value) -> HubResult<Self> {
        let secret = URL_SAFE_NO_PAD
            .decode(secret_b64)
            .map_err(|_| HubError::KeychainCorrupt {
                message: "DPoP key is not valid base64".into(),
            })?;
        SigningKey::from_slice(&secret).map_err(|_| HubError::KeychainCorrupt {
            message: "DPoP key is not a valid P-256 scalar".into(),
        })?;
        Ok(Self {
            secret_b64: secret_b64.to_string(),
            jwk,
        })
    }

    fn signing_key(&self) -> HubResult<SigningKey> {
        let secret =
            URL_SAFE_NO_PAD
                .decode(&self.secret_b64)
                .map_err(|_| HubError::KeychainCorrupt {
                    message: "DPoP key is not valid base64".into(),
                })?;
        SigningKey::from_slice(&secret).map_err(|_| HubError::KeychainCorrupt {
            message: "DPoP key is not a valid P-256 scalar".into(),
        })
    }

    /// Build a DPoP proof JWT for one HTTP request.
    pub fn proof(
        &self,
        htm: &str,
        htu: &str,
        now_ms: i64,
        nonce: Option<&str>,
    ) -> HubResult<String> {
        let header = json!({
            "typ": "dpop+jwt",
            "alg": "ES256",
            "jwk": self.jwk,
        });
        let mut payload = json!({
            "jti": random_jti()?,
            "htm": htm,
            "htu": strip_query_and_fragment(htu),
            "iat": now_ms / 1000,
        });
        if let Some(nonce) = nonce {
            payload["nonce"] = json!(nonce);
        }
        let header_b64 = URL_SAFE_NO_PAD.encode(header.to_string().as_bytes());
        let payload_b64 = URL_SAFE_NO_PAD.encode(payload.to_string().as_bytes());
        let signing_input = format!("{header_b64}.{payload_b64}");
        let signing_key = self.signing_key()?;
        let signature: p256::ecdsa::Signature = signing_key.sign(signing_input.as_bytes());
        let signature_b64 = URL_SAFE_NO_PAD.encode(signature.to_bytes());
        Ok(format!("{signing_input}.{signature_b64}"))
    }
}

fn random_jti() -> HubResult<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| HubError::internal(err.to_string()))?;
    Ok(hex::encode(bytes))
}

/// DPoP `htu` claim: the HTTP URI without query and fragment.
pub fn strip_query_and_fragment(uri: &str) -> String {
    if let Ok(mut url) = url::Url::parse(uri) {
        url.set_query(None);
        url.set_fragment(None);
        return url.to_string();
    }
    uri.split(['?', '#']).next().unwrap_or(uri).to_string()
}

/// Verify a DPoP proof's signature with its embedded JWK (used in tests).
pub fn verify_proof(proof: &str) -> HubResult<()> {
    let parts: Vec<&str> = proof.split('.').collect();
    if parts.len() != 3 {
        return Err(HubError::invalid_input("malformed JWT"));
    }
    let header: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(parts[0])
            .map_err(|_| HubError::invalid_input("bad header"))?,
    )
    .map_err(|_| HubError::invalid_input("bad header json"))?;
    if header["alg"] != "ES256" || header["typ"] != "dpop+jwt" {
        return Err(HubError::invalid_input("unexpected DPoP header"));
    }
    let x = URL_SAFE_NO_PAD
        .decode(header["jwk"]["x"].as_str().unwrap_or_default())
        .map_err(|_| HubError::invalid_input("bad jwk x"))?;
    let y = URL_SAFE_NO_PAD
        .decode(header["jwk"]["y"].as_str().unwrap_or_default())
        .map_err(|_| HubError::invalid_input("bad jwk y"))?;
    let mut sec1 = Vec::with_capacity(65);
    sec1.push(0x04);
    sec1.extend_from_slice(&x);
    sec1.extend_from_slice(&y);
    let verifying_key = VerifyingKey::from_sec1_bytes(&sec1)
        .map_err(|_| HubError::invalid_input("bad public key"))?;
    let signature = p256::ecdsa::Signature::from_slice(
        &URL_SAFE_NO_PAD
            .decode(parts[2])
            .map_err(|_| HubError::invalid_input("bad signature"))?,
    )
    .map_err(|_| HubError::invalid_input("bad signature bytes"))?;
    use p256::ecdsa::signature::Verifier;
    verifying_key
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
        .map_err(|_| HubError::invalid_input("invalid signature"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_es256_dpop_proof() {
        let key = DpopKey::generate().unwrap();
        assert_eq!(key.jwk["kty"], "EC");
        assert_eq!(key.jwk["crv"], "P-256");
        assert_eq!(
            URL_SAFE_NO_PAD
                .decode(key.jwk["x"].as_str().unwrap())
                .unwrap()
                .len(),
            32
        );
        assert_eq!(
            URL_SAFE_NO_PAD
                .decode(key.jwk["y"].as_str().unwrap())
                .unwrap()
                .len(),
            32
        );

        let proof = key
            .proof(
                "POST",
                "https://api.example.com/oauth/token?x=1#frag",
                1_700_000_000_000,
                None,
            )
            .unwrap();
        verify_proof(&proof).unwrap();

        let parts: Vec<&str> = proof.split('.').collect();
        let payload: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(payload["htm"], "POST");
        assert_eq!(payload["htu"], "https://api.example.com/oauth/token");
        assert_eq!(payload["iat"], 1_700_000_000);
        assert!(payload["jti"].as_str().unwrap().len() >= 16);
    }

    #[test]
    fn proof_with_nonce_carries_nonce() {
        let key = DpopKey::generate().unwrap();
        let proof = key
            .proof("POST", "https://api.example.com/token", 1_000, Some("n-1"))
            .unwrap();
        verify_proof(&proof).unwrap();
        let payload: Value = serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(proof.split('.').nth(1).unwrap())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(payload["nonce"], "n-1");
    }
}
