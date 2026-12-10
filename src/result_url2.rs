use std::{collections::BTreeMap, fmt};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rust_decimal::Decimal;
use rustls_pki_types::{CertificateDer, pem::PemObject};
use serde::{Deserialize, Deserializer};
use time::OffsetDateTime;

use crate::{Client, Environment, Error, InvoiceId};

/// явно доверенный сертификат для локальной проверки RS256
///
/// сертификат используется как закреплённый публичный ключ, без проверки цепочки,
/// срока действия или отзыва, его происхождение и обновление контролирует приложение
#[derive(Clone)]
pub struct ResultUrl2Verifier {
    certificate: CertificateDer<'static>,
}

impl ResultUrl2Verifier {
    /// принимает ровно один сертификат X.509 в PEM, без загрузки из сети
    pub fn from_pem(pem: &[u8]) -> Result<Self, Error> {
        let mut certificates = CertificateDer::pem_slice_iter(pem);
        let certificate = certificates
            .next()
            .ok_or(Error::InvalidResultUrl2Certificate)?
            .map_err(|_| Error::InvalidResultUrl2Certificate)?;
        if certificates.next().is_some() {
            return Err(Error::InvalidResultUrl2Certificate);
        }
        Self::from_certificate(certificate)
    }

    /// принимает сертификат X.509 в DER, без загрузки из сети
    pub fn from_der(der: &[u8]) -> Result<Self, Error> {
        Self::from_certificate(CertificateDer::from(der.to_vec()))
    }

    fn from_certificate(certificate: CertificateDer<'static>) -> Result<Self, Error> {
        webpki::EndEntityCert::try_from(&certificate)
            .map_err(|_| Error::InvalidResultUrl2Certificate)?;
        Ok(Self { certificate })
    }

    fn verify(&self, input: &[u8], signature: &[u8]) -> Result<(), Error> {
        let certificate = webpki::EndEntityCert::try_from(&self.certificate)
            .map_err(|_| Error::InvalidResultUrl2Certificate)?;
        certificate
            .verify_signature(
                webpki::aws_lc_rs::RSA_PKCS1_2048_8192_SHA256,
                input,
                signature,
            )
            .map_err(|_| Error::InvalidSignature)
    }
}

impl fmt::Debug for ResultUrl2Verifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResultUrl2Verifier").finish_non_exhaustive()
    }
}

/// состояние из проверенного уведомления, HOLD не означает списание денег
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub enum ResultUrl2State {
    /// средства удержаны, окончательное списание не подтверждено
    #[serde(rename = "HOLD")]
    Held,
    /// уведомление содержит состояние OK
    #[serde(rename = "OK")]
    Succeeded,
    /// неизвестное строковое состояние, не считается успешным платежом
    #[serde(untagged)]
    Unknown(String),
}

impl ResultUrl2State {
    /// проверяет именно HOLD
    pub fn is_held(&self) -> bool {
        self == &Self::Held
    }

    /// проверяет именно OK
    pub fn is_succeeded(&self) -> bool {
        self == &Self::Succeeded
    }
}

/// подписанные данные ResultURL2 после проверки сертификатом и сопоставления магазина
///
/// перед изменением заказа приложение проверяет сумму, состояние, время и идемпотентность
#[derive(Clone, Debug)]
pub struct VerifiedResultUrl2 {
    shop: String,
    op_key: String,
    invoice_id: InvoiceId,
    raw_invoice_id: String,
    payment_method: String,
    inc_sum: Decimal,
    raw_inc_sum: String,
    state: ResultUrl2State,
    version: String,
    timestamp: OffsetDateTime,
}

impl VerifiedResultUrl2 {
    /// возвращает проверенный идентификатор магазина
    pub fn shop(&self) -> &str {
        &self.shop
    }

    /// возвращает ключ операции, не UUID счёта Invoice API
    pub fn op_key(&self) -> &str {
        &self.op_key
    }

    /// возвращает номер счёта магазина
    pub fn invoice_id(&self) -> InvoiceId {
        self.invoice_id
    }

    /// возвращает подписанный способ оплаты
    pub fn payment_method(&self) -> &str {
        &self.payment_method
    }

    /// возвращает точную сумму клиента incSum, не сумму зачисления магазину
    pub fn inc_sum(&self) -> Decimal {
        self.inc_sum
    }

    /// возвращает incSum в исходном строковом формате
    pub fn raw_inc_sum(&self) -> &str {
        &self.raw_inc_sum
    }

    /// возвращает состояние, различая удержание средств и OK
    pub fn state(&self) -> &ResultUrl2State {
        &self.state
    }

    /// возвращает подписанную версию формата уведомления
    pub fn version(&self) -> &str {
        &self.version
    }

    /// возвращает подписанное время UTC без автоматической проверки давности
    pub fn timestamp(&self) -> OffsetDateTime {
        self.timestamp
    }

    /// формирует OK с исходным invId, возвращайте только после сохранения результата
    pub fn acknowledgement(&self) -> String {
        format!("OK{}", self.raw_invoice_id)
    }
}

