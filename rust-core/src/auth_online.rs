use aes::cipher::{KeyIvInit, StreamCipher};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use p384::ecdsa::signature::{Signer, Verifier};
use p384::ecdsa::{Signature, SigningKey, VerifyingKey};
use p384::pkcs8::{DecodePublicKey, EncodePublicKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};

type Aes256Ctr = ctr::Ctr128BE<aes::Aes256>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedIdentity {
    pub display_name: String,
    pub xuid: String,
    pub identity_uuid: String,
    pub identity_public_key: String,
}

#[derive(Debug, Deserialize)]
struct JwtHeader {
    alg: String,
    #[serde(default)]
    x5u: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JwtPayload {
    #[serde(default)]
    nbf: Option<u64>,
    #[serde(default)]
    exp: Option<u64>,
    #[serde(default)]
    identity_public_key: Option<String>,
    #[serde(default)]
    extra_data: Option<ExtraData>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExtraData {
    #[serde(default)]
    display_name: String,
    #[serde(default, rename = "XUID")]
    xuid: String,
    #[serde(default)]
    identity: String,
}

fn decode_spki_key(b64_der: &str) -> Result<VerifyingKey, String> {
    let der = STANDARD
        .decode(b64_der.trim())
        .or_else(|_| URL_SAFE_NO_PAD.decode(b64_der.trim()))
        .map_err(|e| format!("clave pública base64 inválida: {}", e))?;
    VerifyingKey::from_public_key_der(&der).map_err(|e| format!("SPKI P-384 inválido: {}", e))
}

fn parse_es384_signature(sig_bytes: &[u8]) -> Result<Signature, String> {
    if sig_bytes.len() == 96 {
        Signature::from_slice(sig_bytes).map_err(|e| format!("firma ES384 raw inválida: {}", e))
    } else {
        Signature::from_der(sig_bytes).map_err(|e| format!("firma ES384 DER inválida: {}", e))
    }
}

/// Clave pública raíz P-384 oficial de Mojang para cadenas JWT de Xbox Live Bedrock.
pub const MOJANG_ROOT_PUBKEY_B64: &str = "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAECRXueJeTDqNRRgJi/vlRufByu/2G0i2Ebt6YMar5QX/R0DIIyrJMcUpruK4QveTfJSTp3Shlq4Gk34cD/4GUWwkv0DVuzeuB+tXija7HBxii03NHDbPAD0AKnLr2wdAp";

pub const MAX_XBL_CHAIN_LEN: usize = 6;

/// Verifica de forma estricta (fail-closed) una cadena JWT ES384 (P-384) de Xbox Live Bedrock
/// anclada a la clave pública raíz oficial de Mojang.
pub fn verify_xbl_chain(chain: &[String], now_unix_secs: u64) -> Result<VerifiedIdentity, String> {
    verify_xbl_chain_with_root(chain, now_unix_secs, MOJANG_ROOT_PUBKEY_B64)
}

/// Verifica una cadena JWT ES384 anclada a una clave pública raíz P-384 explícita.
pub fn verify_xbl_chain_with_root(
    chain: &[String],
    now_unix_secs: u64,
    root_pubkey_b64: &str,
) -> Result<VerifiedIdentity, String> {
    if chain.is_empty() {
        return Err("Cadena JWT vacía".to_string());
    }
    if chain.len() > MAX_XBL_CHAIN_LEN {
        return Err(format!(
            "Cadena JWT excede máximo de {} tokens ({})",
            MAX_XBL_CHAIN_LEN,
            chain.len()
        ));
    }

    let mut expected_pubkey: String = root_pubkey_b64.to_string();
    let mut final_identity: Option<VerifiedIdentity> = None;

    for (idx, token) in chain.iter().enumerate() {
        let mut parts = token.split('.');
        let (Some(h_b64), Some(p_b64), Some(s_b64), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(format!(
                "JWT #{} malformado (se esperaban 3 segmentos)",
                idx
            ));
        };

        let header_bytes = URL_SAFE_NO_PAD
            .decode(h_b64)
            .map_err(|e| format!("JWT #{} header base64 inválido: {}", idx, e))?;
        let header: JwtHeader = serde_json::from_slice(&header_bytes)
            .map_err(|e| format!("JWT #{} header JSON inválido: {}", idx, e))?;
        if header.alg != "ES384" {
            return Err(format!(
                "JWT #{} algoritmo no soportado: {}",
                idx, header.alg
            ));
        }

        let payload_bytes = URL_SAFE_NO_PAD
            .decode(p_b64)
            .map_err(|e| format!("JWT #{} payload base64 inválido: {}", idx, e))?;
        let payload: JwtPayload = serde_json::from_slice(&payload_bytes)
            .map_err(|e| format!("JWT #{} payload JSON inválido: {}", idx, e))?;

        if let Some(nbf) = payload.nbf {
            if now_unix_secs + 300 < nbf {
                return Err(format!("JWT #{} aún no es válido (nbf={})", idx, nbf));
            }
        }
        let Some(exp) = payload.exp else {
            return Err(format!("JWT #{} sin campo exp (fail-closed)", idx));
        };
        if now_unix_secs > exp.saturating_add(60) {
            return Err(format!("JWT #{} expirado (exp={})", idx, exp));
        }

        let vk = decode_spki_key(&expected_pubkey)?;
        let x5u = header
            .x5u
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("JWT #{} sin header.x5u (fail-closed)", idx))?;
        let x5u_vk = decode_spki_key(x5u)?;
        if x5u_vk != vk {
            return Err(format!(
                "JWT #{} header.x5u inconsistente con la clave esperada en cadena",
                idx
            ));
        }

        let sig_bytes = URL_SAFE_NO_PAD
            .decode(s_b64)
            .map_err(|e| format!("JWT #{} firma base64 inválida: {}", idx, e))?;
        let sig = parse_es384_signature(&sig_bytes)?;

        let signing_input = format!("{}.{}", h_b64, p_b64);
        vk.verify(signing_input.as_bytes(), &sig)
            .map_err(|e| format!("JWT #{} firma ES384 inválida: {}", idx, e))?;

        let is_last = idx + 1 == chain.len();
        if let Some(next_pub) = payload
            .identity_public_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            expected_pubkey = next_pub.to_string();
        } else if !is_last {
            return Err(format!(
                "JWT intermedio #{} sin identityPublicKey (prohibido reiniciar cadena)",
                idx
            ));
        }
        if let Some(extra) = payload.extra_data {
            if !extra.display_name.trim().is_empty() {
                final_identity = Some(VerifiedIdentity {
                    display_name: extra.display_name,
                    xuid: extra.xuid,
                    identity_uuid: extra.identity,
                    identity_public_key: expected_pubkey.clone(),
                });
            }
        }
    }

