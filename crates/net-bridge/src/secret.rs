use inv_core::{ApiError, ApiResult};
use ring::rand::{SecureRandom, SystemRandom};
use subtle::ConstantTimeEq;

fn random<const N: usize>() -> ApiResult<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| ApiError::internal("Windows could not provide random numbers. Restart the computer."))?;
    Ok(bytes)
}

/// 128 random bits as hex.
pub fn token() -> ApiResult<String> {
    Ok(random::<16>()?.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn six_digits() -> ApiResult<String> {
    Ok(format!("{:06}", u32::from_le_bytes(random()?) % 1_000_000))
}

/// Takes the same time wherever the first difference is.
pub fn matches(given: &str, secret: &str) -> bool {
    given.as_bytes().ct_eq(secret.as_bytes()).into()
}
