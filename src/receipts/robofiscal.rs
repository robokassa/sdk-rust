use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use rust_decimal::Decimal;
use serde::{Deserialize, Deserializer, Serialize};
use zeroize::Zeroizing;

use super::{FiscalPaymentMethod, PaymentReceipt, ReceiptClient, ReceiptStatus, ReceiptTax};
use crate::{Amount, ApiError, Client, Environment, Error, InvoiceId, signature};

const ROBOFISCAL_API: &str = "https://ws.roboxchange.com/RoboFiscal/Receipt";

/// налоговая сумма второго чека, передаётся только при заполнении Vats
#[derive(Clone, Debug, Serialize)]
pub struct SecondReceiptVat {
    /// ставка НДС
    #[serde(rename = "type")]
    pub tax: ReceiptTax,
    /// необязательная точная сумма налога
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::payment::decimal_option"
    )]
    pub sum: Option<Decimal>,
}

/// итоговый чек по ранее оплаченной операции магазина
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SecondReceiptRequest {
    /// новый уникальный номер заказа для итогового чека
    pub invoice_id: InvoiceId,
    /// номер исходного заказа InvId, не номер платёжной операции OpId
    pub origin_invoice_id: InvoiceId,
    /// положительная итоговая сумма, до восьми целых и двух дробных знаков
    pub total: Amount,
    /// сайт, на котором совершена продажа
    pub url: url::Url,
    /// номенклатура, СНО и принятые платежи
    pub receipt: PaymentReceipt,
    /// хотя бы один контакт покупателя
    pub client: ReceiptClient,
    /// необязательные налоговые суммы
    pub vats: Vec<SecondReceiptVat>,
}

impl SecondReceiptRequest {
    /// задаёт обязательные данные и full_payment для позиций без указанного способа расчёта
    pub fn new(
        invoice_id: InvoiceId,
        origin_invoice_id: InvoiceId,
        total: Amount,
        url: url::Url,
        mut receipt: PaymentReceipt,
        client: ReceiptClient,
    ) -> Self {
        for item in &mut receipt.items {
            if item.payment_method.is_none() {
                item.payment_method = Some(FiscalPaymentMethod::FullPayment);
            }
        }
        Self {
            invoice_id,
            origin_invoice_id,
            total,
            url,
            receipt,
            client,
            vats: Vec::new(),
        }
    }

    fn validate(&self) -> Result<(), Error> {
        if self.invoice_id == self.origin_invoice_id {
            return Err(Error::InvalidParameter(
                "second receipt id must differ from originId",
            ));
        }
        let total =
            Decimal::from_str_exact(&self.total.to_string()).map_err(|_| Error::InvalidAmount)?;
        let expected = second_receipt_money(total)?;
        if self
            .client
            .email
            .as_ref()
            .is_none_or(|value| value.trim().is_empty())
            && self
                .client
                .phone
                .as_ref()
                .is_none_or(|value| value.trim().is_empty())
        {
            return Err(Error::MissingField(
                "second receipt client.email or client.phone",
            ));
        }
        if self.receipt.payments.is_empty() {
            return Err(Error::MissingField("second receipt payments"));
        }
        for item in &self.receipt.items {
            if item.payment_method != Some(FiscalPaymentMethod::FullPayment) {
                return Err(Error::InvalidParameter(
                    "second receipt payment_method must be full_payment",
                ));
            }
        }
        self.receipt.validate(self.total)?;
        let paid = self
            .receipt
            .payments
            .iter()
            .try_fold(0_i128, |total, payment| {
                total
                    .checked_add(second_receipt_money(payment.sum)?)
                    .ok_or(Error::InvalidParameter("second receipt payments overflow"))
            })?;
        if paid != expected {
            return Err(Error::InvalidParameter(
                "second receipt total does not match payments",
            ));
        }
        Ok(())
    }
}

fn second_receipt_money(value: Decimal) -> Result<i128, Error> {
    if value <= Decimal::ZERO || value > Decimal::new(9_999_999_999, 2) {
        return Err(Error::InvalidParameter(
            "second receipt amount must be positive and below 100000000",
        ));
    }
    super::payment::money_minor(value)
}

/// результат передачи второго чека в Attach, отдельный от статуса фискализации
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SecondReceiptAttachState {
    /// запрос принят, ResultCode=0
    Accepted,
    /// ожидание регистрации, ResultCode=1
    Waiting,
    /// чек зарегистрирован по ответу Attach, ResultCode=2
    Registered,
}

