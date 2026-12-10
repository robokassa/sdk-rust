use std::{fmt, str::FromStr};

use rust_decimal::Decimal;

use crate::Error;

/// точная положительная сумма с точностью до шести знаков после точки
///
/// платёжная ссылка допускает до двух значащих дробных знаков, а ResultURL
/// возвращает сумму с шестью знаками, исходная строка уведомления сохраняется отдельно
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Amount(Decimal);

impl Amount {
    #[cfg(feature = "http")]
    pub(crate) fn decimal(self) -> Decimal {
        self.0
    }

    /// создаёт сумму из целого количества копеек
    pub fn from_minor_units(value: u64) -> Result<Self, Error> {
        if value == 0 {
            return Err(Error::InvalidAmount);
        }
        Ok(Self(Decimal::from_i128_with_scale(i128::from(value), 2)))
    }

    pub(crate) fn payment_value(self) -> Result<String, Error> {
        if self.0.normalize().scale() > 2 {
            return Err(Error::InvalidPaymentPrecision);
        }
        Ok(format!("{:.2}", self.0))
    }
}

impl FromStr for Amount {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (whole, fraction) = match value.split_once('.') {
            Some((whole, fraction)) => {
                if fraction.is_empty() || fraction.len() > 6 {
                    return Err(Error::InvalidAmount);
                }
                (whole, fraction)
            }
            None => (value, ""),
        };
        if whole.is_empty()
            || !whole.bytes().all(|c| c.is_ascii_digit())
            || !fraction.bytes().all(|c| c.is_ascii_digit())
        {
            return Err(Error::InvalidAmount);
        }
        let decimal = Decimal::from_str_exact(value).map_err(|_| Error::InvalidAmount)?;
        if decimal <= Decimal::ZERO {
            return Err(Error::InvalidAmount);
        }
        Ok(Self(decimal))
    }
}

impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(feature = "receipt")]
impl serde::Serialize for Amount {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        rust_decimal::serde::arbitrary_precision::serialize(&self.0, serializer)
    }
}

#[cfg(feature = "receipt")]
impl<'de> serde::Deserialize<'de> for Amount {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let decimal = crate::json_decimal::deserialize(deserializer)?;
        if decimal <= Decimal::ZERO || decimal.normalize().scale() > 6 {
            return Err(serde::de::Error::custom(Error::InvalidAmount));
        }
        Ok(Self(decimal))
    }
}
