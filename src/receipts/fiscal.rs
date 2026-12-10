use std::{collections::BTreeSet, fmt, str::FromStr};

use rust_decimal::Decimal;
use serde::{Deserialize, Deserializer, Serialize};
use time::Date;

use super::{
    AgentType, CorrectionType, FiscalPaymentMethod, FiscalPaymentObject, FiscalPaymentType,
    ReceiptType, TaxScheme, VatType,
};
use crate::{ApiError, Client, Environment, Error, InvoiceId};

const FISCAL_API: &str = "https://services.robokassa.ru/Fiscalization.Api.External/Receipt";

time::serde::format_description!(fiscal_date, Date, "[year]-[month]-[day]");

/// устойчивый ключ чека, приложение сохраняет его до первой отправки
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct IdempotencyKey(String);

impl FromStr for IdempotencyKey {
    type Err = Error;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.is_empty()
            || value.len() > 64
            || !value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-:.".contains(&c))
        {
            return Err(Error::InvalidParameter("IdempotencyKey"));
        }
        Ok(Self(value.to_owned()))
    }
}

impl fmt::Display for IdempotencyKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<'de> Deserialize<'de> for IdempotencyKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// статус фискализации, неизвестное значение сохраняется без признания успеха
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ReceiptStatus {
    /// чек создан
    None,
    /// ожидается ответ ККТ
    Wait,
    /// чек фискализирован
    Done,
    /// ошибка фискализации
    Fail,
    /// фискальные данные не предоставлены
    NotProvided,
    /// новое строковое значение API
    #[serde(untagged)]
    Unknown(String),
}

impl ReceiptStatus {
    /// проверяет именно статус Done
    pub fn is_done(&self) -> bool {
        self == &Self::Done
    }
}

/// категория ошибки фискализации
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub enum FiscalErrorType {
    /// внутренняя ошибка
    InternalError,
    /// неверные параметры
    ValidationError,
    /// ошибка обработки
    ProcessingError,
    /// новое строковое значение API
    #[serde(untagged)]
    Unknown(String),
}

/// ошибка запроса или отдельного чека
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct FiscalError {
    /// сообщение сервера
    pub text: String,
    /// категория ошибки
    #[serde(rename = "Type")]
    pub error_type: FiscalErrorType,
}

/// сведения об агенте
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReceiptAgentInfo {
    /// признак агента
    #[serde(rename = "Type", skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<AgentType>,
}

/// сведения о поставщике
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReceiptSupplierInfo {
    /// наименование
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// ИНН
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inn: Option<String>,
    /// телефоны
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phones: Vec<String>,
}

/// покупатель, которому направляется чек
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReceiptClient {
    /// email
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// телефон
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
}

/// основание коррекции
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct CorrectionInfo {
    /// тип коррекции, обязателен при регистрации чека коррекции
    #[serde(rename = "Type", skip_serializing_if = "Option::is_none")]
    pub correction_type: Option<CorrectionType>,
    /// описание основания
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// номер исправляемого чека
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrected_receipt_id: Option<i32>,
    /// предписание, обязательно для Instruction
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prescription: Option<String>,
    /// дата документа или корректируемого расчёта
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "fiscal_date::option"
    )]
    pub base_date: Option<Date>,
}

impl CorrectionInfo {
    /// создаёт основание коррекции, реквизиты задаются через поля
    pub fn new(correction_type: CorrectionType) -> Self {
        Self {
            correction_type: Some(correction_type),
            description: None,
            corrected_receipt_id: None,
            prescription: None,
            base_date: None,
        }
    }
}

/// дополнительный реквизит чека
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReceiptCustomProperty {
    /// название реквизита
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// значение реквизита
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// позиция API чеков, Sum и Cost имеют разные значения
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct FiscalReceiptItem {
    /// наименование до 128 символов
    pub name: String,
    /// количество
    #[serde(with = "crate::json_decimal")]
    pub quantity: Decimal,
    /// итоговая стоимость, отсутствие или ноль запускает расчёт Cost × Quantity на сервере
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::json_decimal::option"
    )]
    pub sum: Option<Decimal>,
    /// цена единицы
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::json_decimal::option"
    )]
    pub cost: Option<Decimal>,
    /// сумма бонусов
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::json_decimal::option"
    )]
    pub bonus_sum: Option<Decimal>,
    /// ставка НДС
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vat_type: Option<VatType>,
    /// способ расчёта
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment_method: Option<FiscalPaymentMethod>,
    /// предмет расчёта
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment_object: Option<FiscalPaymentObject>,
    /// код маркировки до 250 символов
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nomenclature_code: Option<String>,
    /// агент
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_info: Option<ReceiptAgentInfo>,
    /// поставщик
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supplier_info: Option<ReceiptSupplierInfo>,
    /// неагентская позиция
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_non_agent_item: Option<bool>,
}