    final_identity.ok_or_else(|| "Cadena JWT válida pero sin extraData/displayName".to_string())
}

/// Deriva la llave AES-256 de sesión Bedrock: `SHA-256(salt || ECDH(server_ephemeral, client_pubkey))`.
pub fn derive_bedrock_session_key(
    server_secret: &p384::SecretKey,
    client_pubkey_b64: &str,
    salt: &[u8; 16],
) -> Result<[u8; 32], String> {
    let client_der = STANDARD
        .decode(client_pubkey_b64.trim())
        .or_else(|_| URL_SAFE_NO_PAD.decode(client_pubkey_b64.trim()))
        .map_err(|e| format!("clave pública cliente base64 inválida: {}", e))?;
    let client_pk = p384::PublicKey::from_public_key_der(&client_der)
        .map_err(|e| format!("SPKI P-384 cliente inválido: {}", e))?;
    let shared =
        p384::ecdh::diffie_hellman(server_secret.to_nonzero_scalar(), client_pk.as_affine());
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(shared.raw_secret_bytes());
    let digest = hasher.finalize();
    let mut key = [0u8; 32];
    key.copy_from_slice(&digest);
    Ok(key)
}

/// Construye y firma con ES384 el JWT de `ServerToClientHandshake (0x03)`.
pub fn build_server_to_client_handshake_jwt(
    server_secret: &p384::SecretKey,
    salt: &[u8; 16],
) -> Result<String, String> {
    let signing_key = SigningKey::from(server_secret);
    let spki = signing_key
        .verifying_key()
        .to_public_key_der()
        .map_err(|e| format!("Error codificando SPKI servidor: {}", e))?;
    let x5u = STANDARD.encode(spki.as_bytes());
    let header_json = serde_json::json!({ "alg": "ES384", "x5u": x5u }).to_string();
    let payload_json = serde_json::json!({ "salt": STANDARD.encode(salt) }).to_string();
    let h_b64 = URL_SAFE_NO_PAD.encode(header_json.as_bytes());
    let p_b64 = URL_SAFE_NO_PAD.encode(payload_json.as_bytes());
    let signing_input = format!("{}.{}", h_b64, p_b64);
    let sig: Signature = signing_key.sign(signing_input.as_bytes());
    let s_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
    Ok(format!("{}.{}", signing_input, s_b64))
}