#[derive(Deserialize)]
struct JoseHeader {
    alg: String,
    #[serde(default, deserialize_with = "present_string")]
    typ: Option<String>,
    #[serde(flatten)]
    extensions: BTreeMap<String, serde_json::Value>,
}

fn present_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
struct Payload {
    header: NotificationHeader,
    data: NotificationData,
}

#[derive(Deserialize)]
struct NotificationHeader {
    #[serde(rename = "type")]
    kind: String,
    version: String,
    timestamp: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NotificationData {
    shop: String,
    op_key: String,
    inv_id: String,
    payment_method: String,
    inc_sum: String,
    state: ResultUrl2State,
}

impl Client {
    /// проверяет исходное application/json тело ResultURL2, содержащее одну строку JWS
    ///
    /// доступно только в Production, не выполняет сетевых запросов и не меняет заказ
    pub fn verify_result2(
        &self,
        body: &[u8],
        verifier: &ResultUrl2Verifier,
    ) -> Result<VerifiedResultUrl2, Error> {
        self.ensure_result2_environment()?;
        let token: String = serde_json::from_slice(body)
            .map_err(|_| Error::InvalidResultUrl2("expected one JSON string containing JWS"))?;
        self.verify_result2_jws(&token, verifier)
    }

    /// проверяет уже извлечённый компактный JWS без JSON-кавычек и предварительного декодирования
    ///
    /// подпись RS256 проверяется по исходным частям JWS до разбора бизнес-данных
    pub fn verify_result2_jws(
        &self,
        token: &str,
        verifier: &ResultUrl2Verifier,
    ) -> Result<VerifiedResultUrl2, Error> {
        self.ensure_result2_environment()?;
        let mut parts = token.split('.');
        let encoded_header = parts
            .next()
            .ok_or(Error::InvalidResultUrl2("missing JWS header"))?;
        let encoded_payload = parts
            .next()
            .ok_or(Error::InvalidResultUrl2("missing JWS payload"))?;
        let encoded_signature = parts
            .next()
            .ok_or(Error::InvalidResultUrl2("missing JWS signature"))?;
        if parts.next().is_some() {
            return Err(Error::InvalidResultUrl2("expected exactly three JWS parts"));
        }
        let header = decode_part(encoded_header)?;
        let payload = decode_part(encoded_payload)?;
        let signature = decode_part(encoded_signature)?;
        let header: JoseHeader = serde_json::from_slice(&header)
            .map_err(|_| Error::InvalidResultUrl2("invalid JOSE header"))?;
        if header.alg != "RS256" {
            return Err(Error::InvalidResultUrl2("only RS256 is supported"));
        }
        if header.typ.as_deref().is_some_and(|typ| typ != "JWT") {
            return Err(Error::InvalidResultUrl2("unsupported JOSE typ"));
        }
        if header.extensions.contains_key("crit") || header.extensions.contains_key("b64") {
            return Err(Error::InvalidResultUrl2("unsupported JWS extension"));
        }
        let signed_len = encoded_header.len() + 1 + encoded_payload.len();
        verifier.verify(&token.as_bytes()[..signed_len], &signature)?;
        let payload: Payload = serde_json::from_slice(&payload)
            .map_err(|_| Error::InvalidResultUrl2("invalid notification payload"))?;
        let header = payload.header;
        let data = payload.data;
        if header.kind != "PaymentStateNotification" {
            return Err(Error::InvalidResultUrl2("unsupported notification type"));
        }
        if header.version.is_empty() || data.op_key.trim().is_empty() {
            return Err(Error::InvalidResultUrl2("empty version or opKey"));
        }
        if data.shop != self.merchant_login {
            return Err(Error::ResultUrl2MerchantMismatch);
        }
        let timestamp = header
            .timestamp
            .parse::<i64>()
            .ok()
            .and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok())
            .ok_or(Error::InvalidResultUrl2("invalid Unix timestamp"))?;
        if data.inv_id.is_empty() || !data.inv_id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Error::InvalidInvoiceId);
        }
        let invoice_id = InvoiceId::new(data.inv_id.parse().map_err(|_| Error::InvalidInvoiceId)?)?;
        let inc_sum = Decimal::from_str_exact(&data.inc_sum)
            .map_err(|_| Error::InvalidResultUrl2("incSum cannot be represented exactly"))?;
        Ok(VerifiedResultUrl2 {
            shop: data.shop,
            op_key: data.op_key,
            invoice_id,
            raw_invoice_id: data.inv_id,
            payment_method: data.payment_method,
            inc_sum,
            raw_inc_sum: data.inc_sum,
            state: data.state,
            version: header.version,
            timestamp,
        })
    }

    fn ensure_result2_environment(&self) -> Result<(), Error> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("ResultURL2"));
        }
        Ok(())
    }
}

fn decode_part(value: &str) -> Result<Vec<u8>, Error> {
    if value.is_empty() {
        return Err(Error::InvalidResultUrl2("empty JWS part"));
    }
    URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| Error::InvalidResultUrl2("invalid base64url JWS part"))
}