impl FiscalReceiptItem {
    /// создаёт позицию с итоговой суммой
    pub fn new(name: impl Into<String>, quantity: Decimal, sum: Decimal) -> Self {
        Self {
            name: name.into(),
            quantity,
            sum: Some(sum),
            cost: None,
            bonus_sum: None,
            vat_type: None,
            payment_method: None,
            payment_object: None,
            nomenclature_code: None,
            agent_info: None,
            supplier_info: None,
            is_non_agent_item: None,
        }
    }
}

/// принятый платёж API чеков, Type передаётся строковым перечислением
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct FiscalReceiptPayment {
    /// вид оплаты
    #[serde(rename = "Type")]
    pub payment_type: FiscalPaymentType,
    /// точная сумма
    #[serde(with = "crate::json_decimal")]
    pub sum: Decimal,
}

/// фискальные данные документа
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct FiscalData {
    /// состояние фискализации
    pub status: Option<ReceiptStatus>,
    /// UUID документа у оператора ККТ
    pub uuid: Option<uuid::Uuid>,
    /// номер фискального накопителя
    pub fiscal_number: Option<String>,
    /// номер фискального документа
    pub fiscal_document_number: Option<String>,
    /// фискальный признак документа
    pub fiscal_document_attribute: Option<String>,
    /// ссылка ОФД
    pub ofd_receipt_url: Option<url::Url>,
    /// исходная дата сервиса, часовой пояс в контракте не задан
    pub fiscal_date: Option<String>,
}

/// чек для регистрации и сведения о зарегистрированном чеке
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct FiscalReceipt {
    /// идентификатор приложения для сопоставления результатов
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    /// сохранённый ключ идемпотентности
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<IdempotencyKey>,
    /// номер платёжной операции, не InvId магазина
    pub op_id: i32,
    /// тип чека
    #[serde(rename = "Type")]
    pub receipt_type: ReceiptType,
    /// место расчёта
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// система налогообложения
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tax_scheme: Option<TaxScheme>,
    /// ставка НДС чека
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vat_type: Option<VatType>,
    /// позиции, при отсутствии сервер создаёт «Свободную продажу»
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<FiscalReceiptItem>,
    /// основание коррекции
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correction_info: Option<CorrectionInfo>,
    /// принятые платежи, при отсутствии используется Cashless на сумму позиций
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub payments: Vec<FiscalReceiptPayment>,
    /// покупатель
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<ReceiptClient>,
    /// дополнительный реквизит, передаётся только при регистрации
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub custom_user_property: Option<ReceiptCustomProperty>,
    /// номер чека из ответа, не передаётся при регистрации
    #[serde(skip_serializing)]
    pub id: Option<i32>,
    /// служебное поле ответа
    #[serde(skip_serializing)]
    pub external_id_addon: Option<String>,
    /// фискальные данные из ответа, не передаются при регистрации
    #[serde(default, skip_serializing)]
    pub fiscal_data_list: Vec<FiscalData>,
}

impl FiscalReceipt {
    /// создаёт чек, номенклатура и реквизиты задаются через поля
    pub fn new(op_id: i32, receipt_type: ReceiptType) -> Self {
        Self {
            identifier: None,
            idempotency_key: None,
            op_id,
            receipt_type,
            url: None,
            tax_scheme: None,
            vat_type: None,
            items: Vec::new(),
            correction_info: None,
            payments: Vec::new(),
            client: None,
            custom_user_property: None,
            id: None,
            external_id_addon: None,
            fiscal_data_list: Vec::new(),
        }
    }

    fn validate(&self) -> Result<(), Error> {
        if !matches!(
            self.receipt_type,
            ReceiptType::Sell
                | ReceiptType::SellRefund
                | ReceiptType::SellCorrection
                | ReceiptType::SellRefundCorrection
        ) {
            return Err(Error::InvalidParameter("unsupported fiscal receipt type"));
        }
        if matches!(
            self.receipt_type,
            ReceiptType::SellCorrection | ReceiptType::SellRefundCorrection
        ) && self
            .correction_info
            .as_ref()
            .is_none_or(|info| info.correction_type.is_none())
        {
            return Err(Error::MissingField("CorrectionInfo"));
        }
        if self.correction_info.as_ref().is_some_and(|info| {
            info.correction_type == Some(CorrectionType::Instruction)
                && info
                    .prescription
                    .as_ref()
                    .is_none_or(|value| value.trim().is_empty())
        }) {
            return Err(Error::MissingField("CorrectionInfo.Prescription"));
        }
        for item in &self.items {
            if item.name.chars().count() > 128 {
                return Err(Error::InvalidParameter("Items.Name"));
            }
            if item
                .nomenclature_code
                .as_ref()
                .is_some_and(|value| value.chars().count() > 250)
            {
                return Err(Error::InvalidParameter("Items.NomenclatureCode"));
            }
        }
        Ok(())
    }
}