impl SecondReceiptAttachState {
    /// возвращает исходный код Attach
    pub fn code(self) -> i32 {
        match self {
            Self::Accepted => 0,
            Self::Waiting => 1,
            Self::Registered => 2,
        }
    }
}

/// результат вызова Attach, фискальные данные запрашиваются через Status
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SecondReceiptAttachResponse {
    /// состояние передачи чека
    pub state: SecondReceiptAttachState,
    /// описание сервера
    pub description: Option<String>,
}

/// запись о фискализации второго чека
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct SecondReceiptStatusEntry {
    /// идентификатор записи о статусе, не номер заказа для последующего запроса
    pub id: Option<String>,
    /// состояние фискализации, неизвестные строки сохраняются в Unknown
    pub code: ReceiptStatus,
    /// описание состояния
    pub description: Option<String>,
    /// номер фискального накопителя
    pub fn_number: Option<String>,
    /// номер фискального документа
    pub fiscal_document_number: Option<String>,
    /// фискальный признак документа
    pub fiscal_document_attribute: Option<String>,
    /// порядковый номер чека в ответе
    pub num: Option<String>,
    /// тип фискального события
    pub fiscal_type: Option<String>,
    /// исходная дата сервиса, часовой пояс в документации не задан
    pub fiscal_date: Option<String>,
}

/// успешный ответ Status с проверенным кодом обработки запроса
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SecondReceiptStatusResponse {
    /// описание результата запроса
    pub description: Option<String>,
    /// записи фискализации, явный пустой массив сохраняется
    pub statuses: Vec<SecondReceiptStatusEntry>,
}

#[derive(Serialize)]
struct AttachPayload<'a> {
    #[serde(rename = "merchantId")]
    merchant_id: &'a str,
    #[serde(rename = "id", serialize_with = "invoice_id_string")]
    invoice_id: InvoiceId,
    #[serde(rename = "originId", serialize_with = "invoice_id_string")]
    origin_invoice_id: InvoiceId,
    operation: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    sno: Option<&'a str>,
    url: &'a url::Url,
    total: Amount,
    items: &'a [super::PaymentReceiptItem],
    client: LowercaseClient<'a>,
    payments: &'a [super::ReceiptPayment],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    vats: &'a Vec<SecondReceiptVat>,
}

impl<'a> AttachPayload<'a> {
    fn new(client: &'a Client, request: &'a SecondReceiptRequest) -> Self {
        Self {
            merchant_id: &client.merchant_login,
            invoice_id: request.invoice_id,
            origin_invoice_id: request.origin_invoice_id,
            operation: "sell",
            sno: request.receipt.sno.as_deref(),
            url: &request.url,
            total: request.total,
            items: &request.receipt.items,
            client: LowercaseClient {
                email: request.client.email.as_deref(),
                phone: request.client.phone.as_deref(),
            },
            payments: &request.receipt.payments,
            vats: &request.vats,
        }
    }
}

#[derive(Serialize)]
struct LowercaseClient<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    email: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    phone: Option<&'a str>,
}

#[derive(Serialize)]
struct StatusPayload<'a> {
    #[serde(rename = "merchantId")]
    merchant_id: &'a str,
    #[serde(rename = "id", serialize_with = "invoice_id_string")]
    invoice_id: InvoiceId,
}

