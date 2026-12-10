use serde::Deserialize;

use crate::{ApiError, Client, CustomParameters, Environment, Error, signature};

const ENDPOINT: &str = "https://services.robokassa.ru/SMS/";

/// параметры SMS, реквизиты магазина и подпись добавляет клиент
#[derive(Clone, Debug)]
pub struct SmsRequest {
    phone: String,
    message: String,
}

impl SmsRequest {
    /// задаёт международный номер без плюса и текст UTF-8 длиной до 128 символов
    pub fn new(phone: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            phone: phone.into(),
            message: message.into(),
        }
    }
}

/// успешная обработка запроса SMS-сервисом, не подтверждение доставки сообщения
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SmsAccepted {
    /// доступное количество SMS после запроса, если сервер передал остаток
    pub count: Option<u64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SmsResult {
    Boolean(bool),
    Integer(i64),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireResponse {
    result: SmsResult,
    count: Option<u64>,
    error_code: Option<i32>,
    error_message: Option<String>,
}

impl Client {
    /// отправляет SMS методом POST с подписью паролем №1, только в Production
    ///
    /// услуга должна быть подключена магазину, автоматические повторы не выполняются
    /// таймаут или разрыв связи не означают, что SMS не была отправлена
    pub async fn send_sms(&self, request: &SmsRequest) -> Result<SmsAccepted, ApiError> {
        self.send_sms_at(request, ENDPOINT).await
    }

    fn sms_fields(&self, request: &SmsRequest) -> Result<Vec<(&'static str, String)>, Error> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("SMS"));
        }
        if request.phone.is_empty() || !request.phone.bytes().all(|c| c.is_ascii_digit()) {
            return Err(Error::InvalidParameter("phone"));
        }
        if request.message.chars().count() > 128 {
            return Err(Error::InvalidParameter("message"));
        }
        let signature = self.hash_algorithm.sign(
            &[&self.merchant_login, &request.phone, &request.message],
            &self.password1,
            &CustomParameters::new(),
        );
        Ok(vec![
            ("login", self.merchant_login.clone()),
            ("phone", request.phone.clone()),
            ("message", request.message.clone()),
            ("signature", signature::hex(&signature)),
        ])
    }

    async fn send_sms_at(
        &self,
        request: &SmsRequest,
        endpoint: &str,
    ) -> Result<SmsAccepted, ApiError> {
        let fields = self.sms_fields(request)?;
        let body = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(&fields)
            .finish();
        let request = self
            .http_client
            .post(endpoint)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .header(reqwest::header::ACCEPT, "application/json")
            .body(body);
        let body = self.execute_api_request(request).await?;
        decode_response(&body)
    }
}

fn decode_response(body: &[u8]) -> Result<SmsAccepted, ApiError> {
    let response: WireResponse = serde_json::from_slice(body)?;
    let accepted = match response.result {
        SmsResult::Boolean(value) => value,
        SmsResult::Integer(0) => false,
        SmsResult::Integer(1) => true,
        SmsResult::Integer(_) => return Err(ApiError::InvalidResponse("invalid SMS result")),
    };
    if !accepted || response.error_code.is_some_and(|code| code != 0) {
        return Err(ApiError::SmsRejected {
            code: response.error_code,
            message: response.error_message,
        });
    }
    Ok(SmsAccepted {
        count: response.count,
    })
}

#[cfg(test)]
#[path = "sms_tests.rs"]
mod tests;
