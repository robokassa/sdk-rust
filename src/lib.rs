#![cfg_attr(feature = "http", doc = include_str!("../README.md"))]
#![cfg_attr(
    not(feature = "http"),
    doc = r#"
SDK для приёма платежей через Robokassa

Без feature `http` доступны платёжные ссылки и формы, сохранённые карты,
проверка ResultURL и SuccessURL. Feature `receipt` добавляет модели чека.
Сетевые методы и проверка ResultURL2 включаются через feature `http`.

```rust
use robokassa::{Client, Environment, HashAlgorithm, InvoiceId, PaymentRequest};

fn main() -> Result<(), robokassa::Error> {
    let client = Client::builder()
        .merchant_login("your-shop")
        .password1("your-test-password-1")
        .password2("your-test-password-2")
        .environment(Environment::Test)
        .hash_algorithm(HashAlgorithm::Md5)
        .build()?;
    let request = PaymentRequest::new("100.00".parse()?)
        .invoice_id(InvoiceId::new(1001)?);
    let url = client.build_payment_url(&request)?;
    assert!(url.starts_with("https://auth.robokassa.ru/"));
    Ok(())
}
```
"#
)]

mod amount;
mod client;
mod error;
mod notification;
mod payment;
mod signature;
mod types;

/// сборка оплаты по сохранённой карте с токеном исходной операции
pub mod saved_card;

#[cfg(feature = "receipt")]
mod json_decimal;
#[cfg(feature = "http")]
mod transport;

/// счета Invoice API и связанные типы запросов и ответов
#[cfg(feature = "http")]
pub mod invoices;

/// состояние платёжной операции через XML API
#[cfg(feature = "http")]
pub mod operations;

/// справочник доступных способов оплаты через XML GetCurrencies
#[cfg(feature = "http")]
pub mod currencies;

/// отправка SMS через дополнительный сервис Robokassa
#[cfg(feature = "http")]
pub mod sms;

/// локальная сборка прямого перехода к выбранному способу оплаты
#[cfg(feature = "http")]
pub mod direct_payment;

/// денежные возвраты и состояние заявок на возврат
#[cfg(feature = "http")]
pub mod refunds;

/// подтверждение и отмена двухстадийных платежей
#[cfg(feature = "http")]
pub mod holding;

/// дочерние списания по рекуррентным платежам
#[cfg(feature = "http")]
pub mod recurring;

/// локальная проверка JWS-уведомлений ResultURL2 с явным доверенным сертификатом
#[cfg(feature = "http")]
pub mod result_url2;

/// фискализация при оплате и API регистрации и получения чеков
#[cfg(feature = "receipt")]
pub mod receipts;

#[cfg(feature = "http")]
pub use transport::ApiError;

pub use amount::Amount;
pub use client::{Client, ClientBuilder, Environment};
pub use error::Error;
pub use notification::{VerifiedPayment, VerifiedSuccessRedirect};
pub use payment::{Culture, PaymentForm, PaymentRequest};
pub use signature::HashAlgorithm;
pub use types::{CustomParameters, InvoiceId};

#[cfg(all(test, feature = "http"))]
mod test_http;