fn encode_varuint32(mut v: u32, out: &mut Vec<u8>) {
    loop {
        if (v & !0x7f) == 0 {
            out.push(v as u8);
            return;
        }
        out.push(((v & 0x7f) | 0x80) as u8);
        v >>= 7;
    }
}

/// Serializa el paquete `ServerToClientHandshake (0x03)` con el JWT firmado.
pub fn build_server_to_client_handshake_packet(jwt: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + jwt.len());
    encode_varuint32(0x03, &mut out);
    encode_varuint32(jwt.len() as u32, &mut out);
    out.extend_from_slice(jwt.as_bytes());
    out
}

/// Cifrado de sesión Bedrock: AES-256-CTR continuo por dirección + MAC SHA-256 truncado a 8 bytes.
#[derive(Clone)]
pub struct BedrockSessionCrypto {
    key: [u8; 32],
    send_cipher: Aes256Ctr,
    recv_cipher: Aes256Ctr,
    send_counter: u64,
    recv_counter: u64,
}

impl std::fmt::Debug for BedrockSessionCrypto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BedrockSessionCrypto")
            .field("send_counter", &self.send_counter)
            .field("recv_counter", &self.recv_counter)
            .finish()
    }
}

impl BedrockSessionCrypto {
    pub fn new(key: [u8; 32]) -> Result<Self, String> {
        let mut iv = [0u8; 16];
        iv[..12].copy_from_slice(&key[..12]);
        iv[15] = 2;
        let send_cipher = Aes256Ctr::new_from_slices(&key, &iv)
            .map_err(|e| format!("Error inicializando send_cipher AES-256-CTR: {}", e))?;
        let recv_cipher = Aes256Ctr::new_from_slices(&key, &iv)
            .map_err(|e| format!("Error inicializando recv_cipher AES-256-CTR: {}", e))?;
        Ok(Self {
            key,
            send_cipher,
            recv_cipher,
            send_counter: 0,
            recv_counter: 0,
        })
    }

    fn compute_mac8(&self, counter: u64, payload: &[u8]) -> [u8; 8] {
        let mut h = Sha256::new();
        h.update(counter.to_le_bytes());
        h.update(payload);
        h.update(self.key);
        let d = h.finalize();
        let mut mac = [0u8; 8];
        mac.copy_from_slice(&d[..8]);
        mac
    }

