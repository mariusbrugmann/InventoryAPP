//! What a valid value looks like. Local input and remote events pass the same rules, so
//! no register can hold a value another one would refuse.

use crate::text::optional;
use inv_core::*;

/// Per change. Far beyond any shop, and small enough that sums cannot overflow.
pub const MAX_QUANTITY: i64 = 1_000_000_000;
const MAX_TAX_BP: u32 = 10_000;
const MAX_SEQ: i64 = 999_999_999;
/// The template travels in one sync event, so a logo has to stay well under a request.
const MAX_LOGO_BYTES: usize = 2 * 1024 * 1024;

pub fn quantity(field: &str, value: i64) -> ApiResult<i64> {
    if value.unsigned_abs() > MAX_QUANTITY as u64 {
        return Err(ApiError::invalid(field, "That quantity is too large."));
    }
    Ok(value)
}

pub fn price(field: &str, value: i64) -> ApiResult<i64> {
    if value < 0 {
        return Err(ApiError::invalid(field, "The price cannot be negative."));
    }
    Ok(value)
}

pub fn threshold(field: &str, value: i64) -> ApiResult<i64> {
    if !(0..=MAX_QUANTITY).contains(&value) {
        return Err(ApiError::invalid(field, "The low-stock level must be zero or more."));
    }
    Ok(value)
}

pub fn tax(field: &str, value: u32) -> ApiResult<u32> {
    if value > MAX_TAX_BP {
        return Err(ApiError::invalid(field, "The tax rate must be between 0% and 100%."));
    }
    Ok(value)
}

pub fn required(field: &str, value: &str, message: &str) -> ApiResult<String> {
    optional(Some(value)).ok_or_else(|| ApiError::invalid(field, message))
}

pub fn store_name(value: &str) -> ApiResult<String> {
    required("store_name", value, "Enter a name for the store.")
}

pub fn currency(value: &Currency) -> ApiResult<Currency> {
    let code = value.code.trim().to_ascii_uppercase();
    if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(ApiError::invalid("currency", "A currency code is three letters, for example DKK."));
    }
    if value.decimals > 4 {
        return Err(ApiError::invalid("currency", "A currency can have at most 4 decimals."));
    }
    let symbol = value.symbol.trim().to_owned();
    if symbol.chars().count() > 8 {
        return Err(ApiError::invalid("currency", "The currency symbol can be at most 8 characters."));
    }
    Ok(Currency { code, symbol, ..value.clone() })
}

pub fn template(value: &ReceiptTemplate) -> ApiResult<ReceiptTemplate> {
    if let Some(logo) = &value.logo {
        if !logo.starts_with("data:image/") {
            return Err(ApiError::invalid("logo", "The logo must be an image."));
        }
        if logo.len() > MAX_LOGO_BYTES {
            return Err(ApiError::invalid("logo", "The logo is too large. Choose an image under 1.5 MB."));
        }
    }
    Ok(value.clone())
}

/// Trims every text and turns blank into absent.
pub fn item(draft: &ItemDraft) -> ApiResult<ItemDraft> {
    Ok(ItemDraft {
        name: required("name", &draft.name, "Enter a name for the item.")?,
        sku: draft.sku.trim().into(),
        barcode: optional(draft.barcode.as_deref()),
        brand: draft.brand.trim().into(),
        category: draft.category.trim().into(),
        unit: draft.unit.trim().into(),
        price_minor: price("price_minor", draft.price_minor)?,
        tax_rate_bp: draft.tax_rate_bp.map(|v| tax("tax_rate_bp", v)).transpose()?,
        low_stock_threshold: draft.low_stock_threshold.map(|v| threshold("low_stock_threshold", v)).transpose()?,
    })
}

/// A receipt from another register that is safe to store, print and count from.
pub fn is_sound_receipt(r: &Receipt) -> bool {
    !r.id.is_empty()
        && !r.register_code.is_empty()
        && (1..=MAX_SEQ).contains(&r.seq)
        && currency(&r.currency).is_ok()
        && r.lines.iter().all(|l| quantity("", l.quantity).is_ok())
}
