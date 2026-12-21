//! Post-Quantum Hybrid Encryption (`ML-KEM-768` / FIPS 203 + `X25519` + `HKDF-SHA256`
//! + `AES-256-CBC` + `HMAC-SHA256`) for quantum-safe vault backups and E2E sync.

use aes::Aes256;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use ml_kem::kem::{Decapsulate, Encapsulate};
use ml_kem::{EncodedSizeUser, KemCore, MlKem768};
use rand_core::OsRng;
use sha2::Sha256;
use x25519_dalek::{PublicKey as X25519Public, StaticSecret as X25519Secret};

type HmacSha256 = Hmac<Sha256>;
type Dk768 = <MlKem768 as KemCore>::DecapsulationKey;
type Ek768 = <MlKem768 as KemCore>::EncapsulationKey;

const X25519_LEN: usize = 32;
const MLKEM_EK_LEN: usize = 1184;
const MLKEM_CT_LEN: usize = 1088;

/// Public bundle: 32-byte X25519 public key || 1184-byte ML-KEM-768 encapsulation key.
#[derive(Clone)]
pub struct PublicBundle {
    pub x25519: [u8; X25519_LEN],
    pub mlkem_ek: Vec<u8>,
}

/// Secret bundle: 32-byte X25519 secret || ML-KEM-768 decapsulation key bytes.
#[derive(Clone)]
pub struct SecretBundle {
    pub x25519: [u8; X25519_LEN],
    pub mlkem_dk: Vec<u8>,
}

impl Drop for SecretBundle {
    fn drop(&mut self) {
        crate::bitwarden::crypto::wipe(&mut self.x25519);
        crate::bitwarden::crypto::wipe(&mut self.mlkem_dk);
    }
}

impl PublicBundle {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(X25519_LEN + self.mlkem_ek.len());
        out.extend_from_slice(&self.x25519);
        out.extend_from_slice(&self.mlkem_ek);
        out
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, String> {
        if b.len() != X25519_LEN + MLKEM_EK_LEN {
            return Err("invalid PQC public bundle length".into());
        }
        Ok(Self {
            x25519: b[..X25519_LEN].try_into().unwrap(),
            mlkem_ek: b[X25519_LEN..].to_vec(),
        })
    }
}

pub fn generate_keypair() -> (PublicBundle, SecretBundle) {
    let x_sk = X25519Secret::random_from_rng(OsRng);
    let x_pk = X25519Public::from(&x_sk);
    let (dk, ek) = MlKem768::generate(&mut OsRng);
    (
        PublicBundle {
            x25519: x_pk.to_bytes(),
            mlkem_ek: ek.as_bytes().to_vec(),
        },
        SecretBundle {
            x25519: x_sk.to_bytes(),
            mlkem_dk: dk.as_bytes().to_vec(),
        },
    )
}

fn derive_keys(x_shared: &[u8], pq_shared: &[u8]) -> ([u8; 32], [u8; 32]) {
    let mut ikm = Vec::with_capacity(x_shared.len() + pq_shared.len());
    ikm.extend_from_slice(x_shared);
    ikm.extend_from_slice(pq_shared);
    let hk = Hkdf::<Sha256>::new(Some(b"psb-pqc-hybrid-v1"), &ikm);
    let mut enc = [0u8; 32];
    let mut mac = [0u8; 32];
    let _ = hk.expand(b"enc", &mut enc);
    let _ = hk.expand(b"mac", &mut mac);
    crate::bitwarden::crypto::wipe(&mut ikm);
    (enc, mac)
}

/// Encrypts `plain` using Hybrid X25519 + ML-KEM-768 + AES-256-CBC + HMAC-SHA256.
pub fn seal(pub_bundle: &PublicBundle, plain: &[u8]) -> Result<String, String> {
    let ek_arr: ml_kem::Encoded<Ek768> = pub_bundle
        .mlkem_ek
        .as_slice()
        .try_into()
        .map_err(|_| "invalid ML-KEM-768 encapsulation key")?;
    let ek = Ek768::from_bytes(&ek_arr);
    let (pq_ct, pq_ss) = ek
        .encapsulate(&mut OsRng)
        .map_err(|_| "ML-KEM encapsulation failed")?;

    let eph_sk = X25519Secret::random_from_rng(OsRng);
    let eph_pk = X25519Public::from(&eph_sk);
    let peer_pk = X25519Public::from(pub_bundle.x25519);
    let x_ss = eph_sk.diffie_hellman(&peer_pk);

    let (mut enc_key, mut mac_key) = derive_keys(x_ss.as_bytes(), pq_ss.as_slice());

    let mut iv = [0u8; 16];
    getrandom::getrandom(&mut iv).map_err(|e| e.to_string())?;
    let cipher = cbc::Encryptor::<Aes256>::new(&enc_key.into(), &iv.into())
        .encrypt_padded_vec_mut::<Pkcs7>(plain);

    let mut h = HmacSha256::new_from_slice(&mac_key).map_err(|e| e.to_string())?;
    h.update(eph_pk.as_bytes());
    h.update(pq_ct.as_slice());
    h.update(&iv);
    h.update(&cipher);
    let tag = h.finalize().into_bytes();

    crate::bitwarden::crypto::wipe(&mut enc_key);
    crate::bitwarden::crypto::wipe(&mut mac_key);

    Ok(format!(
        "psb-pqc1.{}.{}.{}.{}.{}",
        B64.encode(eph_pk.as_bytes()),
        B64.encode(pq_ct.as_slice()),
        B64.encode(iv),
        B64.encode(cipher),
        B64.encode(tag),
    ))
}

