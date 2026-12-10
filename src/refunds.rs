use std::{fmt, str::FromStr};

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    Amount, ApiError, Client, Environment, Error, HashAlgorithm, invoices::InvoiceItem,
    transport::encode_jwt,
};

const REFUND_API: &str = "https://services.robokassa.ru/RefundService/Refund";

/// алгоритм API возвратов, независимый от алгоритма платёжной подписи магазина
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum RefundAlgorithm {
    /// алгоритм HMAC-SHA256
    #[default]
    Hs256,
    /// алгоритм HMAC-SHA384
    Hs384,
    /// алгоритм HMAC-SHA512
    Hs512,
}

impl RefundAlgorithm {
    fn jwt_parts(self) -> (HashAlgorithm, &'static str) {
        match self {
            Self::Hs256 => (HashAlgorithm::Sha256, "HS256"),
            Self::Hs384 => (HashAlgorithm::Sha384, "HS384"),
            Self::Hs512 => (HashAlgorithm::Sha512, "HS512"),
        }
    }
}

/// идентификатор UUID заявки на денежный возврат, отдельный от UUID счёта
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RefundRequestId(Uuid);

impl FromStr for RefundRequestId {
    type Err = uuid::Error;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value.parse().map(Self)
    }
}

impl fmt::Display for RefundRequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// запрос полного или частичного денежного возврата
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct CreateRefundRequest {
    /// ключ исходной платёжной операции из OpStateExt или ResultURL2
    pub op_key: String,
    /// сумма частичного возврата, отсутствие означает полный возврат
    #[serde(rename = "RefundSum", skip_serializing_if = "Option::is_none")]
    pub amount: Option<Amount>,
    /// позиции чека возврата, без них выполняется только денежный возврат
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub invoice_items: Vec<InvoiceItem>,
}

impl CreateRefundRequest {
    /// явно создаёт запрос полного возврата без RefundSum
    pub fn full(op_key: impl Into<String>) -> Self {
        Self {
            op_key: op_key.into(),
            amount: None,
            invoice_items: Vec::new(),
        }
    }

    /// явно создаёт запрос частичного возврата с положительной точной суммой
    pub fn partial(op_key: impl Into<String>, amount: Amount) -> Self {
        Self {
            amount: Some(amount),
            ..Self::full(op_key)
        }
    }

    fn validate(&self) -> Result<(), Error> {
        if self.op_key.trim().is_empty() {
            return Err(Error::MissingField("OpKey"));
        }
        for item in &self.invoice_items {
            item.validate()?;
        }
        Ok(())
    }
}

/// созданная заявка, успешное создание не означает завершения возврата
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CreatedRefund {
    /// идентификатор UUID для последующей проверки состояния
    pub request_id: RefundRequestId,
    /// сообщение успешного ответа, если оно передано
    pub message: Option<String>,
}

/// состояние денежного возврата
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum RefundStatus {
    /// полный или частичный возврат выполнен
    Finished,
    /// возврат выполняется
    Processing,
    /// возврат отменён через личный кабинет
    Canceled,
    /// новый строковый статус, который нельзя считать завершённым возвратом
    #[serde(untagged)]
    Unknown(String),
}

impl RefundStatus {
    /// проверяет именно finished
    pub fn is_finished(&self) -> bool {
        self == &Self::Finished
    }
}

/// состояние заявки и точная сумма возврата
#[derive(Clone, Debug, Deserialize)]
#[non_exhaustive]
pub struct RefundState {
    /// идентификатор UUID заявки
    #[serde(rename = "requestId")]
    pub request_id: RefundRequestId,
    /// точная сумма, диапазон и точность не сужаются до ограничений Amount
    #[serde(with = "crate::json_decimal")]
    pub amount: Decimal,
    /// статус из label
    #[serde(rename = "label")]
    pub status: RefundStatus,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateWireResponse {
    success: bool,
    message: Option<String>,
    request_id: Option<RefundRequestId>,
}

#[derive(Deserialize)]
struct MessageError {
    message: String,
}

impl Client {
    /// создаёт полный или частичный возврат с подписью Password3
    ///
    /// метод работает только в Production и не повторяет запрос после ошибки
    pub async fn create_refund(
        &self,
        request: &CreateRefundRequest,
    ) -> Result<CreatedRefund, ApiError> {
        self.create_refund_at(request, &format!("{REFUND_API}/Create"))
            .await
    }

