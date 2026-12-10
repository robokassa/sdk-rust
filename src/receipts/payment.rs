use rust_decimal::Decimal;
use serde::{Serialize, Serializer};

use super::{FiscalPaymentMethod, FiscalPaymentObject, FiscalPaymentType};
use crate::{Amount, Error};

/// ставка НДС для параметра Receipt платёжного интерфейса
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum ReceiptTax {
    /// без НДС
    None,
    /// НДС 0%
    Vat0,
    /// НДС 10%
    Vat10,
    /// расчётная ставка 10/110
    Vat110,
    /// НДС 20%
    Vat20,
    /// расчётная ставка 20/120
    Vat120,
    /// НДС 22%
    Vat22,
    /// расчётная ставка 22/122
    Vat122,
    /// НДС 5%
    Vat5,
    /// расчётная ставка 5/105
    Vat105,
    /// НДС 7%
    Vat7,
    /// расчётная ставка 7/107
    Vat107,
}

/// товарная позиция параметра Receipt, Sum является суммой за всё количество
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct PaymentReceiptItem {
    /// название до 128 символов
    pub name: String,
    /// положительное количество
    #[serde(with = "crate::json_decimal")]
    pub quantity: Decimal,
    /// итоговая стоимость позиции, при отсутствии вычисляется по Cost
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "decimal_option"
    )]
    pub sum: Option<Decimal>,
    /// цена одной единицы
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "decimal_option"
    )]
    pub cost: Option<Decimal>,
    /// ставка НДС
    pub tax: ReceiptTax,
    /// признак расчёта, сериализуется в формате платёжного интерфейса
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "payment_enum_option"
    )]
    pub payment_method: Option<FiscalPaymentMethod>,
    /// предмет расчёта, сериализуется в формате платёжного интерфейса
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "payment_enum_option"
    )]
    pub payment_object: Option<FiscalPaymentObject>,
    /// код маркировки
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nomenclature_code: Option<String>,
}

impl PaymentReceiptItem {
    /// создаёт позицию с явно заданной итоговой суммой
    pub fn new(name: impl Into<String>, quantity: Decimal, sum: Decimal, tax: ReceiptTax) -> Self {
        Self {
            name: name.into(),
            quantity,
            sum: Some(sum),
            cost: None,
            tax,
            payment_method: None,
            payment_object: None,
            nomenclature_code: None,
        }
    }

    fn total_minor(&self) -> Result<i128, Error> {
        if self.name.trim().is_empty() || self.name.chars().count() > 128 {
            return Err(Error::InvalidParameter("Receipt.items.name"));
        }
        if self.quantity <= Decimal::ZERO || self.cost.is_some_and(|cost| cost < Decimal::ZERO) {
            return Err(Error::InvalidParameter("Receipt.items quantity or cost"));
        }
        let total = if let Some(sum) = self.sum {
            sum
        } else {
            let cost = self
                .cost
                .ok_or(Error::MissingField("Receipt.items.sum or cost"))?;
            let mut coefficient = cost
                .mantissa()
                .checked_mul(self.quantity.mantissa())
                .ok_or(Error::InvalidParameter("Receipt item total overflow"))?;
            let mut scale = cost.scale() + self.quantity.scale();
            while scale > 0 && coefficient % 10 == 0 {
                coefficient /= 10;
                scale -= 1;
            }
            Decimal::try_from_i128_with_scale(coefficient, scale)
                .map_err(|_| Error::InvalidParameter("Receipt item total precision"))?
        };
        money_minor(total)
    }
}

/// принятый платёж в Receipt, поле type передаётся числом
#[derive(Clone, Debug, Serialize)]
pub struct ReceiptPayment {
    /// вид оплаты
    #[serde(rename = "type", serialize_with = "numeric_payment_type")]
    pub payment_type: FiscalPaymentType,
    /// сумма этого вида оплаты с точностью до двух знаков
    #[serde(with = "crate::json_decimal")]
    pub sum: Decimal,
}

/// фискальные данные обычной оплаты, SDK кодирует их и включает в подпись
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct PaymentReceipt {
    /// система налогообложения в формате платёжной формы, например usn_income
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sno: Option<String>,
    /// непустой список позиций
    pub items: Vec<PaymentReceiptItem>,
    /// необязательное распределение суммы по типам оплаты
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub payments: Vec<ReceiptPayment>,
}

impl PaymentReceipt {
    /// создаёт чек без переопределения настроек налогообложения магазина
    pub fn new(items: Vec<PaymentReceiptItem>) -> Self {
        Self {
            sno: None,
            items,
            payments: Vec::new(),
        }
    }

    pub(crate) fn validate(&self, amount: Amount) -> Result<(), Error> {
        if self.items.is_empty() {
            return Err(Error::MissingField("Receipt.items"));
        }
        let total = self.items.iter().try_fold(0_i128, |total, item| {
            total
                .checked_add(item.total_minor()?)
                .ok_or(Error::InvalidParameter("Receipt total overflow"))
        })?;
        if total == 0 {
            return Err(Error::InvalidParameter("Receipt total must be positive"));
        }
        let expected = if self.payments.is_empty() {
            let value = Decimal::from_str_exact(&amount.payment_value()?)
                .map_err(|_| Error::InvalidAmount)?;
            money_minor(value)?
        } else {
            self.payments.iter().try_fold(0_i128, |total, payment| {
                total
                    .checked_add(money_minor(payment.sum)?)
                    .ok_or(Error::InvalidParameter("Receipt payments overflow"))
            })?
        };
        if total != expected {
            return Err(Error::InvalidParameter(
                "Receipt items total does not match payments or OutSum",
            ));
        }
        Ok(())
    }

    pub(crate) fn encoded_value(&self, amount: Amount) -> Result<String, Error> {
        self.validate(amount)?;
        let json = serde_json::to_string(self)
            .map_err(|_| Error::InvalidParameter("Receipt serialization"))?;
        Ok(form_urlencoded::byte_serialize(json.as_bytes()).collect())
    }
}

pub(super) fn money_minor(value: Decimal) -> Result<i128, Error> {
    let value = value.normalize();
    if value < Decimal::ZERO || value.scale() > 2 {
        return Err(Error::InvalidParameter(
            "Receipt money must be nonnegative with at most two fractional digits",
        ));
    }
    value
        .mantissa()
        .checked_mul(10_i128.pow(2 - value.scale()))
        .ok_or(Error::InvalidParameter("Receipt amount overflow"))
}

pub(super) fn decimal_option<S: Serializer>(
    value: &Option<Decimal>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => crate::json_decimal::serialize(value, serializer),
        None => serializer.serialize_none(),
    }
}

fn numeric_payment_type<S: Serializer>(
    value: &FiscalPaymentType,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_u8(value.code())
}

fn payment_enum_option<T: Serialize, S: Serializer>(
    value: &Option<T>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let Some(value) = value else {
        return serializer.serialize_none();
    };
    let name = serde_json::to_value(value).map_err(serde::ser::Error::custom)?;
    let name = name
        .as_str()
        .ok_or_else(|| serde::ser::Error::custom("expected a fiscal enum"))?;
    let mut lower = String::new();
    for (index, c) in name.chars().enumerate() {
        if index > 0 && c.is_ascii_uppercase() {
            lower.push('_');
        }
        lower.push(c.to_ascii_lowercase());
    }
    if lower == "non_operating_gain" {
        lower = "non-operating_gain".into();
    }
    serializer.serialize_str(&lower)
}
