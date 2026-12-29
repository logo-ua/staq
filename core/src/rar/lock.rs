//! Locks of RAR 5 archives: the key is made from the password slowly, so that
//! guessing takes long, and AES closes the files and, if wanted, their names.

use aes::cipher::{Array, BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use std::io;

/// The password goes round two to the power of this many times.
const ROUNDS: u8 = 15;

pub type Iv = [u8; 16];
pub type Cipher = cbc::Encryptor<aes::Aes256>;
pub type Opener = cbc::Decryptor<aes::Aes256>;

pub struct Lock {
    rounds: u8,
    salt: [u8; 16],
    key: [u8; 32],
    sums: [u8; 32],
    /// Tells a wrong password from a right one.
    check: [u8; 12],
}

pub fn random() -> io::Result<Iv> {
    let mut iv = [0; 16];
    getrandom::fill(&mut iv).map_err(io::Error::other)?;
    Ok(iv)
}

impl Lock {
    pub fn new(password: &str) -> io::Result<Self> {
        Ok(Self::with(password, random()?, ROUNDS))
    }

    /// The lock somebody else has made, if this is the password for it. `record` is
    /// what an archive or a file tells about its lock; a file has something of its
    /// own in the middle.
    pub fn known(password: &str, record: &[u8], of_file: bool) -> Option<Self> {
        let [0, flags, rounds @ ..=24, rest @ ..] = record else { return None };
        let salt = rest.first_chunk()?;
        let check = rest.get(if of_file { 32 } else { 16 }..)?;
        let lock = Self::with(password, *salt, *rounds);
        // not everybody says how to tell a wrong password
        (flags & 1 == 0 || check == lock.check).then_some(lock)
    }

    fn with(password: &str, salt: [u8; 16], rounds: u8) -> Self {
        let hash = Hmac::<Sha256>::new_from_slice(password.as_bytes()).unwrap();
        let once = |data: &[u8]| <[u8; 32]>::from(hash.clone().chain_update(data).finalize().into_bytes());
        let mut now = once(&[&salt[..], &[0, 0, 0, 1]].concat());
        let mut all = now;
        let mut round = |times: u32| {
            for _ in 0..times {
                now = once(&now);
                all.iter_mut().zip(now).for_each(|(a, n)| *a ^= n);
            }
            all
        };
        let key = round((1 << rounds) - 1);
        let sums = round(16);
        let mut check = [0; 12];
        round(16).iter().enumerate().for_each(|(i, b)| check[i % 8] ^= b);
        let sum = Sha256::digest(&check[..8]);
        check[8..].copy_from_slice(&sum[..4]);
        Self { rounds, salt, key, sums, check }
    }

    /// What a file says about its lock. `sums` when its checksum is closed as well.
    pub fn record(&self, iv: &Iv, sums: bool) -> Vec<u8> {
        [&[1, 0, 1 | (sums as u8) << 1, self.rounds][..], &self.salt, iv, &self.check].concat()
    }

    /// The same for an archive with hidden names.
    pub fn whole(&self) -> Vec<u8> {
        [&[0, 1, self.rounds][..], &self.salt, &self.check].concat()
    }

    /// A plain checksum would tell what is in a small file.
    pub fn sum(&self, crc: u32) -> u32 {
        let hash = Hmac::<Sha256>::new_from_slice(&self.sums).unwrap();
        let long = hash.chain_update(crc.to_le_bytes()).finalize().into_bytes();
        long.chunks(4).fold(0, |all, part| all ^ u32::from_le_bytes(part.try_into().unwrap()))
    }

    pub fn cipher(&self, iv: &Iv) -> Cipher {
        Cipher::new(&self.key.into(), &(*iv).into())
    }
    pub fn opener(&self, iv: &Iv) -> Opener {
        Opener::new(&self.key.into(), &(*iv).into())
    }
}

/// Closes data in place; its length has to be a multiple of 16.
pub fn close(cipher: &mut Cipher, data: &mut [u8]) {
    let (blocks, rest) = Array::slice_as_chunks_mut(data);
    debug_assert!(rest.is_empty());
    cipher.encrypt_blocks(blocks);
}
pub fn open(cipher: &mut Opener, data: &mut [u8]) {
    let (blocks, rest) = Array::slice_as_chunks_mut(data);
    debug_assert!(rest.is_empty());
    cipher.decrypt_blocks(blocks);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_known_from_an_archive_of_winrar() {
        // "pass", as `rar a -ppass` closed an empty file and one with a line of text
        let salt = 0x3051462182d75f8a8eb28d4bc806c019u128.to_be_bytes();
        let lock = Lock::with("pass", salt, ROUNDS);
        assert_eq!(lock.check, [0xbd, 0x02, 0xb6, 0x9d, 0xc9, 0xb5, 0x23, 0xba, 0xbc, 0x0b, 0x5a, 0x67]);
        assert_eq!(lock.sum(0), 0x56be_b9cb);
        assert_eq!(lock.sum(0xfcc2_2ee8), 0xb736_b438);
    }
}
