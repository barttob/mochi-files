//! SHA-256 of what comes in pieces, by Windows' own cryptography: files too large to be in memory whole are told apart by it.

use windows::Win32::Security::Cryptography::{
    BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptHashData,
};

pub struct Digest(BCRYPT_HASH_HANDLE);

impl Digest {
    pub fn new() -> crate::Result<Self> {
        let mut handle = BCRYPT_HASH_HANDLE::default();
        // SAFETY: the handle outlives the call, and Windows keeps the room for it itself when it is given none.
        unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut handle, None, None, 0) }.ok()?;
        Ok(Self(handle))
    }

    pub fn add(&mut self, bytes: &[u8]) -> crate::Result<()> {
        // SAFETY: the handle is one until this is dropped.
        unsafe { BCryptHashData(self.0, bytes, 0) }.ok()
    }

    pub fn end(self) -> crate::Result<[u8; 32]> {
        let mut out = [0; 32];
        // SAFETY: as above, and the room is that of a SHA-256.
        unsafe { BCryptFinishHash(self.0, &mut out, 0) }.ok()?;
        Ok(out)
    }
}

impl Drop for Digest {
    fn drop(&mut self) {
        // SAFETY: nobody has the handle after this.
        let _ = unsafe { BCryptDestroyHash(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_give_the_standard_digest() {
        let mut digest = Digest::new().unwrap();
        for piece in ["a", "", "bc"] {
            digest.add(piece.as_bytes()).unwrap();
        }
        let hex: String = digest.end().unwrap().iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
