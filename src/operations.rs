use quick_xml::{Reader, events::Event};
use rust_decimal::Decimal;
use serde::{Deserialize, Deserializer, de::Error as _};
use time::OffsetDateTime;

use crate::{ApiError, Client, CustomParameters, Environment, Error, InvoiceId, signature};

const OP_STATE_ENDPOINT: &str =
    "https://auth.robokassa.ru/Merchant/WebService/Service.asmx/OpStateExt";

/// код состояния платёжной операции, отдельный от статуса счёта Invoice API
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "i32")]
#[non_exhaustive]
pub enum OperationStatus {
    /// операция инициализирована, оплата ещё не подтверждена
    Initialized,
    /// операция отменена, по результатам проверки её состояние может измениться
    Cancelled,
    /// средства находятся в HOLD
    Held,
    /// средства получены, выполняется зачисление магазину
    Processing,
    /// зачисление отклонено, деньги возвращены покупателю
    CreditRejected,
    /// исполнение приостановлено из-за проверки или внештатной ситуации
    Suspended,
    /// платёж проведён, средства зачислены и уведомление отправлено
    Succeeded,
    /// неизвестный SDK код, который нельзя считать успешной оплатой
    Unknown(i32),
}

impl OperationStatus {
    /// возвращает исходный числовой код
    pub fn code(self) -> i32 {
        match self {
            Self::Initialized => 5,
            Self::Cancelled => 10,
            Self::Held => 20,
            Self::Processing => 50,
            Self::CreditRejected => 60,
            Self::Suspended => 80,
            Self::Succeeded => 100,
            Self::Unknown(code) => code,
        }
    }

    /// проверяет именно успешное проведение операции с кодом 100
    pub fn is_succeeded(self) -> bool {
        self == Self::Succeeded
    }
}

impl From<i32> for OperationStatus {
    fn from(code: i32) -> Self {
        match code {
            5 => Self::Initialized,
            10 => Self::Cancelled,
            20 => Self::Held,
            50 => Self::Processing,
            60 => Self::CreditRejected,
            80 => Self::Suspended,
            100 => Self::Succeeded,
            other => Self::Unknown(other),
        }
    }
}

/// состояние и даты из элемента State
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct OperationState {
    /// код состояния операции, не Result.Code
    pub code: OperationStatus,
    /// дата ответа сервиса с часовым поясом
    #[serde(default, deserialize_with = "optional_datetime")]
    pub request_date: Option<OffsetDateTime>,
    /// дата изменения состояния с часовым поясом
    #[serde(default, deserialize_with = "optional_datetime")]
    pub state_date: Option<OffsetDateTime>,
}

/// выбранный способ оплаты
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct OperationPaymentMethod {
    /// код способа оплаты
    pub code: Option<String>,
    /// описание способа оплаты
    pub description: Option<String>,
}

/// реквизиты операции, отдельные поля могут отсутствовать
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct OperationInfo {
    /// валюта покупателя
    pub inc_curr_label: Option<String>,
    /// точная сумма в валюте покупателя, включая допустимое нулевое значение
    #[serde(default, deserialize_with = "optional_decimal")]
    pub inc_sum: Option<Decimal>,
    /// счёт покупателя в формате ответа сервиса
    pub inc_account: Option<String>,
    /// выбранный способ оплаты
    pub payment_method: Option<OperationPaymentMethod>,
    /// валюта зачисления магазину
    pub out_curr_label: Option<String>,
    /// точная сумма зачисления в валюте магазина
    #[serde(default, deserialize_with = "optional_decimal")]
    pub out_sum: Option<Decimal>,
    /// ключ платёжной операции
    pub op_key: Option<String>,
    /// банковский идентификатор транзакции
    #[serde(rename = "BankCardRRN")]
    pub bank_card_rrn: Option<String>,
}

/// пользовательский параметр, возвращённый XML API
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct OperationUserField {
    /// имя параметра
    pub name: String,
    /// значение параметра, в том числе пустое
    pub value: String,
}