    async fn create_refund_at(
        &self,
        request: &CreateRefundRequest,
        endpoint: &str,
    ) -> Result<CreatedRefund, ApiError> {
        self.ensure_refund_environment()?;
        request.validate()?;
        let token = self.refund_jwt(request)?;
        let request = self
            .http_client
            .post(endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ACCEPT, "application/json")
            .body(serde_json::to_string(&token)?);
        let response = self.execute_api_response(request).await?;
        let status = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|error| ApiError::Transport(error.without_url()))?;
        decode_create(status, &body)
    }

    /// получает состояние возврата по UUID заявки без подписи и без Password3
    pub async fn get_refund_state(
        &self,
        request_id: RefundRequestId,
    ) -> Result<RefundState, ApiError> {
        self.refund_state_at(request_id, &format!("{REFUND_API}/GetState"))
            .await
    }

    async fn refund_state_at(
        &self,
        request_id: RefundRequestId,
        endpoint: &str,
    ) -> Result<RefundState, ApiError> {
        self.ensure_refund_environment()?;
        let mut url = url::Url::parse(endpoint)
            .map_err(|_| Error::InvalidParameter("Refund API endpoint"))?;
        url.query_pairs_mut()
            .append_pair("id", &request_id.to_string());
        let request = self
            .http_client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/json");
        let response = self.execute_api_response(request).await?;
        let status = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|error| ApiError::Transport(error.without_url()))?;
        let result = decode_state(status, &body)?;
        if result.request_id != request_id {
            return Err(ApiError::InvalidResponse(
                "Refund API returned another requestId",
            ));
        }
        Ok(result)
    }

    fn ensure_refund_environment(&self) -> Result<(), Error> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("Refund API"));
        }
        Ok(())
    }

    fn refund_jwt<P: Serialize>(&self, payload: &P) -> Result<String, ApiError> {
        let password = self
            .password3
            .as_ref()
            .ok_or(Error::MissingField("Password3"))?;
        let (algorithm, header) = self.refund_algorithm.jwt_parts();
        encode_jwt(payload, algorithm, header, password.as_bytes())
    }
}

fn decode_create(status: u16, body: &[u8]) -> Result<CreatedRefund, ApiError> {
    let response: Result<CreateWireResponse, _> = serde_json::from_slice(body);
    if status != 200 {
        if let Ok(response) = response
            && !response.success
        {
            return Err(ApiError::RefundRejected {
                operation: "Create",
                status,
                message: response.message,
            });
        }
        return Err(ApiError::HttpStatus(status));
    }
    let response = response?;
    if !response.success {
        return Err(ApiError::RefundRejected {
            operation: "Create",
            status,
            message: response.message,
        });
    }
    let request_id = response.request_id.ok_or(ApiError::InvalidResponse(
        "successful refund creation is missing requestId",
    ))?;
    Ok(CreatedRefund {
        request_id,
        message: response.message,
    })
}

fn decode_state(status: u16, body: &[u8]) -> Result<RefundState, ApiError> {
    let response: Result<RefundState, _> = serde_json::from_slice(body);
    if status == 200
        && let Ok(response) = response
    {
        return Ok(response);
    }
    let error = serde_json::from_slice::<MessageError>(body);
    if let Ok(error) = error {
        return Err(ApiError::RefundRejected {
            operation: "GetState",
            status,
            message: Some(error.message),
        });
    }
    if status != 200 {
        return Err(ApiError::HttpStatus(status));
    }
    Ok(serde_json::from_slice(body)?)
}

#[cfg(test)]
#[path = "refund_tests.rs"]
mod tests;