    pub fn encrypt(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let mac = self.compute_mac8(self.send_counter, plaintext);
        self.send_counter = self.send_counter.wrapping_add(1);
        let mut buf = Vec::with_capacity(plaintext.len() + 8);
        buf.extend_from_slice(plaintext);
        buf.extend_from_slice(&mac);
        self.send_cipher.apply_keystream(&mut buf);
        buf
    }

    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        if ciphertext.len() < 8 {
            return Err("Paquete cifrado menor a 8 bytes (sin MAC)".to_string());
        }
        let mut buf = ciphertext.to_vec();
        self.recv_cipher.apply_keystream(&mut buf);
        let split = buf.len() - 8;
        let plaintext = &buf[..split];
        let got_mac = &buf[split..];
        let expected_mac = self.compute_mac8(self.recv_counter, plaintext);
        let mut diff = 0u8;
        for (a, b) in got_mac.iter().zip(expected_mac.iter()) {
            diff |= a ^ b;
        }
        if diff != 0 {
            return Err("MAC SHA-256 de sesión Bedrock inválido".to_string());
        }
        self.recv_counter = self.recv_counter.wrapping_add(1);
        Ok(plaintext.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p384::ecdsa::signature::Signer;
    use p384::ecdsa::SigningKey;
    use p384::pkcs8::EncodePublicKey;

    fn sign_jwt(sk: &SigningKey, x5u_b64: &str, payload: serde_json::Value) -> String {
        let header = serde_json::json!({ "alg": "ES384", "x5u": x5u_b64 });
        let h_b64 = URL_SAFE_NO_PAD.encode(header.to_string().as_bytes());
        let p_b64 = URL_SAFE_NO_PAD.encode(payload.to_string().as_bytes());
        let signing_input = format!("{}.{}", h_b64, p_b64);
        let sig: Signature = sk.sign(signing_input.as_bytes());
        let s_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        format!("{}.{}", signing_input, s_b64)
    }

    #[test]
    fn verifies_valid_es384_chain_and_rejects_tampered_or_expired() {
        let root_sk = SigningKey::random(&mut rand_core::OsRng);
        let leaf_sk = SigningKey::random(&mut rand_core::OsRng);
        let root_pub_b64 = STANDARD.encode(root_sk.verifying_key().to_public_key_der().unwrap());
        let leaf_pub_b64 = STANDARD.encode(leaf_sk.verifying_key().to_public_key_der().unwrap());

        let now = 1_750_000_000u64;
        let t1 = sign_jwt(
            &root_sk,
            &root_pub_b64,
            serde_json::json!({
                "nbf": now - 60,
                "exp": now + 3600,
                "identityPublicKey": leaf_pub_b64
            }),
        );
        let t2 = sign_jwt(
            &leaf_sk,
            &leaf_pub_b64,
            serde_json::json!({
                "nbf": now - 60,
                "exp": now + 3600,
                "extraData": {
                    "displayName": "SteveXBL",
                    "XUID": "2535412345678901",
                    "identity": "11111111-2222-3333-4444-555555555555"
                }
            }),
        );

        let id = verify_xbl_chain_with_root(&[t1.clone(), t2.clone()], now, &root_pub_b64)
            .expect("cadena válida");
        assert_eq!(id.display_name, "SteveXBL");
        assert_eq!(id.xuid, "2535412345678901");

        // Raíz no-Mojang -> fail-closed en verify_xbl_chain
        assert!(verify_xbl_chain(&[t1.clone(), t2.clone()], now).is_err());

        // Token intermedio sin identityPublicKey -> fail-closed
        let t1_no_next = sign_jwt(
            &root_sk,
            &root_pub_b64,
            serde_json::json!({ "nbf": now - 60, "exp": now + 3600 }),
        );
        assert!(verify_xbl_chain_with_root(&[t1_no_next, t2.clone()], now, &root_pub_b64).is_err());

        // Cadena > 6 tokens -> fail-closed
        let long_chain = vec![t1.clone(); 7];
        assert!(verify_xbl_chain_with_root(&long_chain, now, &root_pub_b64).is_err());

        // Firma alterada -> fail-closed
        let mut tampered = t2.clone();
        let last = tampered.pop().unwrap();
        tampered.push(if last == 'A' { 'B' } else { 'A' });
        assert!(verify_xbl_chain_with_root(&[t1.clone(), tampered], now, &root_pub_b64).is_err());

        // Token expirado -> fail-closed
        let expired = sign_jwt(
            &leaf_sk,
            &leaf_pub_b64,
            serde_json::json!({
                "nbf": now - 7200,
                "exp": now - 3600,
                "extraData": { "displayName": "OldSteve", "XUID": "123", "identity": "abc" }
            }),
        );
        assert!(verify_xbl_chain_with_root(&[t1.clone(), expired], now, &root_pub_b64).is_err());

        // header.x5u inconsistente con la clave esperada -> fail-closed
        let rogue_sk = SigningKey::random(&mut rand_core::OsRng);
        let rogue_pub_b64 = STANDARD.encode(rogue_sk.verifying_key().to_public_key_der().unwrap());
        let mismatched_x5u = sign_jwt(
            &leaf_sk,
            &rogue_pub_b64,
            serde_json::json!({
                "nbf": now - 60,
                "exp": now + 3600,
                "extraData": { "displayName": "FakeX5U", "XUID": "999", "identity": "def" }
            }),
        );
        assert!(verify_xbl_chain_with_root(&[t1, mismatched_x5u], now, &root_pub_b64).is_err());
    }

    #[test]
    fn ecdh_p384_server_to_client_handshake_and_session_cipher_roundtrip() {
        let mut rng = rand_core::OsRng;
        let server_sk = p384::SecretKey::random(&mut rng);
        let client_sk = p384::SecretKey::random(&mut rng);
        let server_pub_b64 = STANDARD.encode(
            server_sk
                .public_key()
                .to_public_key_der()
                .expect("server spki")
                .as_bytes(),
        );
        let client_pub_b64 = STANDARD.encode(
            client_sk
                .public_key()
                .to_public_key_der()
                .expect("client spki")
                .as_bytes(),
        );
        let salt = [0x42u8; 16];

        let server_key =
            derive_bedrock_session_key(&server_sk, &client_pub_b64, &salt).expect("server key");
        let client_key =
            derive_bedrock_session_key(&client_sk, &server_pub_b64, &salt).expect("client key");
        assert_eq!(server_key, client_key);

        let jwt = build_server_to_client_handshake_jwt(&server_sk, &salt).expect("jwt");
        let pkt = build_server_to_client_handshake_packet(&jwt);
        assert_eq!(pkt[0], 0x03);

        // Verificar firma ES384 del ServerToClientHandshake JWT
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        let sig_bytes = URL_SAFE_NO_PAD.decode(parts[2]).expect("sig b64");
        let sig = parse_es384_signature(&sig_bytes).expect("sig parse");
        let vk = decode_spki_key(&server_pub_b64).expect("vk");
        vk.verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig)
            .expect("jwt signature valid");

        // Cifrado y descifrado de sesión con MAC
        let mut tx = BedrockSessionCrypto::new(server_key).expect("tx");
        let mut rx = BedrockSessionCrypto::new(client_key).expect("rx");
        let enc = tx.encrypt(b"bedrock_session_payload");
        assert_ne!(enc, b"bedrock_session_payload");
        let dec = rx.decrypt(&enc).expect("decrypt");
        assert_eq!(dec, b"bedrock_session_payload");

        // MAC alterado -> fail-closed
        let mut bad = enc.clone();
        bad[0] ^= 0xff;
        assert!(rx.decrypt(&bad).is_err());
    }

    #[test]
    fn bedrock_session_crypto_produces_distinct_keystream_across_packets() {
        let key = [0x5Au8; 32];
        let mut tx = BedrockSessionCrypto::new(key).expect("tx");
        let mut rx = BedrockSessionCrypto::new(key).expect("rx");
        let c1 = tx.encrypt(b"same_payload_bytes");
        let c2 = tx.encrypt(b"same_payload_bytes");
        assert_ne!(c1, c2, "el keystream continuo debe diferir entre paquetes");
        assert_eq!(rx.decrypt(&c1).expect("dec1"), b"same_payload_bytes");
        assert_eq!(rx.decrypt(&c2).expect("dec2"), b"same_payload_bytes");
    }
}