/// пакет чеков для регистрации
#[derive(Clone, Debug)]
pub struct RegisterReceiptsRequest {
    /// непустой список чеков, порядок ответа может отличаться
    pub receipts: Vec<FiscalReceipt>,
}

impl RegisterReceiptsRequest {
    /// задаёт пакет чеков
    pub fn new(receipts: Vec<FiscalReceipt>) -> Self {
        Self { receipts }
    }

    fn validate(&self) -> Result<(), Error> {
        if self.receipts.is_empty() {
            return Err(Error::MissingField("Receipts"));
        }
        let mut keys = BTreeSet::new();
        for receipt in &self.receipts {
            receipt.validate()?;
            if let Some(key) = &receipt.idempotency_key
                && !keys.insert(key)
            {
                return Err(Error::InvalidParameter("duplicate IdempotencyKey"));
            }
        }
        Ok(())
    }
}

/// условия поиска, требуется хотя бы одно поле
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReceiptLocator {
    /// номер платёжной операции
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op_id: Option<i32>,
    /// ключ платёжной операции
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op_key: Option<String>,
    /// номер счёта магазина
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invoice_id: Option<InvoiceId>,
    /// номер зарегистрированного чека
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt_id: Option<i32>,
}

impl ReceiptLocator {
    /// поиск по номеру чека
    pub fn by_receipt_id(receipt_id: i32) -> Self {
        Self {
            receipt_id: Some(receipt_id),
            ..Self::default()
        }
    }
    /// поиск по операции
    pub fn by_operation_id(op_id: i32) -> Self {
        Self {
            op_id: Some(op_id),
            ..Self::default()
        }
    }
    /// поиск по номеру счёта магазина
    pub fn by_invoice_id(invoice_id: InvoiceId) -> Self {
        Self {
            invoice_id: Some(invoice_id),
            ..Self::default()
        }
    }
}

/// запрос чеков и фискальных данных
#[derive(Clone, Debug)]
pub struct ListReceiptsRequest {
    /// непустой список условий, найденные чеки объединяются сервером
    pub locators: Vec<ReceiptLocator>,
}

impl ListReceiptsRequest {
    /// задаёт условия поиска
    pub fn new(locators: Vec<ReceiptLocator>) -> Self {
        Self { locators }
    }
    fn validate(&self) -> Result<(), Error> {
        if self.locators.is_empty() {
            return Err(Error::MissingField("ReceiptLocators"));
        }
        for locator in &self.locators {
            if locator.op_id.is_none()
                && locator.invoice_id.is_none()
                && locator.receipt_id.is_none()
                && locator.op_key.as_ref().is_none_or(|value| value.is_empty())
            {
                return Err(Error::MissingField("ReceiptLocator"));
            }
        }
        Ok(())
    }
}

/// результат регистрации одного чека, успех означает принятие в очередь
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
#[non_exhaustive]
pub struct ReceiptRegistrationResult {
    /// признак принятого чека
    pub is_success: bool,
    /// идентификатор приложения
    pub identifier: Option<String>,
    /// ключ идемпотентности
    pub idempotency_key: Option<IdempotencyKey>,
    /// номер операции
    pub op_id: i32,
    /// номер чека, при отказе может быть равен нулю
    pub receipt_id: Option<i32>,
    /// тип чека, числовой 0 в ошибочном результате преобразуется в None
    #[serde(default, deserialize_with = "registration_receipt_type")]
    pub receipt_type: Option<ReceiptType>,
    /// ошибки отдельного чека
    #[serde(default)]
    pub errors: Vec<FiscalError>,
}

/// пакет результатов без потери успешно принятых чеков при частичном отказе
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ReceiptRegistrationBatch {
    /// результаты, сопоставлять по Identifier или IdempotencyKey
    pub results: Vec<ReceiptRegistrationResult>,
    /// ошибки уровня запроса
    pub errors: Vec<FiscalError>,
    expected_count: usize,
}

