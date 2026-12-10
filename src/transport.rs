use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Mac, SimpleHmac};
use md5::Md5;
use ripemd::Ripemd160;
use serde::{Serialize, de::DeserializeOwned};
use sha1::Sha1;
use sha2::{Sha256, Sha384, Sha512};
use zeroize::Zeroizing;

use crate::{Client, Error, HashAlgorithm};

const INVOICE_API: &str = "https://services.robokassa.ru/InvoiceServiceWebApi/api";

enum JwtProfile {
    Invoice,
    Fiscal,
}

/// ошибки сетевых методов с причинами транспортных ошибок и ошибок формата
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ApiError {
    /// SMS-сервис отклонил запрос, исходные код и описание сохранены
    #[error("SMS request rejected (code {code:?}): {message:?}")]
    SmsRejected {
        /// код сервера, отсутствие не заменяется произвольным значением
        code: Option<i32>,
        /// описание ошибки, если оно передано
        message: Option<String>,
    },
    /// сервис рекуррентных платежей вернул описание ошибки, итог операции требует сверки
    #[error("recurring request failed (HTTP {status}): {problem:?}")]
    RecurringRejected {
        /// фактический HTTP-статус ответа
        status: u16,
        /// исходное описание ошибки сервера
        problem: Box<crate::recurring::RecurringProblem>,
    },
    /// запрос управления холдом отклонён, перед повтором нужно проверить OpStateExt
    #[error("holding {operation} rejected (HTTP {status}); check OpStateExt before retrying")]
    HoldRejected {
        /// имя метода
        operation: &'static str,
        /// HTTP-статус ответа
        status: u16,
    },
    /// запрос Refund API отклонён, статус HTTP и сообщение сервера сохранены
    #[error("Refund API {operation} failed (HTTP {status}): {message:?}")]
    RefundRejected {
        /// имя метода
        operation: &'static str,
        /// HTTP-статус ответа
        status: u16,
        /// сообщение сервера, если оно передано
        message: Option<String>,
    },
    /// RoboFiscal отклонил Attach или Status, исходные код и описание сохранены
    #[error("RoboFiscal {operation} failed (HTTP {status}, code {code}): {description:?}")]
    RoboFiscalRejected {
        /// имя метода
        operation: &'static str,
        /// HTTP-статус ответа
        status: u16,
        /// код результата RoboFiscal
        code: i32,
        /// описание результата сервера
        description: Option<String>,
    },
    /// запрос API чеков отклонён, ошибки сервера сохранены вместе с HTTP-статусом
    #[error("fiscal API rejected request (HTTP {status}): {errors:?}")]
    FiscalRejected {
        /// HTTP-статус ответа
        status: u16,
        /// ошибки уровня запроса
        errors: Vec<crate::receipts::FiscalError>,
    },
    /// запрос не соответствует контракту
    #[error(transparent)]
    Validation(#[from] Error),
    /// ошибка сети или таймаут с неопределённым результатом операции
    #[error("Robokassa API transport error: {0}")]
    Transport(#[source] reqwest::Error),
    /// сервер вернул неожиданный HTTP-статус
    #[error("Robokassa API returned HTTP {0}")]
    HttpStatus(u16),
    /// сервер отклонил запрос на прикладном уровне
    #[error("Invoice API rejected request: {message}")]
    Rejected {
        /// сообщение Invoice API
        message: String,
    },
    /// данные не удалось сериализовать или разобрать
    #[error("Robokassa API JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// XML не соответствует ожидаемому формату
    #[error("Robokassa XML API parse error: {0}")]
    Xml(#[from] quick_xml::DeError),
    /// XML API вернул ненулевой Result.Code
    #[error("Robokassa XML API rejected request (Result.Code={code}, description={description:?})")]
    XmlRejected {
        /// исходный код результата API, например 3 при отсутствии операции
        code: i32,
        /// описание результата, если оно передано сервером
        description: Option<String>,
    },
    /// ответ не содержит обязательного признака результата
    #[error("invalid Robokassa API response: {0}")]
    InvalidResponse(&'static str),
    /// не удалось инициализировать HMAC
    #[error("could not initialize Robokassa API signature")]
    Signing,
}

impl Client {
    pub(crate) async fn invoice_request<P: Serialize, R: DeserializeOwned>(
        &self,
        operation: &str,
        payload: &P,
    ) -> Result<R, ApiError> {
        self.post_invoice(&format!("{INVOICE_API}/{operation}"), payload)
            .await
    }

    async fn post_invoice<P: Serialize, R: DeserializeOwned>(
        &self,
        url: &str,
        payload: &P,
    ) -> Result<R, ApiError> {
        let token = self.invoice_jwt(payload)?;
        let request = self
            .http_client
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ACCEPT, "application/json")
            .body(serde_json::to_string(&token)?);
        let body = self.execute_api_request(request).await?;
        decode_response(&body)
    }

    pub(crate) async fn execute_api_request(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<Vec<u8>, ApiError> {
        let response = self.execute_api_response(request).await?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(ApiError::HttpStatus(response.status().as_u16()));
        }
        let body = response
            .bytes()
            .await
            .map_err(|error| ApiError::Transport(error.without_url()))?;
        Ok(body.to_vec())
    }

    pub(crate) async fn execute_api_response(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, ApiError> {
        request
            .timeout(self.request_timeout)
            .header(
                reqwest::header::USER_AGENT,
                concat!("robokassa-rust/", env!("CARGO_PKG_VERSION")),
            )
            .send()
            .await
            .map_err(|error| ApiError::Transport(error.without_url()))
    }

    pub(crate) fn invoice_jwt<P: Serialize>(&self, payload: &P) -> Result<String, ApiError> {
        self.signed_jwt(payload, JwtProfile::Invoice)
    }

    pub(crate) fn fiscal_jwt<P: Serialize>(&self, payload: &P) -> Result<String, ApiError> {
        self.signed_jwt(payload, JwtProfile::Fiscal)
    }

    fn signed_jwt<P: Serialize>(
        &self,
        payload: &P,
        profile: JwtProfile,
    ) -> Result<String, ApiError> {
        let alg = match self.hash_algorithm {
            HashAlgorithm::Md5 => "MD5",
            HashAlgorithm::Ripemd160 => "RIPEMD160",
            HashAlgorithm::Sha1 => "SHA1",
            HashAlgorithm::Sha256 if matches!(profile, JwtProfile::Fiscal) => "HS256",
            HashAlgorithm::Sha384 if matches!(profile, JwtProfile::Fiscal) => "HS384",
            HashAlgorithm::Sha512 if matches!(profile, JwtProfile::Fiscal) => "HS512",
            HashAlgorithm::Sha256 => "SHA256",
            HashAlgorithm::Sha384 => "SHA384",
            HashAlgorithm::Sha512 => "SHA512",
        };
        let mut key = Zeroizing::new(String::with_capacity(
            self.merchant_login.len() + 1 + self.password1.len(),
        ));
        key.push_str(&self.merchant_login);
        key.push(':');
        key.push_str(&self.password1);
        encode_jwt(payload, self.hash_algorithm, alg, key.as_bytes())
    }
}

pub(crate) fn encode_jwt<P: Serialize>(
    payload: &P,
    algorithm: HashAlgorithm,
    alg: &'static str,
    key: &[u8],
) -> Result<String, ApiError> {
    #[derive(Serialize)]
    struct Header {
        typ: &'static str,
        alg: &'static str,
    }
    let header = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&Header { typ: "JWT", alg })?);
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(payload)?);
    let input = format!("{header}.{payload}");
    macro_rules! sign {
        ($digest:ty) => {{
            let mut mac =
                SimpleHmac::<$digest>::new_from_slice(key).map_err(|_| ApiError::Signing)?;
            mac.update(input.as_bytes());
            mac.finalize().into_bytes().to_vec()
        }};
    }
    let signature = match algorithm {
        HashAlgorithm::Md5 => sign!(Md5),
        HashAlgorithm::Ripemd160 => sign!(Ripemd160),
        HashAlgorithm::Sha1 => sign!(Sha1),
        HashAlgorithm::Sha256 => sign!(Sha256),
        HashAlgorithm::Sha384 => sign!(Sha384),
        HashAlgorithm::Sha512 => sign!(Sha512),
    };
    Ok(format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature)))
}

fn decode_response<R: DeserializeOwned>(body: &[u8]) -> Result<R, ApiError> {
    let response: serde_json::Value = serde_json::from_slice(body)?;
    match response
        .get("isSuccess")
        .and_then(serde_json::Value::as_bool)
    {
        Some(true) => Ok(serde_json::from_value(response)?),
        Some(false) => {
            let message = response
                .get("message")
                .and_then(serde_json::Value::as_str)
                .ok_or(ApiError::InvalidResponse(
                    "missing message in rejected response",
                ))?;
            Err(ApiError::Rejected {
                message: message.to_owned(),
            })
        }
        None => Err(ApiError::InvalidResponse("missing or invalid isSuccess")),
    }
}

#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;