/// Decrypts a `psb-pqc1.*` payload using the recipient's `SecretBundle`.
pub fn open(sec_bundle: &SecretBundle, sealed: &str) -> Result<Vec<u8>, String> {
    let parts: Vec<&str> = sealed.split('.').collect();
    if parts.len() != 6 || parts[0] != "psb-pqc1" {
        return Err("unsupported PQC payload format".into());
    }
    let eph_pk_b = B64.decode(parts[1]).map_err(|_| "bad eph key")?;
    let pq_ct_b = B64.decode(parts[2]).map_err(|_| "bad pq ciphertext")?;
    let iv_b = B64.decode(parts[3]).map_err(|_| "bad iv")?;
    let cipher = B64.decode(parts[4]).map_err(|_| "bad ciphertext")?;
    let tag = B64.decode(parts[5]).map_err(|_| "bad mac")?;

    let eph_arr: [u8; X25519_LEN] = eph_pk_b.try_into().map_err(|_| "bad eph length")?;
    let pq_ct: ml_kem::Ciphertext<MlKem768> = pq_ct_b
        .as_slice()
        .try_into()
        .map_err(|_| "bad ML-KEM ciphertext length")?;
    if pq_ct.len() != MLKEM_CT_LEN {
        return Err("bad ML-KEM ciphertext length".into());
    }

    let dk_arr: ml_kem::Encoded<Dk768> = sec_bundle
        .mlkem_dk
        .as_slice()
        .try_into()
        .map_err(|_| "invalid ML-KEM-768 decapsulation key")?;
    let dk = Dk768::from_bytes(&dk_arr);
    let pq_ss = dk
        .decapsulate(&pq_ct)
        .map_err(|_| "ML-KEM decapsulation failed")?;

    let x_sk = X25519Secret::from(sec_bundle.x25519);
    let x_ss = x_sk.diffie_hellman(&X25519Public::from(eph_arr));

    let (mut enc_key, mut mac_key) = derive_keys(x_ss.as_bytes(), pq_ss.as_slice());

    let mut h = HmacSha256::new_from_slice(&mac_key).map_err(|e| e.to_string())?;
    h.update(&eph_arr);
    h.update(pq_ct.as_slice());
    h.update(&iv_b);
    h.update(&cipher);
    h.verify_slice(&tag)
        .map_err(|_| "PQC authentication failed".to_string())?;

    let iv: [u8; 16] = iv_b.try_into().map_err(|_| "bad IV length")?;
    let plain = cbc::Decryptor::<Aes256>::new(&enc_key.into(), &iv.into())
        .decrypt_padded_vec_mut::<Pkcs7>(&cipher)
        .map_err(|_| "PQC decryption failed".to_string());

    crate::bitwarden::crypto::wipe(&mut enc_key);
    crate::bitwarden::crypto::wipe(&mut mac_key);
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_pqc_hybrid() {
        let (pub_b, sec_b) = generate_keypair();
        let pub_rt = PublicBundle::from_bytes(&pub_b.to_bytes()).unwrap();
        let msg = b"PS Browser quantum-safe vault payload";
        let sealed = seal(&pub_rt, msg).unwrap();
        assert!(sealed.starts_with("psb-pqc1."));
        let opened = open(&sec_b, &sealed).unwrap();
        assert_eq!(opened, msg);
    }

    #[test]
    fn rejects_tamper_and_wrong_key() {
        let (pub_b, sec_b) = generate_keypair();
        let (_, other_sec) = generate_keypair();
        let sealed = seal(&pub_b, b"secret").unwrap();
        assert!(open(&other_sec, &sealed).is_err());

        let mut parts: Vec<String> = sealed.split('.').map(String::from).collect();
        let mut ct = B64.decode(&parts[4]).unwrap();
        ct[0] ^= 1;
        parts[4] = B64.encode(ct);
        assert!(open(&sec_b, &parts.join(".")).is_err());
    }
}