/// результат успешного запроса OpStateExt, Result.Code уже проверен
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct OperationStateResponse {
    /// состояние платёжной операции
    pub state: OperationState,
    /// реквизиты, если они присутствуют в ответе
    pub info: Option<OperationInfo>,
    /// пользовательские поля в исходном порядке без потери повторяющихся имён
    pub user_fields: Vec<OperationUserField>,
    /// описание успешного результата запроса, если оно передано
    pub result_description: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WireResponse {
    result: OperationResult,
    state: Option<OperationState>,
    info: Option<OperationInfo>,
    user_fields: Option<UserFields>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct OperationResult {
    pub(crate) code: i32,
    pub(crate) description: Option<String>,
}

#[derive(Deserialize)]
struct UserFields {
    #[serde(rename = "Field", default)]
    fields: Vec<OperationUserField>,
}

impl Client {
    /// получает состояние боевой операции по номеру счёта магазина
    ///
    /// запрос подписывается паролем №2, тестовый режим отклоняется до HTTP-запроса
    /// ненулевой Result.Code возвращается как ApiError::XmlRejected
    pub async fn get_operation_state(
        &self,
        invoice_id: InvoiceId,
    ) -> Result<OperationStateResponse, ApiError> {
        self.operation_state_at(invoice_id, OP_STATE_ENDPOINT).await
    }

    async fn operation_state_at(
        &self,
        invoice_id: InvoiceId,
        endpoint: &str,
    ) -> Result<OperationStateResponse, ApiError> {
        let url = self.operation_state_url(invoice_id, endpoint)?;
        let request = self
            .http_client
            .get(url)
            .header(reqwest::header::ACCEPT, "text/xml, application/xml");
        let body = self.execute_api_request(request).await?;
        decode_operation_state(&body)
    }

    fn operation_state_url(
        &self,
        invoice_id: InvoiceId,
        endpoint: &str,
    ) -> Result<String, ApiError> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("OpStateExt").into());
        }
        let invoice_id = invoice_id.to_string();
        let digest = self.hash_algorithm.sign(
            &[&self.merchant_login, &invoice_id],
            &self.password2,
            &CustomParameters::new(),
        );
        let mut query = form_urlencoded::Serializer::new(String::new());
        query
            .append_pair("MerchantLogin", &self.merchant_login)
            .append_pair("InvoiceID", &invoice_id)
            .append_pair("Signature", &signature::hex(&digest));
        Ok(format!("{endpoint}?{}", query.finish()))
    }
}

pub(crate) fn optional_decimal<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Decimal>, D::Error> {
    let text = Option::<String>::deserialize(deserializer)?;
    text.filter(|value| !value.trim().is_empty())
        .map(|value| Decimal::from_str_exact(value.trim()).map_err(D::Error::custom))
        .transpose()
}

fn optional_datetime<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<OffsetDateTime>, D::Error> {
    let text = Option::<String>::deserialize(deserializer)?;
    text.filter(|value| !value.trim().is_empty())
        .map(|value| {
            OffsetDateTime::parse(value.trim(), &time::format_description::well_known::Rfc3339)
                .map_err(D::Error::custom)
        })
        .transpose()
}

fn decode_operation_state(body: &[u8]) -> Result<OperationStateResponse, ApiError> {
    validate_xml(body, b"OperationStateResponse")?;
    let wire: WireResponse = quick_xml::de::from_reader(body)?;
    if wire.result.code != 0 {
        return Err(ApiError::XmlRejected {
            code: wire.result.code,
            description: wire.result.description,
        });
    }
    Ok(OperationStateResponse {
        state: wire.state.ok_or(ApiError::InvalidResponse(
            "OpStateExt success response has no State",
        ))?,
        info: wire.info,
        user_fields: wire
            .user_fields
            .map(|values| values.fields)
            .unwrap_or_default(),
        result_description: wire.result.description,
    })
}

pub(crate) fn validate_xml(body: &[u8], expected_root: &[u8]) -> Result<(), ApiError> {
    let text =
        std::str::from_utf8(body).map_err(|_| ApiError::InvalidResponse("XML is not UTF-8"))?;
    let mut reader = Reader::from_str(text);
    let mut depth = 0_usize;
    let mut root_seen = false;
    loop {
        let event = reader.read_event().map_err(quick_xml::DeError::from)?;
        let is_start = matches!(&event, Event::Start(_));
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                if depth == 0 {
                    if root_seen || element.local_name().as_ref() != expected_root {
                        return Err(ApiError::InvalidResponse("unexpected XML response root"));
                    }
                    root_seen = true;
                }
                if is_start {
                    depth += 1;
                }
            }
            Event::End(_) => {
                depth = depth
                    .checked_sub(1)
                    .ok_or(ApiError::InvalidResponse("unexpected XML closing tag"))?;
            }
            Event::DocType(_) => return Err(ApiError::InvalidResponse("XML DTD is not supported")),
            Event::Text(value)
                if depth == 0 && !value.as_ref().iter().all(u8::is_ascii_whitespace) =>
            {
                return Err(ApiError::InvalidResponse(
                    "unexpected text outside XML root",
                ));
            }
            Event::CData(_) | Event::GeneralRef(_) if depth == 0 => {
                return Err(ApiError::InvalidResponse(
                    "unexpected content outside XML root",
                ));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !root_seen || depth != 0 {
        return Err(ApiError::InvalidResponse("incomplete XML response"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "operation_tests.rs"]
mod tests;
