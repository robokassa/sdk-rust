use md5::{Digest, Md5};
use ripemd::Ripemd160;
use sha1::Sha1;
use sha2::{Sha256, Sha384, Sha512};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::{CustomParameters, Error};

/// алгоритм подписи, совпадающий с настройками магазина
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HashAlgorithm {
    /// MD5 для совместимости с платёжным протоколом
    Md5,
    /// RIPEMD-160
    Ripemd160,
    /// SHA-1
    Sha1,
    /// SHA-256
    Sha256,
    /// SHA-384
    Sha384,
    /// SHA-512
    Sha512,
}

impl HashAlgorithm {
    pub(crate) fn digest(self, input: &[u8]) -> Vec<u8> {
        match self {
            Self::Md5 => Md5::digest(input).to_vec(),
            Self::Ripemd160 => Ripemd160::digest(input).to_vec(),
            Self::Sha1 => Sha1::digest(input).to_vec(),
            Self::Sha256 => Sha256::digest(input).to_vec(),
            Self::Sha384 => Sha384::digest(input).to_vec(),
            Self::Sha512 => Sha512::digest(input).to_vec(),
        }
    }

    pub(crate) fn sign(
        self,
        fields: &[&str],
        password: &str,
        custom: &CustomParameters,
    ) -> Vec<u8> {
        let mut input = Zeroizing::new(fields.join(":"));
        let suffix_len = custom
            .iter()
            .map(|(name, value)| name.len() + value.len() + 2)
            .sum::<usize>();
        input.reserve(1 + password.len() + suffix_len);
        input.push(':');
        input.push_str(password);
        for (name, value) in custom.iter() {
            input.push(':');
            input.push_str(name);
            input.push('=');
            input.push_str(value);
        }
        self.digest(input.as_bytes())
    }

    pub(crate) fn verify(self, expected: &[u8], signature: &str) -> Result<(), Error> {
        if signature.len() != expected.len() * 2
            || !signature.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err(Error::InvalidSignature);
        }
        let decoded: Result<Vec<_>, _> = (0..signature.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&signature[i..i + 2], 16))
            .collect();
        let decoded = decoded.map_err(|_| Error::InvalidSignature)?;
        if bool::from(expected.ct_eq(&decoded)) {
            Ok(())
        } else {
            Err(Error::InvalidSignature)
        }
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;

    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(output, "{byte:02x}");
    }
    output
}