fn invoice_id_string<S: serde::Serializer>(
    value: &InvoiceId,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AttachWireResponse {
    #[serde(deserialize_with = "response_code")]
    result_code: i32,
    result_description: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StatusWireResponse {
    #[serde(deserialize_with = "response_code")]
    code: i32,
    description: Option<String>,
    statuses: Option<serde_json::Value>,
}

fn response_code<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Code {
        Text(String),
        Number(i32),
    }
    match Code::deserialize(deserializer)? {
        Code::Text(value) => value.parse().map_err(serde::de::Error::custom),
        Code::Number(value) => Ok(value),
    }
}

impl Client {
    /// отправляет итоговый чек через RoboFiscal Attach без автоматического повтора
    ///
    /// новый номер чека должен отличаться от исходного заказа, тестовый режим SDK отклоняет
    pub async fn attach_second_receipt(
        &self,
        request: &SecondReceiptRequest,
    ) -> Result<SecondReceiptAttachResponse, ApiError> {
        self.attach_second_receipt_at(request, &format!("{ROBOFISCAL_API}/Attach"))
            .await
    }

    async fn attach_second_receipt_at(
        &self,
        request: &SecondReceiptRequest,
        endpoint: &str,
    ) -> Result<SecondReceiptAttachResponse, ApiError> {
        request.validate()?;
        let (status, body) = self
            .robofiscal_post(endpoint, &AttachPayload::new(self, request))
            .await?;
        decode_attach(status, &body)
    }

    /// получает статус второго чека по его новому номеру заказа, переданному в Attach.id
    pub async fn get_second_receipt_status(
        &self,
        invoice_id: InvoiceId,
    ) -> Result<SecondReceiptStatusResponse, ApiError> {
        self.second_receipt_status_at(invoice_id, &format!("{ROBOFISCAL_API}/Status"))
            .await
    }

    async fn second_receipt_status_at(
        &self,
        invoice_id: InvoiceId,
        endpoint: &str,
    ) -> Result<SecondReceiptStatusResponse, ApiError> {
        let payload = StatusPayload {
            merchant_id: &self.merchant_login,
            invoice_id,
        };
        let (status, body) = self.robofiscal_post(endpoint, &payload).await?;
        decode_status(status, &body)
    }

    fn robofiscal_token<P: Serialize>(&self, payload: &P) -> Result<String, ApiError> {
        let payload = STANDARD_NO_PAD.encode(serde_json::to_vec(payload)?);
        let mut input = Zeroizing::new(String::with_capacity(payload.len() + self.password1.len()));
        input.push_str(&payload);
        input.push_str(&self.password1);
        let digest = self.hash_algorithm.digest(input.as_bytes());
        let encoded_hash = STANDARD_NO_PAD.encode(signature::hex(&digest));
        Ok(format!("{payload}.{encoded_hash}"))
    }

    async fn robofiscal_post<P: Serialize>(
        &self,
        endpoint: &str,
        payload: &P,
    ) -> Result<(u16, Vec<u8>), ApiError> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("RoboFiscal Attach/Status").into());
        }
        let request = self
            .http_client
            .post(endpoint)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/json; charset=utf-8",
            )
            .header(reqwest::header::ACCEPT, "application/json")
            .body(self.robofiscal_token(payload)?);
        let response = self.execute_api_response(request).await?;
        let status = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|error| ApiError::Transport(error.without_url()))?;
        Ok((status, body.to_vec()))
    }
}

fn decode_attach(status: u16, body: &[u8]) -> Result<SecondReceiptAttachResponse, ApiError> {
    let response: Result<AttachWireResponse, _> = serde_json::from_slice(body);
    if status != 200 {
        if let Ok(response) = response
            && !matches!(response.result_code, 0..=2)
        {
            return Err(ApiError::RoboFiscalRejected {
                operation: "Attach",
                status,
                code: response.result_code,
                description: response.result_description,
            });
        }
        return Err(ApiError::HttpStatus(status));
    }
    let response = response?;
    let state = match response.result_code {
        0 => SecondReceiptAttachState::Accepted,
        1 => SecondReceiptAttachState::Waiting,
        2 => SecondReceiptAttachState::Registered,
        code => {
            return Err(ApiError::RoboFiscalRejected {
                operation: "Attach",
                status,
                code,
                description: response.result_description,
            });
        }
    };
    Ok(SecondReceiptAttachResponse {
        state,
        description: response.result_description,
    })
}

fn decode_status(status: u16, body: &[u8]) -> Result<SecondReceiptStatusResponse, ApiError> {
    let response: Result<StatusWireResponse, _> = serde_json::from_slice(body);
    if status != 200 {
        if let Ok(response) = response
            && response.code != 0
        {
            return Err(ApiError::RoboFiscalRejected {
                operation: "Status",
                status,
                code: response.code,
                description: response.description,
            });
        }
        return Err(ApiError::HttpStatus(status));
    }
    let response = response?;
    if response.code != 0 {
        return Err(ApiError::RoboFiscalRejected {
            operation: "Status",
            status,
            code: response.code,
            description: response.description,
        });
    }
    let statuses = response.statuses.ok_or(ApiError::InvalidResponse(
        "RoboFiscal Status response is missing Statuses",
    ))?;
    Ok(SecondReceiptStatusResponse {
        description: response.description,
        statuses: serde_json::from_value(statuses)?,
    })
}

#[cfg(test)]
#[path = "robofiscal_tests.rs"]
mod tests;