impl ReceiptRegistrationBatch {
    /// проверяет принятие всех отправленных чеков, не завершение фискализации
    pub fn all_accepted(&self) -> bool {
        self.errors.is_empty()
            && self.results.len() == self.expected_count
            && !self.results.is_empty()
            && self.results.iter().all(|result| {
                result.is_success
                    && result.errors.is_empty()
                    && result.receipt_id.is_some_and(|id| id > 0)
            })
    }
}

/// чеки и ошибки уровня запроса
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ReceiptList {
    /// найденные чеки, API возвращает не более 1000 за запрос
    pub receipts: Vec<FiscalReceipt>,
    /// ошибки уровня запроса
    pub errors: Vec<FiscalError>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct ShopLocator<'a> {
    identifier: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct RegisterPayload<'a> {
    shop_locator: ShopLocator<'a>,
    receipts: &'a [FiscalReceipt],
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct ListPayload<'a> {
    shop_locator: ShopLocator<'a>,
    receipt_locators: &'a [ReceiptLocator],
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Envelope<T> {
    is_success: bool,
    #[serde(default)]
    errors: Vec<FiscalError>,
    data: Option<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RegisterData {
    receipt_registration_results: Vec<ReceiptRegistrationResult>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListData {
    receipts: Vec<FiscalReceipt>,
}

fn registration_receipt_type<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ReceiptType>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    match value {
        None => Ok(None),
        Some(serde_json::Value::Number(number)) if number.as_i64() == Some(0) => Ok(None),
        Some(value) => serde_json::from_value(value)
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

impl Client {
    /// регистрирует чеки и возвращает результат каждого элемента без автоматического повтора
    pub async fn register_receipts(
        &self,
        request: &RegisterReceiptsRequest,
    ) -> Result<ReceiptRegistrationBatch, ApiError> {
        self.register_receipts_at(request, &format!("{FISCAL_API}/Register"))
            .await
    }

    async fn register_receipts_at(
        &self,
        request: &RegisterReceiptsRequest,
        endpoint: &str,
    ) -> Result<ReceiptRegistrationBatch, ApiError> {
        request.validate()?;
        let payload = RegisterPayload {
            shop_locator: ShopLocator {
                identifier: &self.merchant_login,
            },
            receipts: &request.receipts,
        };
        let (data, errors): (RegisterData, _) = self.fiscal_request(endpoint, &payload).await?;
        Ok(ReceiptRegistrationBatch {
            results: data.receipt_registration_results,
            errors,
            expected_count: request.receipts.len(),
        })
    }

    /// получает чеки, статусы и реквизиты фискализации
    pub async fn list_receipts(
        &self,
        request: &ListReceiptsRequest,
    ) -> Result<ReceiptList, ApiError> {
        self.list_receipts_at(request, &format!("{FISCAL_API}/List"))
            .await
    }

    async fn list_receipts_at(
        &self,
        request: &ListReceiptsRequest,
        endpoint: &str,
    ) -> Result<ReceiptList, ApiError> {
        request.validate()?;
        let payload = ListPayload {
            shop_locator: ShopLocator {
                identifier: &self.merchant_login,
            },
            receipt_locators: &request.locators,
        };
        let (data, errors): (ListData, _) = self.fiscal_request(endpoint, &payload).await?;
        Ok(ReceiptList {
            receipts: data.receipts,
            errors,
        })
    }

    async fn fiscal_request<P: Serialize, T: serde::de::DeserializeOwned>(
        &self,
        endpoint: &str,
        payload: &P,
    ) -> Result<(T, Vec<FiscalError>), ApiError> {
        if self.environment != Environment::Production {
            return Err(Error::ProductionOnly("Fiscal receipt API").into());
        }
        let token = self.fiscal_jwt(payload)?;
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
        if status != 200 {
            if let Ok(envelope) = serde_json::from_slice::<Envelope<serde_json::Value>>(&body)
                && !envelope.is_success
            {
                return Err(ApiError::FiscalRejected {
                    status,
                    errors: envelope.errors,
                });
            }
            return Err(ApiError::HttpStatus(status));
        }
        let envelope: Envelope<serde_json::Value> = serde_json::from_slice(&body)?;
        if !envelope.is_success {
            return Err(ApiError::FiscalRejected {
                status,
                errors: envelope.errors,
            });
        }
        let data = envelope
            .data
            .ok_or(ApiError::InvalidResponse("fiscal response is missing Data"))?;
        Ok((serde_json::from_value(data)?, envelope.errors))
    }
}

#[cfg(test)]
#[path = "fiscal_tests.rs"]
mod tests;
